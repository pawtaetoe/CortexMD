// Paired devices over `server.db`: adding, listing, revoking and authenticating them.

use rusqlite::{Connection, Transaction};

use crate::db::devices::{self, DeviceRow, NewDevice};
use crate::db::login_codes::{self, CodeUse, LoginKind};
use crate::db::now;
use crate::db::users::{self, UserRow};
use crate::domain::directory::{
    DEVICE_CODE_SECS, DeviceCode, DeviceSession, Directory, DirectoryError, DirectoryResult,
    Paired, label, replace_password, stored_user,
};
use crate::domain::names::{device_id, device_slug};
use crate::domain::secrets::{
    IssuedToken, PresentedToken, TokenKind, hash, new_pairing_code, normalize_code,
};

// Device-id suffixes tried before giving up (`alice-laptop-99`).
const MAX_DEVICE_SUFFIX: u32 = 99;

impl Directory {
    // Adds a device named `device_name` for `user_id` once their password checked out against
    // `verified_hash`; refused if the password changed meanwhile.
    pub fn add_device(
        &self,
        user_id: i64,
        verified_hash: &str,
        device_name: &str,
    ) -> DirectoryResult<Paired> {
        let issued = IssuedToken::new(TokenKind::Device)?;
        self.db().in_transaction(|tx| {
            if users::password_hash(tx, user_id)?.as_deref() != Some(verified_hash) {
                return Err(DirectoryError::WrongPassword);
            }
            let user = users::by_id(tx, user_id)?.ok_or(DirectoryError::WrongPassword)?;
            issue_device(tx, user, device_name, issued)
        })
    }

    // Uses up an invite or password-reset `code`, sets the user's password to
    // `password_hash` and adds a device named `device_name`, all or nothing.
    pub fn join(
        &self,
        code: &str,
        password_hash: &str,
        device_name: &str,
    ) -> DirectoryResult<Paired> {
        let issued = IssuedToken::new(TokenKind::Device)?;
        let code_hash = hash(&normalize_code(code));
        self.db().in_transaction(|tx| {
            let user_id = login_codes::consume(tx, &code_hash, CodeUse::Join)?
                .ok_or(DirectoryError::InvalidCode)?;
            if users::by_id(tx, user_id)?.is_none() {
                return Err(DirectoryError::InvalidCode);
            }
            replace_password(tx, user_id, password_hash)?;
            issue_device(tx, stored_user(tx, user_id)?, device_name, issued)
        })
    }

    // A fresh code that signs another device of `session`'s user in, replacing any open one;
    // refused once the asking device is signed out.
    pub fn device_code(&self, session: &DeviceSession) -> DirectoryResult<DeviceCode> {
        let user_id = session.user.id;
        let code = new_pairing_code()?;
        let expires_at = now() + DEVICE_CODE_SECS;
        self.db().in_transaction(|tx| {
            signed_in(tx, session)?;
            login_codes::delete_of_user(tx, user_id, LoginKind::Device)?;
            login_codes::insert(
                tx,
                &hash(&normalize_code(&code)),
                user_id,
                LoginKind::Device,
                expires_at,
            )?;
            Ok(DeviceCode { code, expires_at })
        })
    }

    // Uses up a device `code` and adds a device named `device_name` for its user, all or
    // nothing; the password stays as it is.
    pub fn redeem_device_code(&self, code: &str, device_name: &str) -> DirectoryResult<Paired> {
        let issued = IssuedToken::new(TokenKind::Device)?;
        let code_hash = hash(&normalize_code(code));
        self.db().in_transaction(|tx| {
            let user_id = login_codes::consume(tx, &code_hash, CodeUse::AddDevice)?
                .ok_or(DirectoryError::InvalidCode)?;
            let user = users::by_id(tx, user_id)?.ok_or(DirectoryError::InvalidCode)?;
            issue_device(tx, user, device_name, issued)
        })
    }

    // Every device, revoked ones too.
    pub fn devices(&self) -> DirectoryResult<Vec<DeviceRow>> {
        Ok(devices::all(self.db().conn(), None)?)
    }

    // `user_id`'s live devices.
    pub fn devices_of(&self, user_id: i64) -> DirectoryResult<Vec<DeviceRow>> {
        Ok(devices::all(self.db().conn(), Some(user_id))?)
    }

    pub fn revoke_device(&self, device_id: &str) -> DirectoryResult<()> {
        self.revoke_device_of(device_id, None)
    }

    // Revokes `device_id` only if it is one of `user_id`'s.
    pub fn revoke_own_device(&self, user_id: i64, device_id: &str) -> DirectoryResult<()> {
        self.revoke_device_of(device_id, Some(user_id))
    }

    // Also ends the user's open device code, which doesn't record its device.
    fn revoke_device_of(&self, device_id: &str, user_id: Option<i64>) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            let owner = devices::revoke(tx, device_id, user_id)?
                .ok_or_else(|| DirectoryError::UnknownDevice(device_id.to_owned()))?;
            login_codes::delete_of_user(tx, owner, LoginKind::Device)?;
            Ok(())
        })
    }

    // Whether `device_id` is still paired; open event streams poll it.
    pub fn device_is_live(&self, device_id: &str) -> DirectoryResult<bool> {
        Ok(devices::is_live(self.db().conn(), device_id)?)
    }

    // The live device holding `token`, or `None` for any token that isn't one.
    pub fn authenticate_device(&self, token: &str) -> DirectoryResult<Option<DeviceSession>> {
        let Some(presented) = PresentedToken::parse(TokenKind::Device, token) else {
            return Ok(None);
        };
        let db = self.db();
        let Some(credential) = devices::credential(db.conn(), presented.selector)? else {
            return Ok(None);
        };
        if !presented.matches(&credential.token_hash) || credential.revoked {
            return Ok(None);
        }
        devices::touch(db.conn(), &credential.device_id)?;
        Ok(
            users::by_id(db.conn(), credential.user_id)?.map(|user| DeviceSession {
                user,
                device_id: credential.device_id,
                selector: presented.selector.to_owned(),
            }),
        )
    }

    // `SignedOut` unless `session`'s token still works; asked again after a request waited.
    pub fn check_signed_in(&self, session: &DeviceSession) -> DirectoryResult<()> {
        signed_in(self.db().conn(), session)
    }
}

// Stores a device named `device_name` for `user` with `issued`'s token, under a
// `<user>-<device-slug>` id unique on the server.
pub(super) fn issue_device(
    tx: &Transaction,
    user: UserRow,
    device_name: &str,
    issued: IssuedToken,
) -> DirectoryResult<Paired> {
    let name = label(device_name);
    let slug = device_slug(&name);
    let mut candidates = (1..=MAX_DEVICE_SUFFIX).map(|n| device_id(&user.name, &slug, n));
    let device_id = loop {
        let Some(candidate) = candidates.next() else {
            return Err(DirectoryError::DeviceNameTaken);
        };
        if !devices::exists(tx, &candidate)? {
            break candidate;
        }
    };
    devices::insert(
        tx,
        &NewDevice {
            device_id: &device_id,
            user_id: user.id,
            name: &name,
            selector: &issued.selector,
            token_hash: &issued.secret_hash,
        },
    )?;
    Ok(Paired {
        user: user.name,
        device_id,
        token: issued.token,
    })
}

// `SignedOut` unless `session`'s token still works.
pub(super) fn signed_in(conn: &Connection, session: &DeviceSession) -> DirectoryResult<()> {
    match devices::credential(conn, &session.selector)? {
        Some(credential) if !credential.revoked => Ok(()),
        _ => Err(DirectoryError::SignedOut),
    }
}
