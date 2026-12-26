// Invite-only page shares (docs/06 §10): who a personal vault's page is shared with and at
// what level, and what one guest sees of a share root. The directory keeps the shares; where
// a shared page is now is only known on its vault's thread, so `ShareView::resolve` runs
// there, inside the same task as whatever it guards.

use std::collections::HashMap;
use std::sync::Arc;

use vault_core::{NoteFacts, Projection, ShareScope, Vault, VaultError, VaultPath};

use crate::db::shares::{self, ShareRow};
use crate::db::users::{self, UserRow};
use crate::db::{comment_ops, links, now};
use crate::domain::directory::{Directory, DirectoryError, DirectoryResult, normalize_email};
use crate::domain::secrets::{new_pairing_code, random_bytes};
use crate::domain::spaces::{NewMember, new_guest};
use crate::domain::vault_host::{HostedVault, VaultHost};

// Starts every share root's vault id; the page id follows.
pub const SHARE_VAULT_PREFIX: &str = "p-";
// A suspended share (its page binned or gone) ends after this long (docs/06 §10).
pub const SUSPENDED_SHARE_KEEP_SECS: i64 = 90 * 24 * 60 * 60;
// Served bases are kept as long as sync keeps versions (docs/02 §4).
const SHARE_BASE_KEEP_SECS: i64 = 90 * 24 * 60 * 60;
// Served versions looked through for a pasted link's target.
pub const MAX_RECENT_BASES: i64 = 1000;
const SHARE_KEY_BYTES: usize = 32;
// An applied comment operation's id is remembered this long; a queued one is resent sooner.
const COMMENT_OP_KEEP_SECS: i64 = 30 * 24 * 60 * 60;

// What a share lets its guest do, from least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    View,
    Comment,
    Edit,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Comment => "comment",
            Self::Edit => "edit",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "view" => Some(Self::View),
            "comment" => Some(Self::Comment),
            "edit" => Some(Self::Edit),
            _ => None,
        }
    }
}

// Whether `vault_id` names a share root.
pub fn is_share_root(vault_id: &str) -> bool {
    vault_id.starts_with(SHARE_VAULT_PREFIX)
}

// A guest's share of one page, with everything resolving it on the owner's vault needs.
#[derive(Clone, Debug)]
pub struct Grant {
    pub page_id: String,
    // The owner's personal vault.
    pub vault_id: String,
    pub owner: UserRow,
    pub level: Level,
    pub active: bool,
    pub last_path: Option<String>,
    // The guest's other shares in the same vault: page id, level, last known path.
    pub others: Vec<(String, Level, Option<String>)>,
    pub key: Vec<u8>,
    // `(guest name, owner name)` of the attachments the guest uploaded through this root.
    pub uploads: Vec<(String, String)>,
}

impl Grant {
    pub fn share_vault_id(&self) -> String {
        format!("{SHARE_VAULT_PREFIX}{}", self.page_id)
    }
}

// A share as an owner adds it, with the account and, for a new guest, their invite code.
#[derive(Debug)]
pub struct AddedShare {
    pub share: ShareRow,
    pub invite: Option<String>,
}

impl Directory {
    // The grant behind share root `vault_id` for `user`; `None` when no share (active or
    // suspended) makes it. Shares suspended too long, or whose owner is gone, end here.
    pub fn grant(&self, user: &UserRow, vault_id: &str) -> DirectoryResult<Option<Grant>> {
        let Some(page_id) = vault_id.strip_prefix(SHARE_VAULT_PREFIX) else {
            return Ok(None);
        };
        let key = self.share_key(user.id)?;
        let mut db = self.db();
        db.in_transaction(|tx| {
            shares::delete_suspended_before(tx, now() - SUSPENDED_SHARE_KEEP_SECS)?;
            let Some(share) = shares::get(tx, page_id, user.id)? else {
                return Ok(None);
            };
            let Some(owner) = users::by_vault(tx, &share.vault_id)? else {
                shares::delete_vault(tx, &share.vault_id)?;
                return Ok(None);
            };
            let mut others = Vec::new();
            for other in shares::of_user(tx, user.id)? {
                if other.vault_id == share.vault_id
                    && other.page_id != share.page_id
                    && other.active
                {
                    let path = shares::page_path(tx, &other.vault_id, &other.page_id)?
                        .map(|(path, _)| path);
                    others.push((other.page_id.clone(), level_of(&other)?, path));
                }
            }
            Ok(Some(Grant {
                level: level_of(&share)?,
                last_path: shares::page_path(tx, &share.vault_id, page_id)?.map(|(path, _)| path),
                uploads: shares::uploads(tx, &share.vault_id, page_id, user.id)?,
                active: share.active,
                page_id: share.page_id,
                vault_id: share.vault_id,
                owner,
                others,
                key: key.clone(),
            }))
        })
    }

