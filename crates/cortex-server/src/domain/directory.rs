// People, codes and vault access over `server.db` (docs/02 §1, Authentication; docs/06 §3),
// with the types and errors the other `Directory` files share. Devices, agent tokens and
// backup remotes have files of their own. Every call is blocking; async callers run it on a
// blocking thread.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::Transaction;
use thiserror::Error;
use vault_core::VaultError;

use crate::db::login_codes::LoginKind;
use crate::db::spaces::{self, SpaceRow};
use crate::db::users::{self, NewUser, PersonRow, UserRow};
use crate::db::{ServerDb, agent_tokens, devices, links, list_markers, login_codes, now, shares};
use crate::domain::devices::issue_device;
use crate::domain::names::{is_valid_user_name, user_name_candidate};
use crate::domain::secrets::{
    IssuedToken, TokenKind, hash, new_pairing_code, normalize_code, random_hex,
};

// Invite and password-reset links work this long (docs/06 §3).
pub const INVITE_CODE_SECS: i64 = 7 * 24 * 60 * 60;
pub const SIGN_IN_CODE_SECS: i64 = 15 * 60;
// A code for adding a device works this long, typed or opened on the device beside.
pub const DEVICE_CODE_SECS: i64 = 10 * 60;
// Random bytes in a vault id: 16 hex characters.
const VAULT_ID_BYTES: usize = 8;
// Device and token names are labels for people; longer ones are cut.
const MAX_LABEL_CHARS: usize = 64;
// User-name suffixes tried before giving up (`alice-99`).
const MAX_USER_SUFFIX: u32 = 99;

#[derive(Debug, Error)]
pub enum DirectoryError {
    #[error("the server is already set up")]
    AlreadyInitialized,
    #[error("user names are 1-32 lowercase letters, digits and single inner dashes")]
    InvalidUserName,
    #[error("that email address doesn't look right")]
    InvalidEmail,
    #[error("a name can't be empty")]
    EmptyName,
    #[error("a name is at most 64 characters, without line breaks or control characters")]
    InvalidDisplayName,
    #[error("a GitHub username is 1-39 letters, digits and inner dashes")]
    InvalidGitHubLogin,
    #[error("someone on this server already has that email address")]
    EmailTaken,
    #[error("too many people named like this one")]
    UserNameTaken,
    #[error("no user named {0}")]
    UnknownUser(String),
    #[error("the admin can't be removed")]
    RemovingAdmin,
    // The device a request came from was signed out or revoked while it was under way.
    #[error("the device is no longer signed in")]
    SignedOut,
    #[error("no live device {0}")]
    UnknownDevice(String),
    #[error("no live agent token {0}")]
    UnknownToken(String),
    #[error("no peer {0}")]
    UnknownPeer(String),
    #[error("a peer already has that email address")]
    PeerEmailTaken,
    #[error("at most {0} peers can be imported at once")]
    TooManyPeers(usize),
    #[error("no vault {0}")]
    UnknownVault(String),
    // Missing, deleted, or not one the caller is a member of: one answer for all.
    #[error("no space {0}")]
    UnknownSpace(String),
    #[error("only the space's owner can do that")]
    NotSpaceOwner,
    #[error("guests can't create spaces")]
    GuestCreatingSpace,
    #[error("a guest can't own a space")]
    GuestOwner,
    #[error("the space is archived")]
    ArchivedSpace,
    #[error("a repository is written owner/name")]
    InvalidRepo,
    #[error("a space links at most {0} repositories")]
    TooManyRepos(usize),
    #[error("too many spaces named like this one")]
    SpaceSlugTaken,
    #[error("{0} is already a member")]
    AlreadyMember(String),
    #[error("{0} isn't a member")]
    UnknownMember(String),
    #[error("the owner's role changes only by transferring ownership")]
    OwnerRole,
    #[error("a member's role is editor or viewer")]
    InvalidRole,
    #[error("agent access is read_write, read_only or none")]
    InvalidAgentAccess,
    #[error("no one to add: give a user or an email address")]
    NoMemberGiven,
    #[error("a share's level is view, comment or edit")]
    InvalidLevel,
    #[error("guests can't share pages")]
    GuestSharing,
    #[error("a page isn't shared with its owner")]
    SharingWithOwner,
    #[error("the page id is shared from another vault")]
    PageIdTaken,
    #[error("{0} has no share of this page")]
    UnknownShare(String),
    #[error("no link {0} on this page")]
    UnknownLink(String),
    #[error("a link's level is read, comment or write")]
    InvalidLinkLevel,
    #[error("a link is for anyone or invited people")]
    InvalidLinkScope,
    #[error("a link name is lowercase letters, digits and inner hyphens")]
    InvalidLinkName,
    #[error("a named link needs a password or to be for invited people only")]
    NameNeedsSecret,
    #[error("a named link's password needs 10 or more characters and to be hard to guess")]
    WeakLinkPassword,
    #[error("that link name is taken")]
    LinkNameTaken,
    #[error("space {0} has no owner left to restore it to")]
    NoOwner(String),
    #[error("a backup remote is an SSH URL, like git@host:me/notes.git or ssh://host/notes.git")]
    InvalidRemote,
    // Unknown, expired or used: one answer, so a guess learns nothing.
    #[error("that link has expired or was already used")]
    InvalidCode,
    // An unknown email, a wrong password or an account without one: one answer for all.
    #[error("that email and password don't match")]
    WrongPassword,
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
    // Finds the token's row again; unlike `device_id`, never given to another device.
    pub(super) selector: String,
}

