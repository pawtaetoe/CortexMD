// People, devices, agent tokens and backup remotes over `server.db` (docs/02 §1,
// Authentication). Every call is blocking; async callers run it on a blocking thread.

use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use thiserror::Error;
use vault_core::VaultError;

use crate::db::agent_tokens::{self, AgentTokenRow};
use crate::db::devices::{self, DeviceRow, NewDevice};
use crate::db::users::{self, UserRow};
use crate::db::{ServerDb, backup_remotes, now, pairing_codes};
use crate::domain::names::{device_id, device_slug, is_valid_user_name};
use crate::domain::secrets::{
    IssuedToken, PresentedToken, TokenKind, hash, new_pairing_code, normalize_code, random_hex,
};

// A pairing code works this long (docs/02 §1, Pairing).
pub const PAIRING_CODE_SECS: i64 = 10 * 60;
// Random bytes in a vault id: 16 hex characters.
const VAULT_ID_BYTES: usize = 8;
// Device and token names are labels for people; longer ones are cut.
const MAX_LABEL_CHARS: usize = 64;
// Device-id suffixes tried before giving up (`alice-laptop-99`).
const MAX_DEVICE_SUFFIX: u32 = 99;

#[derive(Debug, Error)]
pub enum DirectoryError {
    #[error("the server is already set up")]
    AlreadyInitialized,
    #[error("user names are 1-32 lowercase letters, digits and single inner dashes")]
    InvalidUserName,
    #[error("that email address doesn't look right")]
    InvalidEmail,
    #[error("no user named {0}")]
    UnknownUser(String),
    #[error("no live device {0}")]
    UnknownDevice(String),
    #[error("no live agent token {0}")]
    UnknownToken(String),
    #[error("no vault {0}")]
    UnknownVault(String),
    #[error("a backup remote is an SSH URL, like git@host:me/notes.git or ssh://host/notes.git")]
    InvalidRemote,
    // Unknown, expired or used: one answer, so a guess learns nothing.
    #[error("that pairing code isn't valid")]
    InvalidCode,
    #[error("too many devices named like this one")]
    DeviceNameTaken,
    #[error("couldn't make the vault: {0}")]
    Vault(#[from] VaultError),
    #[error("server database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("storage error: {0}")]
    Io(#[from] io::Error),
}

pub type DirectoryResult<T> = Result<T, DirectoryError>;

// A device token's holder, for `/api/v1` routes.
#[derive(Clone, Debug)]
pub struct DeviceSession {
    pub user: UserRow,
    pub device_id: String,
}

// An agent token's holder, for `/mcp`.
#[derive(Clone, Debug)]
pub struct AgentSession {
    pub user: UserRow,
    pub token_id: String,
}

// What `POST /api/v1/pair` hands the new device.
#[derive(Debug)]
pub struct Paired {
    pub user: String,
    pub device_id: String,
    pub token: String,
}

// A newly made agent token; its secret is shown this once.
#[derive(Debug)]
pub struct NewAgentToken {
    pub id: String,
    pub token: String,
}

// A vault a user can open, with their role and their agents' access (docs/06 §2, §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultAccess {
    pub vault_id: String,
    pub role: Role,
    pub agent_access: AgentAccess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentAccess {
    ReadWrite,
}

impl AgentAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadWrite => "read_write",
        }
    }
}

pub struct Directory {
    db: Mutex<ServerDb>,
}

impl Directory {
    pub fn open(path: &Path) -> DirectoryResult<Self> {
        Ok(Self {
            db: Mutex::new(ServerDb::open(path)?),
        })
    }