    // A grant for each share made to `user`, by vault and page.
    pub fn grants_of(&self, user: &UserRow) -> DirectoryResult<Vec<Grant>> {
        self.grants_where(user, |_| true)
    }

    // A grant for each share made to `user` from personal vault `vault_id`.
    pub fn grants_in(&self, user: &UserRow, vault_id: &str) -> DirectoryResult<Vec<Grant>> {
        self.grants_where(user, |share| share.vault_id == vault_id)
    }

    fn grants_where(
        &self,
        user: &UserRow,
        keep: impl Fn(&ShareRow) -> bool,
    ) -> DirectoryResult<Vec<Grant>> {
        let page_ids: Vec<String> = shares::of_user(self.db().conn(), user.id)?
            .into_iter()
            .filter(keep)
            .map(|share| format!("{SHARE_VAULT_PREFIX}{}", share.page_id))
            .collect();
        let mut grants = Vec::new();
        for vault_id in page_ids {
            grants.extend(self.grant(user, &vault_id)?);
        }
        Ok(grants)
    }

    // `user_id`'s projection key, made on first use.
    pub fn share_key(&self, user_id: i64) -> DirectoryResult<Vec<u8>> {
        let db = self.db();
        if let Some(key) = shares::key(db.conn(), user_id)? {
            return Ok(key);
        }
        shares::insert_key(db.conn(), user_id, &random_bytes(SHARE_KEY_BYTES)?)?;
        shares::key(db.conn(), user_id)?
            .ok_or(DirectoryError::Db(rusqlite::Error::QueryReturnedNoRows))
    }

    // Every share made from personal vault `vault_id`.
    pub fn vault_shares(&self, vault_id: &str) -> DirectoryResult<Vec<ShareRow>> {
        Ok(shares::of_vault(self.db().conn(), vault_id)?)
    }

    // Whether a share or public link of vault `vault_id`, suspended ones too, shows note
    // `path`; also when that can't be told.
    pub fn guests_see(&self, vault_id: &str, vault: &Vault, path: &VaultPath) -> bool {
        let shared = || -> DirectoryResult<Vec<String>> {
            let shares = self.vault_shares(vault_id)?.into_iter();
            let links = self.vault_links(vault_id)?.into_iter();
            Ok(shares
                .map(|share| share.page_id)
                .chain(links.map(|link| link.page_id))
                .collect())
        };
        let shows = |page_id: &String| {
            vault.pages_with_id(page_id).map_or(true, |roots| {
                roots.iter().any(|root| {
                    ShareScope::new(root.as_str())
                        .to_guest(path.as_str())
                        .is_some()
                })
            })
        };
        shared().map_or(true, |page_ids| page_ids.iter().any(shows))
    }

    // Shares page `page_id` of `owner`'s vault with `new` at `level`, or changes the level
    // of their share. An email with no account makes a guest with an invite (docs/06 §3).
    pub fn share_page(
        &self,
        owner: &UserRow,
        page_id: &str,
        new: &NewMember,
        level: &str,
    ) -> DirectoryResult<AddedShare> {
        let level = Level::parse(level).ok_or(DirectoryError::InvalidLevel)?;
        let vault_id = owner
            .vault()
            .ok_or(DirectoryError::GuestSharing)?
            .to_owned();
        let email = match new {
            NewMember::Email { email, .. } => Some(normalize_email(email)?),
            NewMember::User(_) => None,
        };
        let code = new_pairing_code()?;
        self.db().in_transaction(|tx| {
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
            if user.id == owner.id {
                return Err(DirectoryError::SharingWithOwner);
            }
            if !shares::upsert(tx, page_id, &vault_id, user.id, level.as_str())? {
                return Err(DirectoryError::PageIdTaken);
            }
            let share = shares::get(tx, page_id, user.id)?
                .ok_or(DirectoryError::Db(rusqlite::Error::QueryReturnedNoRows))?;
            Ok(AddedShare { share, invite })
        })
    }