// An agent token's holder, for `/mcp`.
#[derive(Clone, Debug)]
pub struct AgentSession {
    pub user: UserRow,
    pub token_id: String,
}

// What signing in, setting up or joining hands the new device.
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
    pub name: String,
    pub token: String,
}

// The first admin as the app sets them up: `name` is the name people see.
pub struct NewAdmin<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub device_name: &'a str,
}

// A user with a fresh invite or sign-in code for them.
#[derive(Debug)]
pub struct LoginCode {
    pub user: UserRow,
    pub code: String,
}

// A code that signs another of the user's devices in, shown once; `expires_at` in unix seconds.
#[derive(Debug)]
pub struct DeviceCode {
    pub code: String,
    pub expires_at: i64,
}

// A vault a user can open, with their role and their agents' access (docs/06 §2, §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultAccess {
    pub vault_id: String,
    pub kind: VaultKind,
    // The user's display name for their personal vault, else the space's name.
    pub name: String,
    // A space's slug, which its `@<slug>/` paths and `[[@<slug>/...]]` links use.
    pub slug: Option<String>,
    pub role: Role,
    pub agent_access: AgentAccess,
    pub archived: bool,
}

impl VaultAccess {
    // Whether the user's devices may change the vault: not as a viewer, nor once archived.
    pub fn writable(&self) -> bool {
        self.role != Role::Viewer && !self.archived
    }

