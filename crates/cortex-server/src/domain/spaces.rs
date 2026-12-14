// Shared spaces (docs/06 §2, §6): creating, renaming, agent access, archiving, deleting and
// restoring them, their members and linked repositories. Only a space's owner manages it; anyone not a member
// is told the space doesn't exist.

use std::collections::HashMap;

use rusqlite::Transaction;
use vault_core::{RepoName, VaultError};

use crate::db::now;
use crate::db::spaces::{self, MemberRow, SpaceRow};
use crate::db::users::{self, NewUser, UserRow};
use crate::domain::directory::{
    AgentAccess, Directory, DirectoryError, DirectoryResult, Role, free_user_name, label,
    normalize_email, replace_invite, stored_user,
};
use crate::domain::names::space_slug_candidate;
use crate::domain::secrets::new_pairing_code;

// A deleted space's folder and Git repository are kept this long (docs/06 §6).
pub const DELETED_SPACE_KEEP_SECS: i64 = 30 * 24 * 60 * 60;
// Slug suffixes tried before giving up (`team-99`).
const MAX_SLUG_SUFFIX: u32 = 99;
// Starts every space's vault id; the slug follows.
const SPACE_VAULT_PREFIX: &str = "s-";
// Repositories one space may link, so its listing stays small.
const MAX_SPACE_REPOS: usize = 50;

// Whom an owner adds: a user on the server, or an email address (with a name for a new
// guest).
#[derive(Clone, Debug)]
pub enum NewMember {
    User(String),
    Email { email: String, name: Option<String> },
}

// A member as added, with the account and, for a new guest, their invite code.
#[derive(Debug)]
pub struct AddedMember {
    pub member: MemberRow,
    pub user: UserRow,
    // Only for a guest account made by this add.
    pub invite: Option<String>,
}

// A space as `spaces list` prints it.
#[derive(Debug)]
pub struct SpaceSummary {
    pub space: SpaceRow,
    pub owner: Option<String>,
    pub members: usize,
}

impl Directory {
    // Makes a space called `name` owned by `user`, with a folder `create_vault` makes under
    // its new vault id. Guests can't.
    pub fn create_space(
        &self,
        user: &UserRow,
        name: &str,
        create_vault: impl FnOnce(&str) -> Result<(), VaultError>,
    ) -> DirectoryResult<SpaceRow> {
        if user.guest {
            return Err(DirectoryError::GuestCreatingSpace);
        }
        let name = label(name);
        if name.is_empty() {
            return Err(DirectoryError::EmptyName);
        }
        self.db().in_transaction(|tx| {
            let slug = free_slug(tx, &name)?;
            let vault_id = format!("{SPACE_VAULT_PREFIX}{slug}");
            spaces::insert(tx, &vault_id, &slug, &name)?;
            spaces::add_member(tx, &vault_id, user.id, Role::Owner.as_str())?;
            create_vault(&vault_id)?;
            stored_space(tx, &vault_id)
        })
    }