    // Ends `user`'s share of page `page_id` of `vault_id`.
    pub fn unshare_page(&self, vault_id: &str, page_id: &str, user: &str) -> DirectoryResult<()> {
        let db = self.db();
        let user = users::by_name(db.conn(), user)?
            .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
        match shares::delete(db.conn(), vault_id, page_id, user.id)? {
            true => Ok(()),
            false => Err(DirectoryError::UnknownShare(user.name)),
        }
    }

    // Ends every share and public link of each page in `page_ids`.
    pub fn end_page_shares(&self, vault_id: &str, page_ids: &[String]) -> DirectoryResult<()> {
        self.db().in_transaction(|tx| {
            for page_id in page_ids {
                shares::delete_page(tx, vault_id, page_id)?;
                links::delete_page(tx, vault_id, page_id)?;
            }
            Ok(())
        })
    }

    // Suspends a missing page's shares and links, or resumes them once it is back.
    pub fn set_page_found(
        &self,
        vault_id: &str,
        page_id: &str,
        found: Option<(&str, &str)>,
    ) -> DirectoryResult<()> {
        let db = self.db();
        shares::set_active(db.conn(), vault_id, page_id, found.is_some())?;
        links::set_active(db.conn(), vault_id, page_id, found.is_some())?;
        if let Some((path, title)) = found {
            shares::set_page_path(db.conn(), vault_id, page_id, path, title)?;
        }
        Ok(())
    }

    // Notes that `user_id` was served `projected` for the owner's version `raw`.
    pub fn record_base(&self, user_id: i64, projected: &str, raw: &str) -> DirectoryResult<()> {
        let db = self.db();
        shares::delete_bases_before(db.conn(), now() - SHARE_BASE_KEEP_SECS)?;
        Ok(shares::record_base(db.conn(), user_id, projected, raw)?)
    }

    pub fn raw_base(&self, user_id: i64, projected: &str) -> DirectoryResult<Option<String>> {
        Ok(shares::raw_base(self.db().conn(), user_id, projected)?)
    }

    // The owner's versions `user_id` was served of late, newest first.
    pub fn recent_bases(&self, user_id: i64) -> DirectoryResult<Vec<String>> {
        Ok(shares::recent_bases(
            self.db().conn(),
            user_id,
            MAX_RECENT_BASES,
        )?)
    }

    pub fn record_upload(&self, upload: &shares::Upload) -> DirectoryResult<()> {
        Ok(shares::insert_upload(self.db().conn(), upload)?)
    }

    // What `user_id`'s comment operation `op_id` on `vault_id` answered, once applied.
    pub fn comment_reply(
        &self,
        user_id: i64,
        vault_id: &str,
        op_id: &str,
    ) -> DirectoryResult<Option<String>> {
        Ok(comment_ops::reply(
            self.db().conn(),
            user_id,
            vault_id,
            op_id,
        )?)
    }

    // Notes that comment operation `op_id` was applied and answered `reply`.
    pub fn record_comment_reply(
        &self,
        user_id: i64,
        vault_id: &str,
        op_id: &str,
        reply: &str,
    ) -> DirectoryResult<()> {
        let db = self.db();
        comment_ops::delete_before(db.conn(), now() - COMMENT_OP_KEEP_SECS)?;
        Ok(comment_ops::record(
            db.conn(),
            user_id,
            vault_id,
            op_id,
            reply,
        )?)
    }
}

fn level_of(share: &ShareRow) -> DirectoryResult<Level> {
    Level::parse(&share.level).ok_or_else(|| {
        DirectoryError::Db(rusqlite::Error::InvalidColumnName(format!(
            "level of share {}",
            share.page_id
        )))
    })
}

// What one guest sees of a share root now: where it is, their levels in it and the
// attachments they can see.
#[derive(Clone, Debug)]
pub struct ShareView {
    pub scope: ShareScope,
    // The root's title as the guest sees it.
    pub title: String,
    owner_title: String,
    key: Vec<u8>,
    level: Level,
    // The guest's shares on pages below the root, which raise the level under them.
    nested: Vec<(ShareScope, Level)>,
    // Visible attachments by owner file name, to the name the guest knows them by.
    attachments: HashMap<String, String>,
}

// Where a resolution found the root page: `None` when no page holds its id.
pub enum Resolved {
    Root(ShareView),
    // The page is inside another of the guest's shares, so it is no root of its own.
    Nested,
    Missing,
}