    fn db(&self) -> MutexGuard<'_, ServerDb> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Makes the first user, an admin, with a personal vault that `create_vault` makes
    // under the new vault id. Nothing is kept if it fails.
    pub fn init_admin(
        &self,
        name: &str,
        email: &str,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<UserRow> {
        if !is_valid_user_name(name) {
            return Err(DirectoryError::InvalidUserName);
        }
        let email = email.trim();
        if !is_plausible_email(email) {
            return Err(DirectoryError::InvalidEmail);
        }
        self.db().in_transaction(|tx| {
            if users::any(tx)? {
                return Err(DirectoryError::AlreadyInitialized);
            }
            let vault_id = random_hex(VAULT_ID_BYTES)?;
            let id = users::insert(tx, name, email, &vault_id, true)?;
            create_vault(&vault_id)?;
            Ok(UserRow {
                id,
                name: name.to_owned(),
                email: email.to_owned(),
                vault_id,
                admin: true,
            })
        })
    }

    pub fn users(&self) -> DirectoryResult<Vec<UserRow>> {
        Ok(users::all(self.db().conn())?)
    }

    pub fn user(&self, name: &str) -> DirectoryResult<UserRow> {
        users::by_name(self.db().conn(), name)?
            .ok_or_else(|| DirectoryError::UnknownUser(name.to_owned()))
    }

    // A one-time code that pairs a device for `user` within 10 minutes; stored hashed.
    pub fn create_pairing_code(&self, user: &str) -> DirectoryResult<String> {
        let code = new_pairing_code()?;
        let db = self.db();
        let user = users::by_name(db.conn(), user)?
            .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
        pairing_codes::insert(
            db.conn(),
            &hash(&normalize_code(&code)),
            user.id,
            now() + PAIRING_CODE_SECS,
        )?;
        Ok(code)
    }

    // Uses up `code` and pairs a device named `device_name`, with a new token and a
    // `<user>-<device-slug>` id unique on the server.
    pub fn pair(&self, code: &str, device_name: &str) -> DirectoryResult<Paired> {
        let issued = IssuedToken::new(TokenKind::Device)?;
        let name = label(device_name);
        let slug = device_slug(&name);
        self.db().in_transaction(|tx| {
            let user_id = pairing_codes::consume(tx, &hash(&normalize_code(code)))?
                .ok_or(DirectoryError::InvalidCode)?;
            let user = users::by_id(tx, user_id)?.ok_or(DirectoryError::InvalidCode)?;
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
                    user_id,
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
        })
    }

    pub fn devices(&self) -> DirectoryResult<Vec<DeviceRow>> {
        Ok(devices::all(self.db().conn())?)
    }

    pub fn revoke_device(&self, device_id: &str) -> DirectoryResult<()> {
        if devices::revoke(self.db().conn(), device_id)? {
            Ok(())
        } else {
            Err(DirectoryError::UnknownDevice(device_id.to_owned()))
        }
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
            }),
        )
    }

    pub fn create_agent_token(&self, user: &str, name: &str) -> DirectoryResult<NewAgentToken> {
        let issued = IssuedToken::new(TokenKind::Agent)?;
        let db = self.db();
        let user = users::by_name(db.conn(), user)?
            .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
        agent_tokens::insert(
            db.conn(),
            &issued.selector,
            user.id,
            &label(name),
            &issued.secret_hash,
        )?;
        Ok(NewAgentToken {
            id: issued.selector,
            token: issued.token,
        })
    }

    pub fn agent_tokens(&self, user: &str) -> DirectoryResult<Vec<AgentTokenRow>> {
        let db = self.db();
        let user = users::by_name(db.conn(), user)?
            .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
        Ok(agent_tokens::of_user(db.conn(), user.id)?)
    }

    pub fn revoke_agent_token(&self, id: &str) -> DirectoryResult<()> {
        if agent_tokens::revoke(self.db().conn(), id)? {
            Ok(())
        } else {
            Err(DirectoryError::UnknownToken(id.to_owned()))
        }
    }

    // The live agent token's user, or `None` for any token that isn't one.
    pub fn authenticate_agent(&self, token: &str) -> DirectoryResult<Option<AgentSession>> {
        let Some(presented) = PresentedToken::parse(TokenKind::Agent, token) else {
            return Ok(None);
        };
        let db = self.db();
        let Some(credential) = agent_tokens::credential(db.conn(), presented.selector)? else {
            return Ok(None);
        };
        if !presented.matches(&credential.token_hash) || credential.revoked {
            return Ok(None);
        }
        agent_tokens::touch(db.conn(), presented.selector)?;
        Ok(
            users::by_id(db.conn(), credential.user_id)?.map(|user| AgentSession {
                user,
                token_id: presented.selector.to_owned(),
            }),
        )
    }

    // The vaults `user` can open: their personal vault until spaces arrive (Phase 7).
    pub fn vaults_of(&self, user: &UserRow) -> Vec<VaultAccess> {
        vec![VaultAccess {
            vault_id: user.vault_id.clone(),
            role: Role::Owner,
            agent_access: AgentAccess::ReadWrite,
        }]
    }

    // `user`'s access to `vault_id`, if any.
    pub fn access(&self, user: &UserRow, vault_id: &str) -> Option<VaultAccess> {
        self.vaults_of(user)
            .into_iter()
            .find(|access| access.vault_id == vault_id)
    }

    pub fn vault_owner(&self, vault_id: &str) -> DirectoryResult<UserRow> {
        users::by_vault(self.db().conn(), vault_id)?
            .ok_or_else(|| DirectoryError::UnknownVault(vault_id.to_owned()))
    }

    // Sets where `vault_id` is pushed after each commit (docs/02 §5, Off-Site Backup).
    pub fn set_backup_remote(&self, vault_id: &str, url: &str) -> DirectoryResult<()> {
        let url = url.trim();
        if !is_ssh_remote(url) {
            return Err(DirectoryError::InvalidRemote);
        }
        let db = self.db();
        if users::by_vault(db.conn(), vault_id)?.is_none() {
            return Err(DirectoryError::UnknownVault(vault_id.to_owned()));
        }
        backup_remotes::set(db.conn(), vault_id, url)?;
        Ok(())
    }

    pub fn backup_remote(&self, vault_id: &str) -> DirectoryResult<Option<String>> {
        Ok(backup_remotes::get(self.db().conn(), vault_id)?)
    }
}