    // Renames the space and sets its agents' access, each if given; the owner's only.
    pub fn update_space(
        &self,
        owner: &UserRow,
        vault_id: &str,
        name: Option<&str>,
        agent_access: Option<&str>,
    ) -> DirectoryResult<SpaceRow> {
        let name = name.map(label);
        if name.as_deref().is_some_and(str::is_empty) {
            return Err(DirectoryError::EmptyName);
        }
        let agent_access = agent_access
            .map(|value| AgentAccess::parse(value).ok_or(DirectoryError::InvalidAgentAccess))
            .transpose()?;
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            if let Some(name) = &name {
                spaces::set_name(tx, vault_id, name)?;
            }
            if let Some(access) = agent_access {
                spaces::set_agent_access(tx, vault_id, access.as_str())?;
            }
            stored_space(tx, vault_id)
        })
    }

    // Archives the space: read-only to everyone, still listed (docs/06 §6, Move Back).
    pub fn archive_space(&self, owner: &UserRow, vault_id: &str) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            Ok(spaces::archive(tx, vault_id)?)
        })
    }

    // Deletes the space for its members; its folder stays 30 days for `restore_space`.
    pub fn delete_space(&self, owner: &UserRow, vault_id: &str) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            Ok(spaces::set_deleted(tx, vault_id, Some(now()))?)
        })
    }

    // Brings back a deleted space by slug (the admin's CLI); a live one stays as it is.
    pub fn restore_space(&self, slug: &str) -> DirectoryResult<SpaceRow> {
        self.db().in_transaction(|tx| {
            let space = spaces::by_slug(tx, slug)?
                .ok_or_else(|| DirectoryError::UnknownSpace(slug.to_owned()))?;
            if spaces::owner_id(tx, &space.vault_id)?.is_none() {
                return Err(DirectoryError::NoOwner(slug.to_owned()));
            }
            spaces::set_deleted(tx, &space.vault_id, None)?;
            stored_space(tx, &space.vault_id)
        })
    }

    // The space `vault_id` as stored, deleted or not.
    pub fn space(&self, vault_id: &str) -> DirectoryResult<SpaceRow> {
        spaces::get(self.db().conn(), vault_id)?
            .ok_or_else(|| DirectoryError::UnknownSpace(vault_id.to_owned()))
    }

    // Every space with its owner and member count, deleted ones too.
    pub fn space_summaries(&self) -> DirectoryResult<Vec<SpaceSummary>> {
        let db = self.db();
        let conn = db.conn();
        spaces::all(conn)?
            .into_iter()
            .map(|space| {
                let members = spaces::members(conn, &space.vault_id)?;
                let owner = members
                    .iter()
                    .find(|member| member.role == Role::Owner.as_str())
                    .map(|member| member.user.clone());
                Ok(SpaceSummary {
                    space,
                    owner,
                    members: members.len(),
                })
            })
            .collect()
    }

    // Forgets spaces deleted over 30 days ago and returns them, for their folders to go.
    pub fn purge_deleted_spaces(&self) -> DirectoryResult<Vec<SpaceRow>> {
        self.db().in_transaction(|tx| {
            let expired = spaces::deleted_before(tx, now() - DELETED_SPACE_KEEP_SECS)?;
            for space in &expired {
                spaces::delete(tx, &space.vault_id)?;
            }
            Ok(expired)
        })
    }

    // The space's members, for any of them.
    pub fn members(&self, user: &UserRow, vault_id: &str) -> DirectoryResult<Vec<MemberRow>> {
        let db = self.db();
        member_space(db.conn(), user, vault_id)?;
        Ok(spaces::members(db.conn(), vault_id)?)
    }

    // Adds `new` to the space as `role` (`editor` or `viewer`). An email with no account
    // makes a guest account with an invite (docs/06 §3).
    pub fn add_member(
        &self,
        owner: &UserRow,
        vault_id: &str,
        new: &NewMember,
        role: &str,
    ) -> DirectoryResult<AddedMember> {
        let role = member_role(role)?;
        let email = match new {
            NewMember::Email { email, .. } => Some(normalize_email(email)?),
            NewMember::User(_) => None,
        };
        let code = new_pairing_code()?;
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            let (user, invite) = match (new, email) {
                (NewMember::User(name), _) => (
                    users::by_name(tx, name)?
                        .ok_or_else(|| DirectoryError::UnknownUser(name.clone()))?,
                    None,
                ),
                (NewMember::Email { name, .. }, Some(email)) => {
                    match users::by_email(tx, &email)? {
                        Some(user) => (user, None),
                        None => (new_guest(tx, name.as_deref(), &email, &code)?, Some(code)),
                    }
                }
                (NewMember::Email { .. }, None) => return Err(DirectoryError::NoMemberGiven),
            };
            if spaces::role_of(tx, vault_id, user.id)?.is_some() {
                return Err(DirectoryError::AlreadyMember(user.name));
            }
            spaces::add_member(tx, vault_id, user.id, role.as_str())?;
            Ok(AddedMember {
                member: stored_member(tx, vault_id, &user.name)?,
                user,
                invite,
            })
        })
    }

    // Makes `user` an editor or viewer; the owner's role changes only by transfer.
    pub fn set_member_role(
        &self,
        owner: &UserRow,
        vault_id: &str,
        user: &str,
        role: &str,
    ) -> DirectoryResult<()> {
        let role = member_role(role)?;
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            let member = other_member(tx, vault_id, user)?;
            Ok(spaces::set_role(
                tx,
                vault_id,
                member.user_id,
                role.as_str(),
            )?)
        })
    }

    // Takes `user` out of the space; the owner can't be.
    pub fn remove_member(
        &self,
        owner: &UserRow,
        vault_id: &str,
        user: &str,
    ) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            let member = other_member(tx, vault_id, user)?;
            Ok(spaces::remove_member(tx, vault_id, member.user_id)?)
        })
    }

    // Links the GitHub repositories `repos` (`owner/name`) to the space, skipping any already
    // linked; the owner's only. Answers the space's links in the order they were made.
    pub fn link_space_repos(
        &self,
        owner: &UserRow,
        vault_id: &str,
        repos: &[String],
    ) -> DirectoryResult<Vec<String>> {
        if repos.len() > MAX_SPACE_REPOS {
            return Err(DirectoryError::TooManyRepos(MAX_SPACE_REPOS));
        }
        let repos = repos
            .iter()
            .map(|repo| checked_repo(repo))
            .collect::<DirectoryResult<Vec<_>>>()?;
        self.db().in_transaction(|tx| {
            changeable_space(tx, owner, vault_id)?;
            for repo in &repos {
                spaces::add_repo(tx, vault_id, repo.as_str())?;
            }
            let linked = spaces::repos(tx, vault_id)?;
            if linked.len() > MAX_SPACE_REPOS {
                return Err(DirectoryError::TooManyRepos(MAX_SPACE_REPOS));
            }
            Ok(linked)
        })
    }

    // Unlinks `repo` from the space, if linked; the owner's only. Answers the links left.
    pub fn unlink_space_repo(
        &self,
        owner: &UserRow,
        vault_id: &str,
        repo: &str,
    ) -> DirectoryResult<Vec<String>> {
        let repo = checked_repo(repo)?;
        self.db().in_transaction(|tx| {
            changeable_space(tx, owner, vault_id)?;
            spaces::remove_repo(tx, vault_id, repo.as_str())?;
            Ok(spaces::repos(tx, vault_id)?)
        })
    }

    // The linked repositories of each space `user` is a member of, by vault id.
    pub fn space_repos_of(&self, user: &UserRow) -> DirectoryResult<HashMap<String, Vec<String>>> {
        let mut by_space: HashMap<String, Vec<String>> = HashMap::new();
        for (vault_id, repo) in spaces::repos_of_user(self.db().conn(), user.id)? {
            by_space.entry(vault_id).or_default().push(repo);
        }
        Ok(by_space)
    }

    // Makes member `user` the owner and the old owner an editor. A guest can't own a space.
    pub fn transfer_space(
        &self,
        owner: &UserRow,
        vault_id: &str,
        user: &str,
    ) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            owned_space(tx, owner, vault_id)?;
            let heir = other_member(tx, vault_id, user)?;
            if heir.guest {
                return Err(DirectoryError::GuestOwner);
            }
            spaces::set_role(tx, vault_id, owner.id, Role::Editor.as_str())?;
            Ok(spaces::set_role(
                tx,
                vault_id,
                heir.user_id,
                Role::Owner.as_str(),
            )?)
        })
    }
}