impl ShareView {
    pub fn resolve(vault: &Vault, grant: &Grant) -> Result<Resolved, VaultError> {
        let Some(root) = locate(vault, &grant.page_id, grant.last_path.as_deref())? else {
            return Ok(Resolved::Missing);
        };
        let scope = ShareScope::new(root.as_str());
        let mut nested = Vec::new();
        for (page_id, level, last) in &grant.others {
            let Some(path) = locate(vault, page_id, last.as_deref())? else {
                continue;
            };
            if path == root {
                continue;
            }
            if ShareScope::new(path.as_str())
                .to_guest(root.as_str())
                .is_some()
            {
                return Ok(Resolved::Nested);
            }
            if scope.to_guest(path.as_str()).is_some() {
                nested.push((ShareScope::new(path.as_str()), *level));
            }
        }
        let mut attachments: HashMap<String, String> = vault
            .shared_embeds(&scope)?
            .into_iter()
            .map(|name| (name.clone(), name))
            .collect();
        for (guest, owner) in &grant.uploads {
            attachments.insert(owner.clone(), guest.clone());
        }
        let (text, _) = vault.read(&root)?;
        let text = String::from_utf8_lossy(&text);
        let projection = Projection::new(&scope, &grant.key, &attachments);
        let title = NoteFacts::extract(&root, &projection.project(&text)).title;
        Ok(Resolved::Root(Self {
            scope,
            title,
            owner_title: NoteFacts::extract(&root, &text).title,
            key: grant.key.clone(),
            level: grant.level,
            nested,
            attachments,
        }))
    }

    // The guest's level at owner note `owner`, raised by any share below the root over it.
    pub fn level_at(&self, owner: &str) -> Level {
        self.nested
            .iter()
            .filter(|(scope, _)| scope.to_guest(owner).is_some())
            .map(|(_, level)| *level)
            .fold(self.level, Level::max)
    }

    // The highest level anywhere in the root.
    pub fn top_level(&self) -> Level {
        self.nested
            .iter()
            .map(|(_, level)| *level)
            .fold(self.level, Level::max)
    }

    pub fn projection(&self) -> Projection<'_> {
        Projection::new(&self.scope, &self.key, &self.attachments)
    }

    // The owner's path for guest path `guest`, when the guest can see what is there: a note
    // in the namespace, or a visible attachment.
    pub fn owner_path(&self, guest: &VaultPath) -> Option<VaultPath> {
        let owner = self.projection().owner_path(guest.as_str())?;
        VaultPath::parse(&owner).ok()
    }

    // The guest's path for owner path `owner`, when they can see it.
    pub fn guest_path(&self, owner: &str) -> Option<String> {
        self.projection().guest_path(owner)
    }

    // Whether owner path `owner` is the root page itself.
    pub fn is_root(&self, owner: &str) -> bool {
        self.scope.root() == owner
    }
}

// A share root as its guest lists it.
#[derive(Clone, Debug)]
pub struct SharedRoot {
    pub grant: Grant,
    // The root's name in `@shared/<slug>/` paths, unique among the guest's roots.
    pub slug: String,
    pub title: String,
    // The highest level the guest has anywhere in it.
    pub level: Level,
}

// Runs `work` on the owner's vault thread with the root as the guest sees it now, keeping
// the share's state in step: suspended while no page holds its id (binned or gone), resumed
// once one does. `None` when it is no root now.
pub async fn with_view<T: Send + 'static>(
    directory: &Arc<Directory>,
    hosted: &HostedVault,
    grant: Grant,
    work: impl FnOnce(&mut Vault, &ShareView) -> T + Send + 'static,
) -> DirectoryResult<Option<T>> {
    let seen = grant.clone();
    let (found, done) = hosted
        .run_for_guest(move |vault| -> Result<_, VaultError> {
            Ok(match ShareView::resolve(vault, &seen)? {
                Resolved::Root(view) => {
                    let found = Some((view.scope.root(), view.owner_title.clone()));
                    (Some(found), Some(work(vault, &view)))
                }
                Resolved::Nested => (None, None),
                Resolved::Missing => (Some(None), None),
            })
        })
        .await
        .map_err(|_| DirectoryError::UnknownVault(grant.vault_id.clone()))??;
    let changed = match &found {
        Some(Some((path, _))) => !grant.active || grant.last_path.as_ref() != Some(path),
        Some(None) => grant.active,
        None => false,
    };
    if let (true, Some(found)) = (changed, found) {
        let directory = Arc::clone(directory);
        tokio::task::spawn_blocking(move || {
            let found = found
                .as_ref()
                .map(|(path, title)| (path.as_str(), title.as_str()));
            directory.set_page_found(&grant.vault_id, &grant.page_id, found)
        })
        .await
        .map_err(|error| DirectoryError::Io(std::io::Error::other(error)))??;
    }
    Ok(done)
}