// A label as kept: trimmed, control characters dropped, at most 64 characters.
fn label(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|char| !char.is_control())
        .take(MAX_LABEL_CHARS)
        .collect()
}

fn is_plausible_email(email: &str) -> bool {
    match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !email
                    .chars()
                    .any(|char| char.is_whitespace() || char.is_control() || "<>".contains(char))
                && !domain.contains('@')
        }
        None => false,
    }
}

// `ssh://host/path` or scp-like `user@host:path`. Never starting with `-`, so Git can't read
// it as an option.
fn is_ssh_remote(url: &str) -> bool {
    if url.starts_with('-')
        || url
            .chars()
            .any(|char| char.is_whitespace() || char.is_control())
    {
        return false;
    }
    if let Some(rest) = url.strip_prefix("ssh://") {
        return rest
            .split_once('/')
            .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty());
    }
    match url.split_once(':') {
        Some((user_host, path)) => {
            user_host
                .split_once('@')
                .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
                && !path.is_empty()
                && !path.starts_with("//")
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_remotes_must_be_ssh_urls() {
        for good in [
            "git@github.com:me/notes.git",
            "ssh://git@example.com/me/notes.git",
            "ssh://example.com:2222/notes.git",
        ] {
            assert!(is_ssh_remote(good), "{good}");
        }
        for bad in [
            "",
            "https://github.com/me/notes.git",
            "/srv/notes.git",
            "file:///srv/notes.git",
            "-oProxyCommand=evil",
            "git@github.com:",
            "@github.com:me/notes.git",
            "ssh://",
            "ssh://host",
            "git@host:me/notes.git extra",
        ] {
            assert!(!is_ssh_remote(bad), "{bad}");
        }
    }

    #[test]
    fn emails_need_a_local_part_and_a_dotted_domain() {
        assert!(is_plausible_email("alice@example.com"));
        for bad in [
            "",
            "alice",
            "@example.com",
            "alice@example",
            "a b@c.d",
            "a@.com",
            "a@b@c.d",
            "a>@b.c",
        ] {
            assert!(!is_plausible_email(bad), "{bad}");
        }
    }

    #[test]
    fn labels_are_trimmed_cleaned_and_capped() {
        assert_eq!(label("  Laptop\n"), "Laptop");
        assert_eq!(label("a\u{7}b"), "ab");
        assert_eq!(label(&"x".repeat(100)).chars().count(), 64);
    }
}