    // Whether the user's agents may change it, as far as the space allows.
    pub fn agents_write(&self) -> bool {
        self.writable() && self.agent_access == AgentAccess::ReadWrite
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultKind {
    Personal,
    Space,
}

impl VaultKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Space => "space",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Editor => "editor",
            Self::Viewer => "viewer",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "editor" => Some(Self::Editor),
            "viewer" => Some(Self::Viewer),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentAccess {
    ReadWrite,
    ReadOnly,
    None,
}

impl AgentAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadWrite => "read_write",
            Self::ReadOnly => "read_only",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read_write" => Some(Self::ReadWrite),
            "read_only" => Some(Self::ReadOnly),
            "none" => Some(Self::None),
            _ => None,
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

    pub(super) fn db(&self) -> MutexGuard<'_, ServerDb> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Makes the first user, an admin named `name`, with `password_hash` if given and a
    // personal vault that `create_vault` makes under the new vault id. Nothing is kept if it
    // fails.
    pub fn init_admin(
        &self,
        name: &str,
        email: &str,
        password_hash: Option<&str>,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<UserRow> {
        if !is_valid_user_name(name) {
            return Err(DirectoryError::InvalidUserName);
        }
        let email = normalize_email(email)?;
        self.db().in_transaction(|tx| {
            let id = insert_admin(tx, name, name, &email, create_vault)?;
            if let Some(password_hash) = password_hash {
                users::set_password_hash(tx, id, password_hash)?;
            }
            stored_user(tx, id)
        })
    }

    // Whether the server has no users yet, so the app may set up its admin.
    pub fn needs_admin(&self) -> DirectoryResult<bool> {
        Ok(!users::any(self.db().conn())?)
    }

    // Makes the first admin from the app, with their password and this device, as
    // `init_admin` does. Refused once there is any user, checked in the same transaction, so
    // only the first to ask gets it.
    pub fn set_up_admin(
        &self,
        admin: &NewAdmin,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<Paired> {
        let display_name = checked_display_name(admin.name)?;
        let email = normalize_email(admin.email)?;
        let issued = IssuedToken::new(TokenKind::Device)?;
        self.db().in_transaction(|tx| {
            if users::any(tx)? {
                return Err(DirectoryError::AlreadyInitialized);
            }
            let name = free_user_name(tx, &display_name, &email)?;
            let id = insert_admin(tx, &name, &display_name, &email, create_vault)?;
            users::set_password_hash(tx, id, admin.password_hash)?;
            issue_device(tx, stored_user(tx, id)?, admin.device_name, issued)
        })
    }

    pub fn users(&self) -> DirectoryResult<Vec<UserRow>> {
        Ok(users::all(self.db().conn())?)
    }

    // The ids of the users who can sign in with a password.
    pub fn users_with_password(&self) -> DirectoryResult<HashSet<i64>> {
        Ok(users::with_password(self.db().conn())?)
    }

    pub fn user(&self, name: &str) -> DirectoryResult<UserRow> {
        users::by_name(self.db().conn(), name)?
            .ok_or_else(|| DirectoryError::UnknownUser(name.to_owned()))
    }

    // Every user with their live devices and whether an invite is open, for People.
    pub fn people(&self) -> DirectoryResult<Vec<PersonRow>> {
        Ok(users::people(self.db().conn())?)
    }

    // Makes a full user called `name` at `email`, with a personal vault that `create_vault`
    // makes and an invite code. Their user name is `name` as a slug, made unique.
    pub fn add_person(
        &self,
        name: &str,
        email: &str,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<LoginCode> {
        let display_name = label(name);
        if display_name.is_empty() {
            return Err(DirectoryError::EmptyName);
        }
        let email = normalize_email(email)?;
        let code = new_pairing_code()?;
        self.db().in_transaction(|tx| {
            if users::by_email(tx, &email)?.is_some() {
                return Err(DirectoryError::EmailTaken);
            }
            let name = free_user_name(tx, &display_name, &email)?;
            let vault_id = random_hex(VAULT_ID_BYTES)?;
            let id = users::insert(
                tx,
                &NewUser {
                    name: &name,
                    display_name: &display_name,
                    email: &email,
                    vault_id: Some(&vault_id),
                    admin: false,
                },
            )?;
            replace_invite(tx, id, &code)?;
            create_vault(&vault_id)?;
            Ok(LoginCode {
                user: stored_user(tx, id)?,
                code,
            })
        })
    }

    // Sets the name people see for `user_id`; their user name stays.
    pub fn rename_user(&self, user_id: i64, name: &str) -> DirectoryResult<UserRow> {
        let display_name = checked_display_name(name)?;
        self.db().in_transaction(|tx| {
            if !users::set_display_name(tx, user_id, &display_name)? {
                return Err(DirectoryError::UnknownUser(user_id.to_string()));
            }
            stored_user(tx, user_id)
        })
    }

    // A fresh invite for `user`, replacing any open one (docs/06 §3, Recovery).
    pub fn invite(&self, user: &str) -> DirectoryResult<LoginCode> {
        let code = new_pairing_code()?;
        self.db().in_transaction(|tx| {
            let user = users::by_name(tx, user)?
                .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
            replace_invite(tx, user.id, &code)?;
            Ok(LoginCode { user, code })
        })
    }

    // Makes guest `user` a full user with a personal vault; a full user stays as they are.
    pub fn promote(
        &self,
        user: &str,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<UserRow> {
        self.db().in_transaction(|tx| {
            let user = users::by_name(tx, user)?
                .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
            if !user.guest {
                return Ok(user);
            }
            let vault_id = random_hex(VAULT_ID_BYTES)?;
            users::promote(tx, user.id, &vault_id)?;
            create_vault(&vault_id)?;
            stored_user(tx, user.id)
        })
    }

    // Removes `user` with their devices, agent tokens, codes, peers and memberships. Their
    // vault folder is left on disk. Each space they own passes to another member (a full
    // user, editors first), or is deleted if it has none. The admin can't be removed.
    pub fn remove_user(&self, user: &str) -> DirectoryResult<UserRow> {
        self.db().in_transaction(|tx| {
            let user = users::by_name(tx, user)?
                .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
            if user.admin {
                return Err(DirectoryError::RemovingAdmin);
            }
            for space in spaces::owned_by(tx, user.id)? {
                match spaces::successor(tx, &space.vault_id, user.id)? {
                    Some(heir) => {
                        spaces::remove_member(tx, &space.vault_id, user.id)?;
                        spaces::set_role(tx, &space.vault_id, heir, Role::Owner.as_str())?;
                    }
                    None if space.deleted_at.is_none() => {
                        spaces::set_deleted(tx, &space.vault_id, Some(now()))?;
                    }
                    None => {}
                }
            }
            // The shares and public links they made end with them; no one is left to own them.
            if let Some(vault_id) = user.vault() {
                shares::delete_vault(tx, vault_id)?;
                links::delete_vault(tx, vault_id)?;
            }
            users::delete(tx, user.id)?;
            Ok(user)
        })
    }

    // A password-reset code for the account at `email`, replacing any open one; `None` if
    // there is no such account.
    pub fn sign_in_code(&self, email: &str) -> DirectoryResult<Option<LoginCode>> {
        let Ok(email) = normalize_email(email) else {
            return Ok(None);
        };
        let code = new_pairing_code()?;
        self.db().in_transaction(|tx| {
            let Some(user) = users::by_email(tx, &email)? else {
                return Ok(None);
            };
            login_codes::delete_of_user(tx, user.id, LoginKind::SignIn)?;
            login_codes::insert(
                tx,
                &hash(&normalize_code(&code)),
                user.id,
                LoginKind::SignIn,
                now() + SIGN_IN_CODE_SECS,
            )?;
            Ok(Some(LoginCode { user, code }))
        })
    }

    // The user at `email` and their password hash; `None` for an unknown address or an
    // account without a password yet.
    pub fn password_of(&self, email: &str) -> DirectoryResult<Option<(i64, String)>> {
        let Ok(email) = normalize_email(email) else {
            return Ok(None);
        };
        Ok(users::password_by_email(self.db().conn(), &email)?)
    }

    // Sets or resets `user`'s password, as the admin does from the CLI.
    pub fn set_password(&self, user: &str, password_hash: &str) -> DirectoryResult<UserRow> {
        self.db().in_transaction(|tx| {
            let user = users::by_name(tx, user)?
                .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
            replace_password(tx, user.id, password_hash)?;
            Ok(user)
        })
    }

    // The vaults `user` can open: their personal vault (a guest has none), then each space
    // they are a member of that isn't deleted, by name.
    pub fn vaults_of(&self, user: &UserRow) -> DirectoryResult<Vec<VaultAccess>> {
        let personal = user.vault().map(|vault_id| VaultAccess {
            vault_id: vault_id.to_owned(),
            kind: VaultKind::Personal,
            name: user.display_name.clone(),
            slug: None,
            role: Role::Owner,
            agent_access: AgentAccess::ReadWrite,
            archived: false,
        });
        let spaces = spaces::of_user(self.db().conn(), user.id)?;
        let spaces = spaces
            .into_iter()
            .map(|(space, role)| space_access(space, &role));
        personal.into_iter().map(Ok).chain(spaces).collect()
    }

    // The marker of the vault lists read before this, and whether this server knows `earlier`,
    // the one a device got with an earlier list. If not, it was restored to a time before that
    // list, or set up again, so what the list lacks now may be lost.
    pub fn list_marker(&self, earlier: Option<&str>) -> DirectoryResult<(Option<String>, bool)> {
        let db = self.db();
        let known = match earlier {
            Some(earlier) => list_markers::is_known(db.conn(), earlier)?,
            None => false,
        };
        Ok((list_markers::newest(db.conn())?, known))
    }

    // `user`'s access to `vault_id`, if any.
    pub fn access(&self, user: &UserRow, vault_id: &str) -> DirectoryResult<Option<VaultAccess>> {
        if user.vault() == Some(vault_id) {
            return Ok(self.vaults_of(user)?.into_iter().next());
        }
        let db = self.db();
        let Some(space) = spaces::get(db.conn(), vault_id)? else {
            return Ok(None);
        };
        let role = spaces::role_of(db.conn(), vault_id, user.id)?;
        match role {
            Some(role) if space.deleted_at.is_none() => space_access(space, &role).map(Some),
            _ => Ok(None),
        }
    }

    // When `user` joined the space, in unix seconds; `None` for anyone not in it now.
    pub fn joined(&self, user: &UserRow, vault_id: &str) -> DirectoryResult<Option<i64>> {
        Ok(spaces::joined(self.db().conn(), vault_id, user.id)?)
    }

    // Whom a hosted vault's outside edits and unattributed commits count as: a personal
    // vault's user, or a space's owner. Deleted spaces have none.
    pub fn vault_owner(&self, vault_id: &str) -> DirectoryResult<UserRow> {
        let db = self.db();
        if let Some(user) = users::by_vault(db.conn(), vault_id)? {
            return Ok(user);
        }
        let live =
            spaces::get(db.conn(), vault_id)?.is_some_and(|space| space.deleted_at.is_none());
        let owner = match live {
            true => spaces::owner_id(db.conn(), vault_id)?,
            false => None,
        };
        match owner {
            Some(id) => users::by_id(db.conn(), id)?,
            None => None,
        }
        .ok_or_else(|| DirectoryError::UnknownVault(vault_id.to_owned()))
    }
}

// A member's access to a space as stored.
pub(super) fn space_access(space: SpaceRow, role: &str) -> DirectoryResult<VaultAccess> {
    let unreadable = |what: &str| {
        DirectoryError::Db(rusqlite::Error::InvalidColumnName(format!(
            "{what} of space {}",
            space.vault_id
        )))
    };
    Ok(VaultAccess {
        role: Role::parse(role).ok_or_else(|| unreadable("role"))?,
        agent_access: AgentAccess::parse(&space.agent_access)
            .ok_or_else(|| unreadable("agent access"))?,
        kind: VaultKind::Space,
        vault_id: space.vault_id,
        name: space.name,
        slug: Some(space.slug),
        archived: space.archived,
    })
}

// Inserts the first user, an admin, and makes their vault; refused once there is any user.
fn insert_admin(
    tx: &Transaction,
    name: &str,
    display_name: &str,
    email: &str,
    create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
) -> DirectoryResult<i64> {
    if users::any(tx)? {
        return Err(DirectoryError::AlreadyInitialized);
    }
    let vault_id = random_hex(VAULT_ID_BYTES)?;
    let id = users::insert(
        tx,
        &NewUser {
            name,
            display_name,
            email,
            vault_id: Some(&vault_id),
            admin: true,
        },
    )?;
    create_vault(&vault_id)?;
    Ok(id)
}

// Sets `user_id`'s password. Replacing an existing one signs out all their devices, revokes
// their agent tokens and ends all their open codes; a first password (accounts from before
// passwords) leaves them.
pub(super) fn replace_password(
    tx: &Transaction,
    user_id: i64,
    password_hash: &str,
) -> DirectoryResult<()> {
    if users::password_hash(tx, user_id)?.is_some() {
        devices::revoke_all_of(tx, user_id)?;
        agent_tokens::revoke_all_of(tx, user_id)?;
        login_codes::delete_all_of_user(tx, user_id)?;
    }
    users::set_password_hash(tx, user_id, password_hash)?;
    Ok(())
}

pub(super) fn stored_user(tx: &Transaction, id: i64) -> DirectoryResult<UserRow> {
    users::by_id(tx, id)?.ok_or(DirectoryError::Db(rusqlite::Error::QueryReturnedNoRows))
}

// The first free user name for a person called `display_name` at `email`.
pub(super) fn free_user_name(
    tx: &Transaction,
    display_name: &str,
    email: &str,
) -> DirectoryResult<String> {
    for n in 1..=MAX_USER_SUFFIX {
        let candidate = user_name_candidate(display_name, email, n);
        if !users::name_taken(tx, &candidate)? {
            return Ok(candidate);
        }
    }
    Err(DirectoryError::UserNameTaken)
}

// Stores `code` as `user_id`'s only open invite.
pub(super) fn replace_invite(tx: &Transaction, user_id: i64, code: &str) -> DirectoryResult<()> {
    login_codes::delete_of_user(tx, user_id, LoginKind::Invite)?;
    login_codes::insert(
        tx,
        &hash(&normalize_code(code)),
        user_id,
        LoginKind::Invite,
        now() + INVITE_CODE_SECS,
    )?;
    Ok(())
}

// A label as kept: trimmed, control characters dropped, at most 64 characters.
pub(super) fn label(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|char| !char.is_control())
        .take(MAX_LABEL_CHARS)
        .collect()
}

// A display name someone typed: trimmed, refused rather than cut or cleaned.
fn checked_display_name(name: &str) -> DirectoryResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(DirectoryError::EmptyName);
    }
    if name.chars().count() > MAX_LABEL_CHARS || name.chars().any(char::is_control) {
        return Err(DirectoryError::InvalidDisplayName);
    }
    Ok(name.to_owned())
}

// An email address as stored and compared: trimmed and ASCII lower-cased, as SQLite's
// `lower()` is.
pub(super) fn normalize_email(email: &str) -> DirectoryResult<String> {
    let email = email.trim();
    if is_plausible_email(email) {
        Ok(email.to_ascii_lowercase())
    } else {
        Err(DirectoryError::InvalidEmail)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn emails_are_trimmed_and_lower_cased() {
        assert_eq!(
            normalize_email("  Bob@Example.COM ").unwrap(),
            "bob@example.com"
        );
        assert!(matches!(
            normalize_email("bob"),
            Err(DirectoryError::InvalidEmail)
        ));
    }

    #[test]
    fn labels_are_trimmed_cleaned_and_capped() {
        assert_eq!(label("  Laptop\n"), "Laptop");
        assert_eq!(label("a\u{7}b"), "ab");
        assert_eq!(label(&"x".repeat(100)).chars().count(), 64);
    }

    #[test]
    fn display_names_are_trimmed_and_refused_when_unusable() {
        assert_eq!(checked_display_name("  Zoë Ng ").unwrap(), "Zoë Ng");
        assert_eq!(
            checked_display_name(&"é".repeat(64))
                .unwrap()
                .chars()
                .count(),
            64
        );
        assert!(matches!(
            checked_display_name(" \t "),
            Err(DirectoryError::EmptyName)
        ));
        for bad in ["a\nb".to_owned(), "a\u{7}b".to_owned(), "x".repeat(65)] {
            assert!(
                matches!(
                    checked_display_name(&bad),
                    Err(DirectoryError::InvalidDisplayName)
                ),
                "{bad:?}"
            );
        }
    }
}