// The first free slug for a space called `name`.
fn free_slug(tx: &Transaction, name: &str) -> DirectoryResult<String> {
    for n in 1..=MAX_SLUG_SUFFIX {
        let candidate = space_slug_candidate(name, n);
        if !spaces::slug_taken(tx, &candidate)? {
            return Ok(candidate);
        }
    }
    Err(DirectoryError::SpaceSlugTaken)
}

fn stored_space(tx: &Transaction, vault_id: &str) -> DirectoryResult<SpaceRow> {
    spaces::get(tx, vault_id)?.ok_or_else(|| DirectoryError::UnknownSpace(vault_id.to_owned()))
}

fn stored_member(tx: &Transaction, vault_id: &str, user: &str) -> DirectoryResult<MemberRow> {
    spaces::members(tx, vault_id)?
        .into_iter()
        .find(|member| member.user == user)
        .ok_or_else(|| DirectoryError::UnknownMember(user.to_owned()))
}

// The live space `vault_id` and `user`'s role in it, if they are a member.
fn member_space(
    conn: &rusqlite::Connection,
    user: &UserRow,
    vault_id: &str,
) -> DirectoryResult<(SpaceRow, Role)> {
    let unknown = || DirectoryError::UnknownSpace(vault_id.to_owned());
    let space = spaces::get(conn, vault_id)?
        .filter(|space| space.deleted_at.is_none())
        .ok_or_else(unknown)?;
    let role = spaces::role_of(conn, vault_id, user.id)?
        .and_then(|role| Role::parse(&role))
        .ok_or_else(unknown)?;
    Ok((space, role))
}

// `member_space`, for its owner only.
fn owned_space(tx: &Transaction, user: &UserRow, vault_id: &str) -> DirectoryResult<SpaceRow> {
    match member_space(tx, user, vault_id)? {
        (space, Role::Owner) => Ok(space),
        _ => Err(DirectoryError::NotSpaceOwner),
    }
}

// `owned_space`, refused once archived, as the space is then read-only.
fn changeable_space(tx: &Transaction, user: &UserRow, vault_id: &str) -> DirectoryResult<SpaceRow> {
    let space = owned_space(tx, user, vault_id)?;
    if space.archived {
        return Err(DirectoryError::ArchivedSpace);
    }
    Ok(space)
}

// A repository as GitHub names it, `owner/name`.
fn checked_repo(text: &str) -> DirectoryResult<RepoName> {
    RepoName::parse(text).ok_or(DirectoryError::InvalidRepo)
}

// Member `user` of the space, never its owner.
fn other_member(tx: &Transaction, vault_id: &str, user: &str) -> DirectoryResult<MemberRow> {
    let member = stored_member(tx, vault_id, user)?;
    if member.role == Role::Owner.as_str() {
        return Err(DirectoryError::OwnerRole);
    }
    Ok(member)
}

// A role an owner gives: `editor` or `viewer`.
fn member_role(role: &str) -> DirectoryResult<Role> {
    match Role::parse(role) {
        Some(role @ (Role::Editor | Role::Viewer)) => Ok(role),
        _ => Err(DirectoryError::InvalidRole),
    }
}

// A guest account at `email`, named `name` or else the address's local part, with `code` as
// their invite.
pub(super) fn new_guest(
    tx: &Transaction,
    name: Option<&str>,
    email: &str,
    code: &str,
) -> DirectoryResult<UserRow> {
    let display_name = name
        .map(label)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| email.split('@').next().unwrap_or(email).to_owned());
    let user_name = free_user_name(tx, &display_name, email)?;
    let id = users::insert(
        tx,
        &NewUser {
            name: &user_name,
            display_name: &display_name,
            email,
            vault_id: None,
            admin: false,
        },
    )?;
    replace_invite(tx, id, code)?;
    stored_user(tx, id)
}