// Every share root `user` has now, with its slug, title and level.
pub async fn roots_of(
    directory: &Arc<Directory>,
    vaults: &VaultHost,
    user: &UserRow,
) -> DirectoryResult<Vec<SharedRoot>> {
    let grants = {
        let directory = Arc::clone(directory);
        let user = user.clone();
        tokio::task::spawn_blocking(move || directory.grants_of(&user))
            .await
            .map_err(|error| DirectoryError::Io(std::io::Error::other(error)))??
    };
    let mut found = Vec::new();
    for grant in grants {
        let Some(hosted) = vaults.get_or_open(&grant.vault_id).await else {
            continue;
        };
        let seen = with_view(directory, &hosted, grant.clone(), |_, view| {
            (
                view.scope.stem().to_owned(),
                view.title.clone(),
                view.top_level(),
            )
        })
        .await?;
        if let Some(seen) = seen {
            found.push((grant, seen));
        }
    }
    let slugs = root_slugs(found.iter().map(|(_, (stem, _, _))| stem.as_str()));
    Ok(found
        .into_iter()
        .zip(slugs)
        .map(|((grant, (_, title, level)), slug)| SharedRoot {
            grant,
            slug,
            title,
            level,
        })
        .collect())
}

// A page of the owner's vault as share routes name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedPage {
    pub page_id: Option<String>,
    pub path: String,
    pub title: String,
}

// Note `path` with its page id and title.
pub fn page_at(vault: &Vault, path: &VaultPath) -> Result<SharedPage, VaultError> {
    let (bytes, _) = vault.read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(SharedPage {
        page_id: vault_core::page_id(&text),
        path: path.as_str().to_owned(),
        title: NoteFacts::extract(path, &text).title,
    })
}

// The pages above `path` (its parent page, then that one's, ...) that exist.
pub fn ancestors(vault: &Vault, path: &str) -> Result<Vec<SharedPage>, VaultError> {
    let mut pages = Vec::new();
    let mut slug = path.strip_suffix(".md").unwrap_or(path);
    while let Some((parent, _)) = slug.rsplit_once('/') {
        slug = parent;
        let Ok(parent) = VaultPath::parse(&format!("{parent}.md")) else {
            continue;
        };
        match page_at(vault, &parent) {
            Ok(page) => pages.push(page),
            Err(VaultError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(pages)
}

// The page ids of note `path` and every page below it.
pub fn subtree_page_ids(vault: &Vault, path: &VaultPath) -> Result<Vec<String>, VaultError> {
    let mut ids = Vec::new();
    for file in vault.shared_notes(&ShareScope::new(path.as_str()))? {
        if let Some(id) = page_at(vault, &file.owner)?.page_id {
            ids.push(id);
        }
    }
    Ok(ids)
}

// Where each page id is now, by id; ids no page holds are left out.
pub fn locate_all(
    vault: &Vault,
    page_ids: &[String],
) -> Result<HashMap<String, VaultPath>, VaultError> {
    let mut found = HashMap::new();
    for page_id in page_ids {
        if let Some(path) = locate(vault, page_id, None)? {
            found.insert(page_id.clone(), path);
        }
    }
    Ok(found)
}

// The note holding `page_id`: the one at its last known path when several do.
fn locate(
    vault: &Vault,
    page_id: &str,
    last: Option<&str>,
) -> Result<Option<VaultPath>, VaultError> {
    let paths = vault.pages_with_id(page_id)?;
    let last = last.and_then(|last| paths.iter().find(|path| path.as_str() == last).cloned());
    Ok(last.or_else(|| paths.into_iter().next()))
}

// Each root's slug for one guest: its file stem, numbered `-2`, … where stems repeat, in
// the order given.
pub fn root_slugs<'a>(stems: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    stems
        .into_iter()
        .map(|stem| {
            let base = stem.to_ascii_lowercase();
            let count = seen.entry(base.clone()).or_default();
            *count += 1;
            match *count {
                1 => base,
                n => format!("{base}-{n}"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_order_and_parse() {
        assert!(Level::View < Level::Comment && Level::Comment < Level::Edit);
        assert_eq!(Level::parse("comment"), Some(Level::Comment));
        assert_eq!(Level::parse("owner"), None);
    }

    #[test]
    fn repeated_stems_are_numbered() {
        assert_eq!(
            root_slugs(["acme", "notes", "Acme"]),
            ["acme", "notes", "acme-2"]
        );
    }
}
