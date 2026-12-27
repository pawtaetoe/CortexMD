// Share roots on the device routes (docs/02 §4, Share Roots; docs/06 §10): sync, history,
// presence and comments on `p-<page_id>` serve only the caller's visible set, at paths
// relative to the root's folder, with links projected (Link Projection). Every check runs on
// the owner's vault thread in the same task as the work it guards. A path outside the
// visible set answers exactly as one that doesn't exist; an action above the caller's level
// is POLICY_DENIED. The root itself can't be moved or deleted from a share.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cortex_mcp::links::{self, Checked};
use vault_core::{
    Actor, ActorKind, CommentOp, Commented, ErrorCode, LinkCheck, Manifest, ManifestEntry, Merge,
    Projection, PushReply, Pushed, RemoteFile, RevHash, Vault, VaultError, VaultPath, block_last,
    check_member_keys, keep_member_keys, link_guest_text, merge_guest, note_text,
    reopen_frontmatter, with_review_of,
};

use crate::db::shares::Upload;
use crate::db::users::UserRow;
use crate::domain::directory::{DeviceSession, Directory};
use crate::domain::events::ServerEvent;
use crate::domain::git::Git;
use crate::domain::history::{self, VaultChange};
use crate::domain::secrets::random_hex;
use crate::domain::shares::{self, Grant, Level, ShareView, is_share_root};
use crate::domain::vault_host::HostedVault;
use crate::http::{ApiError, AppState, blocking};

pub(crate) use vault_core::ATTACHMENTS_PREFIX as ATTACHMENTS_DIR;
// Random bytes in a guest upload's fresh attachment id: 12 hex characters.
pub(crate) const UPLOAD_ID_BYTES: usize = 6;
// Opens a link or embed of a token (docs/06 §10, Link Projection).
const TOKEN_LINK: &str = "[[?";
// Most bytes of earlier versions one save looks through for a pasted link's target.
const MAX_EARLIER_BYTES: usize = 4 * 1024 * 1024;

// A share root the caller has a share of, before it is resolved on the owner's vault.
pub struct Root {
    hosted: Arc<HostedVault>,
    grant: Grant,
    // Who asks, among all guests.
    asker: String,
}

// The share root `vault_id` for `user`; NOT_FOUND as for any vault they can't open.
pub async fn open(state: &AppState, user: &UserRow, vault_id: &str) -> Result<Root, ApiError> {
    let directory = Arc::clone(&state.directory);
    let (asking, id) = (user.clone(), vault_id.to_owned());
    let grant = blocking(move || Ok(directory.grant(&asking, &id)?))
        .await?
        .ok_or_else(|| ApiError::not_found("vault"))?;
    let hosted = state
        .vaults
        .get_or_open(&grant.vault_id)
        .await
        .ok_or_else(|| ApiError::not_found("vault"))?;
    Ok(Root {
        hosted,
        grant,
        asker: user.name.clone(),
    })
}

// `work` on the owner's vault thread with the root of `grant` as its guest sees it now, done
// again once the links in what it stores are checked, away from that thread and in turn with
// other work of the guest `asker` names; `None` when it is no root now.
pub(crate) async fn with_checked_view<T: Send + 'static>(
    state: &AppState,
    hosted: &HostedVault,
    grant: &Grant,
    asker: &str,
    guest: &str,
    work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Clone + Send + 'static,
) -> Result<Option<T>, ApiError> {
    for _ in 0..links::MAX_TRIES {
        let done = shares::with_view(&state.directory, hosted, grant.clone(), work.clone()).await?;
        let check = match done.transpose() {
            Err(ApiError::Vault(VaultError::LinksUnchecked(check))) => *check,
            done => return done,
        };
        let passed = match links::passed(check, asker).await {
            Checked::Passed(id) => id,
            Checked::Failed => return Err(ApiError::Vault(LinkCheck::refusal(guest))),
            Checked::TooLarge => return Err(ApiError::Vault(VaultError::PageTooLarge)),
            Checked::TooSlow => return Err(ApiError::Vault(VaultError::PageTooSlow)),
            Checked::Faulty => return Err(ApiError::Vault(VaultError::LinksUncheckable)),
            Checked::Busy => break,
        };
        hosted
            .service
            .run(|vault| vault.links_passed(passed))
            .await
            .map_err(|_| ApiError::not_found("vault"))?;
    }
    // The page keeps changing meanwhile, or this guest has saves waiting.
    Err(ApiError::RateLimited(Duration::from_secs(1)))
}

impl Root {
    // The owner's vault, where an upload is received.
    pub fn into_hosted(self) -> Arc<HostedVault> {
        self.hosted
    }

    // `work` on the owner's vault thread with the root as the caller sees it now.
    async fn run<T: Send + 'static>(
        &self,
        state: &AppState,
        work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        shares::with_view(&state.directory, &self.hosted, self.grant.clone(), work)
            .await?
            .unwrap_or_else(|| Err(ApiError::not_found("vault")))
    }

    // `run` for work that changes the vault, while the caller may still make changes.
    async fn change<T: Send + 'static>(
        &self,
        state: &AppState,
        session: &DeviceSession,
        work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let caller = self.caller(state, session);
        self.run(state, move |vault, view| {
            caller.check()?;
            work(vault, view)
        })
        .await
    }

    // `change` for work that stores text the caller wrote to their note `guest`.
    async fn change_checked<T: Send + 'static>(
        &self,
        state: &AppState,
        session: &DeviceSession,
        guest: &str,
        work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Clone + Send + 'static,
    ) -> Result<T, ApiError> {
        let caller = self.caller(state, session);
        let work = move |vault: &mut Vault, view: &ShareView| {
            caller.check()?;
            work(vault, view)
        };
        with_checked_view(state, &self.hosted, &self.grant, &self.asker, guest, work)
            .await?
            .ok_or_else(|| ApiError::not_found("vault"))
    }

    fn caller(&self, state: &AppState, session: &DeviceSession) -> Caller {
        Caller {
            directory: Arc::clone(&state.directory),
            session: session.clone(),
            share_vault_id: self.grant.share_vault_id(),
        }
    }
}

// Who asked for a change through a share root.
#[derive(Clone)]
struct Caller {
    directory: Arc<Directory>,
    session: DeviceSession,
    share_vault_id: String,
}

impl Caller {
    // Whether they are still signed in and have the share; checked on the vault thread right
    // before the change, as either may have ended while the request waited.
    fn check(&self) -> Result<(), ApiError> {
        self.directory.check_signed_in(&self.session)?;
        self.directory
            .grant(&self.session.user, &self.share_vault_id)?
            .map(drop)
            .ok_or_else(|| ApiError::not_found("vault"))
    }
}

// The one answer for a path outside the visible set, whether or not anything is there.
pub(crate) fn hidden() -> ApiError {
    ApiError::not_found("file")
}

// A vault error as the guest may see it: never naming an owner path.
pub(crate) fn guest_error(error: VaultError, guest: &str) -> ApiError {
    match error {
        VaultError::NotFound(_) => hidden(),
        VaultError::PathInvalid { reason, .. } => ApiError::Vault(VaultError::PathInvalid {
            path: guest.to_owned(),
            reason,
        }),
        VaultError::AmbiguousQuote { quote, matches, .. } => {
            ApiError::Vault(VaultError::AmbiguousQuote {
                path: guest.to_owned(),
                quote,
                matches,
            })
        }
        VaultError::AlreadyExists(_) => ApiError::Code(
            ErrorCode::AlreadyExists,
            Some(format!("{guest} already exists")),
        ),
        error @ (VaultError::FrontmatterInvalid
        | VaultError::TooLarge { .. }
        | VaultError::PageTooLarge
        | VaultError::LinksUnchecked(_)) => ApiError::Vault(error),
        error => ApiError::Internal(error.to_string()),
    }
}

fn conflict(guest: &str, current: RevHash) -> ApiError {
    ApiError::Vault(VaultError::Conflict {
        path: guest.to_owned(),
        current,
    })
}

// POLICY_DENIED unless the caller's level at owner note `owner` is at least `needed`.
pub(crate) fn need(view: &ShareView, owner: &str, needed: Level) -> Result<(), ApiError> {
    let level = view.level_at(owner);
    if level >= needed {
        return Ok(());
    }
    Err(ApiError::denied(match level {
        Level::View => "You can only view this page.",
        Level::Comment | Level::Edit => "You can comment on this page but not edit it.",
    }))
}

// The owner's path of guest note `guest`, when it is in the root's namespace.
pub(crate) fn owner_note(view: &ShareView, guest: &VaultPath) -> Result<VaultPath, ApiError> {
    view.scope
        .to_owner(guest.as_str())
        .and_then(|owner| VaultPath::parse(&owner).ok())
        .ok_or_else(hidden)
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn projected(projection: &Projection, bytes: &[u8]) -> String {
    projection.project(&text(bytes))
}

// Whether `text` may hold a token that stands for a hidden link.
pub(crate) fn holds_tokens(text: &str) -> bool {
    text.contains(TOKEN_LINK)
}

// A note as link holders see and save it: its comments last, so a save can keep them apart.
pub(crate) fn link_text(bytes: &[u8]) -> String {
    block_last(&text(bytes)).into_owned()
}

// Records each `(projected, raw)` hash pair the caller was served, for merging their pushes.
async fn record_bases(state: &AppState, user_id: i64, bases: Vec<(RevHash, RevHash)>) {
    if bases.is_empty() {
        return;
    }
    let directory = Arc::clone(&state.directory);
    let recorded = blocking(move || {
        for (projected, raw) in bases {
            directory.record_base(user_id, projected.as_str(), raw.as_str())?;
        }
        Ok(())
    })
    .await;
    if let Err(error) = recorded {
        tracing::error!(?error, "Couldn't record a served base");
    }
}

// Every visible path with its projected hash; always full, as nothing outside is listed.
pub async fn manifest(
    state: &AppState,
    user: &UserRow,
    vault_id: &str,
) -> Result<Manifest, ApiError> {
    let root = open(state, user, vault_id).await?;
    root.run(state, |vault, view| {
        let all = vault
            .sync_manifest(0, None)
            .map_err(|error| guest_error(error, ""))?;
        let projection = view.projection();
        let mut entries = Vec::new();
        for entry in all.entries.into_iter().filter(|entry| !entry.deleted) {
            let Some(guest) = view.guest_path(&entry.path) else {
                continue;
            };
            let hash = match entry.path.ends_with(".md") {
                true => {
                    let path = VaultPath::parse(&entry.path)?;
                    match vault.read(&path) {
                        Ok((bytes, _)) => Some(
                            RevHash::of(projected(&projection, &bytes).as_bytes())
                                .as_str()
                                .to_owned(),
                        ),
                        Err(VaultError::NotFound(_)) => continue,
                        Err(error) => return Err(guest_error(error, &guest)),
                    }
                }
                false => entry.hash,
            };
            entries.push(ManifestEntry {
                path: guest,
                hash,
                deleted: false,
                seq: entry.seq,
            });
        }
        Ok(Manifest {
            server_version: all.server_version,
            min_client_version: all.min_client_version,
            epoch: all.epoch,
            seq: all.seq,
            full: true,
            entries,
            moves: Vec::new(),
        })
    })
    .await
}

pub async fn get_file(
    state: &AppState,
    user: &UserRow,
    vault_id: &str,
    path: VaultPath,
) -> Result<RemoteFile, ApiError> {
    let root = open(state, user, vault_id).await?;
    let (file, base) = root
        .run(state, move |vault, view| {
            let owner = view.owner_path(&path).ok_or_else(hidden)?;
            let file = vault
                .sync_file(&owner)
                .map_err(|error| guest_error(error, path.as_str()))?;
            if !owner.is_note() {
                return Ok((file, None));
            }
            let bytes = projected(&view.projection(), &file.bytes).into_bytes();
            let hash = RevHash::of(&bytes);
            let base = (hash.clone(), file.hash);
            let file = RemoteFile {
                bytes,
                hash,
                seq: file.seq,
            };
            Ok((file, Some(base)))
        })
        .await?;
    record_bases(state, user.id, base.into_iter().collect()).await;
    Ok(file)
}

// A push of `bytes` to guest path `path`, made on projected `base`. A note is mapped back to
// the owner's links and merged in projected text; an attachment the guest can't see is
// stored under a fresh id, never reusing a file with the same bytes.
pub async fn put_file(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: VaultPath,
    bytes: Vec<u8>,
    base: Option<RevHash>,
) -> Result<PushReply, ApiError> {
    let user = &session.user;
    let root = open(state, user, vault_id).await?;
    let actor = Actor::new(&user.name, ActorKind::Sync);
    if path.as_str().starts_with(ATTACHMENTS_DIR) {
        return upload(state, &root, session, path, bytes, actor).await;
    }
    let directory = Arc::clone(&state.directory);
    let (user_id, served) = (user.id, base.clone());
    let holds_tokens = holds_tokens(&String::from_utf8_lossy(&bytes));
    let (raw_base, earlier) = blocking(move || {
        let raw_base = match served {
            Some(served) => directory.raw_base(user_id, served.as_str())?,
            None => None,
        };
        let earlier = match holds_tokens {
            true => directory.recent_bases(user_id)?,
            false => Vec::new(),
        };
        Ok((raw_base, earlier))
    })
    .await?;
    let raw_base = raw_base.and_then(|raw| RevHash::parse(&raw));
    let guest = path.as_str().to_owned();
    let (reply, served) = root
        .change_checked(state, session, &guest, move |vault, view| {
            let owner = owner_note(view, &path)?;
            need(view, owner.as_str(), Level::Edit)?;
            let guest = path.as_str();
            let pushed = String::from_utf8(bytes).map_err(|_| {
                ApiError::Vault(VaultError::PathInvalid {
                    path: guest.to_owned(),
                    reason: "a note must be UTF-8 text",
                })
            })?;
            let saved = save_projected(
                vault,
                view,
                &owner,
                guest,
                &pushed,
                Pushing {
                    base: base.as_ref(),
                    raw_base: raw_base.as_ref(),
                    earlier: &earlier,
                    actor: &actor,
                    keep_comments: false,
                },
            )?;
            let reply = PushReply {
                merged: saved.text != pushed,
                hash: Some(saved.hash.as_str().to_owned()),
                seq: saved.seq,
            };
            Ok((reply, (saved.hash, saved.raw)))
        })
        .await?;
    record_bases(state, user.id, vec![served]).await;
    Ok(reply)
}

// What a save on projected text was made on, and by whom.
pub(crate) struct Pushing<'a> {
    // The projected hash the text was edited from.
    pub base: Option<&'a RevHash>,
    // The owner's hash that projected base was served from, when known.
    pub raw_base: Option<&'a RevHash>,
    // Hashes of the owner's versions the guest was served, newest first, for links they paste
    // back after a save without them; needed only when the text holds tokens.
    pub earlier: &'a [String],
    pub actor: &'a Actor,
    // Whether the note's review block stays as stored, whatever the pushed text holds.
    pub keep_comments: bool,
}

// A save as stored: its projected text and hash, the owner's hash and the sync seq.
pub(crate) struct Saved {
    pub text: String,
    pub hash: RevHash,
    pub raw: RevHash,
    pub seq: i64,
}

// Saves projected text `pushed` to owner note `owner`, mapped back to the owner's links and
// three-way merged in projected text when the note moved on since `base`; `CONFLICT` when
// the merge can't settle. With `keep_comments` the review block takes no part: the stored one
// goes back as it was. The page's id and write policy always do. Errors name the note by guest
// path `guest`.
pub(crate) fn save_projected(
    vault: &mut Vault,
    view: &ShareView,
    owner: &VaultPath,
    guest: &str,
    pushed: &str,
    pushing: Pushing,
) -> Result<Saved, ApiError> {
    let Pushing {
        base,
        raw_base,
        earlier,
        actor,
        keep_comments,
    } = pushing;
    // The part of a text the save may change.
    let editable: fn(&str) -> &str = match keep_comments {
        true => note_text,
        false => |text| text,
    };
    // Cleaned before the merge, so it compares what an earlier save of the same text stored.
    let incoming = |served: &str| {
        let text = match keep_comments {
            true => link_guest_text(pushed, served),
            false => pushed.to_owned(),
        };
        reopen_frontmatter(text, served)
    };
    let read: fn(&[u8]) -> String = match keep_comments {
        true => link_text,
        false => text,
    };
    let projection = view.projection();
    let current = match vault.read(owner) {
        Ok((bytes, hash)) => Some((read(&bytes), hash)),
        Err(VaultError::NotFound(_)) => None,
        Err(error) => return Err(guest_error(error, guest)),
    };
    let mut left = MAX_EARLIER_BYTES;
    let mut read_back = Vec::new();
    // A version no longer kept, or unreadable, only leaves a token as it is.
    let earlier = earlier
        .iter()
        .filter_map(|raw| vault.sync_base(&RevHash::parse(raw)?).ok()?)
        .map_while(|bytes| {
            left = left.checked_sub(bytes.len())?;
            Some(text(&bytes))
        })
        .inspect(|text| read_back.push(text.clone()));
    let kept = current.as_ref().map_or("", |(text, _)| text.as_str());
    let seen = projection.project(kept);
    // An app may send more than a web page can.
    let refused = |error: VaultError| guest_error(error, guest);
    Projection::check_size(pushed, &seen).map_err(refused)?;
    let joined = |text: &str| match keep_comments {
        true => with_review_of(text, kept).ok_or_else(|| {
            ApiError::Vault(VaultError::PathInvalid {
                path: guest.to_owned(),
                reason: "the page's text would take in its comments",
            })
        }),
        false => Ok(text.to_owned()),
    };
    // No guest changes the page's id, which finds it, or its write policy, which lets agents in.
    // Both go in before the links are mapped back, so what that shows is checked on the text to
    // store. Text to refuse is refused first, as a block above it would hide that its
    // frontmatter is left open.
    let with_keys = |text: &str| {
        joined(text)?;
        Ok::<_, ApiError>(keep_member_keys(text, &seen))
    };
    let mut known: Vec<String> = current.iter().map(|(text, _)| text.clone()).collect();
    let raw = match &current {
        None => {
            let raw = projection.unproject(&with_keys(&incoming(""))?, &[]);
            projection.restore_links(raw.map_err(refused)?, &[], earlier)
        }
        Some((current, _)) => {
            let seen_hash = RevHash::of(seen.as_bytes());
            if base == Some(&seen_hash) || seen == pushed {
                let known = [current.as_str()];
                let raw = projection.unproject(&with_keys(&incoming(current))?, &known);
                projection.restore_links(raw.map_err(refused)?, &known, earlier)
            } else {
                let base_text = raw_base
                    .map(|raw| vault.sync_base(raw))
                    .transpose()
                    .map_err(|error| guest_error(error, guest))?
                    .flatten()
                    .map(|bytes| read(&bytes));
                let merged = base_text.as_ref().and_then(|base_text| {
                    let base_seen = projection.project(base_text);
                    (Some(&RevHash::of(base_seen.as_bytes())) == base).then(|| {
                        let incoming = incoming(base_text);
                        merge_guest(editable(&base_seen), editable(&seen), &incoming)
                    })
                });
                let Some(Merge::Clean(merged)) = merged else {
                    return Err(conflict(guest, seen_hash));
                };
                let texts = [current.as_str(), base_text.as_deref().unwrap_or_default()];
                let raw = projection.unproject(&with_keys(&merged)?, &texts);
                let raw = projection.restore_links(raw.map_err(refused)?, &texts, earlier);
                known.extend(base_text);
                raw
            }
        }
    };
    let raw = joined(&raw.map_err(refused)?)?;
    // Putting a link back can close a YAML quote around a key.
    check_member_keys(owner, &raw, kept).map_err(|error| guest_error(error, guest))?;
    known.append(&mut read_back);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    vault
        .check_links(&projection, guest, pushed, &raw, &known)
        .map_err(|error| guest_error(error, guest))?;
    let expected = current.map(|(_, hash)| hash);
    let stored = vault
        .sync_push_checked(owner, raw.as_bytes(), expected.as_ref(), actor)
        .map_err(|error| match error {
            VaultError::Conflict { .. } => conflict(guest, RevHash::of(seen.as_bytes())),
            error => guest_error(error, guest),
        })?;
    let (stored, seq) = match stored {
        Pushed::Accepted { seq, .. } => (raw.into_bytes(), seq),
        Pushed::Merged { bytes, seq, .. } => (bytes, seq),
    };
    let seen = projection.project(&read(&stored));
    Ok(Saved {
        hash: RevHash::of(seen.as_bytes()),
        raw: RevHash::of(&stored),
        text: seen,
        seq,
    })
}

// An attachment push: one the guest can already see is kept as it is (attachments never
// change); any other is stored under a fresh random id, mapped from the name the guest gave.
async fn upload(
    state: &AppState,
    root: &Root,
    session: &DeviceSession,
    path: VaultPath,
    bytes: Vec<u8>,
    actor: Actor,
) -> Result<PushReply, ApiError> {
    let fresh =
        random_hex(UPLOAD_ID_BYTES).map_err(|error| ApiError::Internal(error.to_string()))?;
    let (reply, uploaded) = root
        .change(state, session, move |vault, view| {
            if view.top_level() < Level::Edit {
                return Err(ApiError::denied("You can't add files to this page."));
            }
            let guest = path.as_str();
            let name = guest.strip_prefix(ATTACHMENTS_DIR).unwrap_or_default();
            if let Some(owner) = view.owner_path(&path) {
                let (current, hash) = vault
                    .read(&owner)
                    .map_err(|error| guest_error(error, guest))?;
                if current != bytes {
                    return Err(conflict(guest, hash));
                }
                let seq = vault
                    .sync_file(&owner)
                    .map_err(|error| guest_error(error, guest))?
                    .seq;
                let reply = PushReply {
                    merged: false,
                    hash: Some(hash.as_str().to_owned()),
                    seq,
                };
                return Ok((reply, None));
            }
            if name.is_empty() || name.contains('/') {
                return Err(hidden());
            }
            let stored = match name.rsplit_once('.') {
                Some((_, ext)) => format!("{fresh}.{ext}"),
                None => fresh,
            };
            let owner = VaultPath::parse(&format!("{ATTACHMENTS_DIR}{stored}"))?;
            let pushed = vault
                .sync_push(&owner, &bytes, None, &actor)
                .map_err(|error| guest_error(error, guest))?;
            let mut reply = PushReply::from(&pushed);
            reply.merged = false;
            reply.hash = Some(RevHash::of(&bytes).as_str().to_owned());
            Ok((reply, Some((name.to_owned(), stored))))
        })
        .await?;
    if let Some((guest_name, owner_name)) = uploaded {
        let directory = Arc::clone(&state.directory);
        let (vault_id, page_id) = (root.grant.vault_id.clone(), root.grant.page_id.clone());
        let user_id = session.user.id;
        blocking(move || {
            Ok(directory.record_upload(&Upload {
                vault_id: &vault_id,
                page_id: &page_id,
                user_id,
                guest_name: &guest_name,
                owner_name: &owner_name,
            })?)
        })
        .await?;
    }
    Ok(reply)
}

// A guest's delete of a page below the root, made on projected `base`.
pub async fn delete_file(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: VaultPath,
    base: RevHash,
) -> Result<PushReply, ApiError> {
    let root = open(state, &session.user, vault_id).await?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    root.change(state, session, move |vault, view| {
        let guest = path.as_str();
        if !path.is_note() {
            return match view.owner_path(&path) {
                Some(_) => Err(ApiError::denied("Attachments stay on a shared page.")),
                None => Err(hidden()),
            };
        }
        let owner = owner_note(view, &path)?;
        if view.is_root(owner.as_str()) {
            return Err(hidden());
        }
        need(view, owner.as_str(), Level::Edit)?;
        let (bytes, hash) = vault
            .read(&owner)
            .map_err(|error| guest_error(error, guest))?;
        let seen = RevHash::of(projected(&view.projection(), &bytes).as_bytes());
        if seen != base {
            return Err(conflict(guest, seen));
        }
        let deleted = vault
            .sync_delete(&owner, &hash, &actor)
            .map_err(|error| guest_error(error, guest))?;
        Ok(PushReply::from(&deleted))
    })
    .await
}

// A guest's move of a page below the root to another path below it. Links to it in pages
// the guest can't see follow in the same commit; the guest's client mends the visible ones.
pub async fn move_file(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    from: VaultPath,
    to: VaultPath,
) -> Result<PushReply, ApiError> {
    let root = open(state, &session.user, vault_id).await?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    root.change(state, session, move |vault, view| {
        let from_owner = owner_note(view, &from)?;
        let to_owner = owner_note(view, &to)?;
        if view.is_root(from_owner.as_str()) {
            return Err(hidden());
        }
        need(view, from_owner.as_str(), Level::Edit)?;
        need(view, to_owner.as_str(), Level::Edit)?;
        let hidden = |owner: &str| view.guest_path(owner).is_none();
        let moved = vault
            .sync_move_rewriting(&from_owner, &to_owner, hidden, &actor)
            .map_err(|error| guest_error(error, to.as_str()))?;
        let mut reply = PushReply::from(&moved);
        let (bytes, _) = vault
            .read(&to_owner)
            .map_err(|error| guest_error(error, to.as_str()))?;
        reply.hash = Some(
            RevHash::of(projected(&view.projection(), &bytes).as_bytes())
                .as_str()
                .to_owned(),
        );
        Ok(reply)
    })
    .await
}

// The owner's path of guest note `guest`, when the share holds that page now.
fn present_note(vault: &Vault, view: &ShareView, guest: &VaultPath) -> Result<VaultPath, ApiError> {
    let owner = owner_note(view, guest)?;
    vault
        .read(&owner)
        .map_err(|error| guest_error(error, guest.as_str()))?;
    Ok(owner)
}

// How a guest sees a note's history.
pub struct HistoryView {
    // What versions are projected through.
    pub view: ShareView,
    // The note is new at its path since the last Git commit, so all of Git's is an earlier
    // note's.
    pub remade: bool,
}

// What the history routes need for guest note `path`: the owner's repository and path, and
// how the guest sees it. Only pages the share holds now have a history.
pub async fn history_target(
    state: &AppState,
    user: &UserRow,
    vault_id: &str,
    path: VaultPath,
) -> Result<(Arc<Git>, PathBuf, VaultPath, HistoryView), ApiError> {
    let root = open(state, user, vault_id).await?;
    let (owner, seen) = root
        .run(state, move |vault, view| {
            let owner = present_note(vault, view, &path)?;
            let seen = HistoryView {
                view: view.clone(),
                remade: vault.uncommitted_deletions()?.contains(owner.as_str()),
            };
            Ok((owner, seen))
        })
        .await?;
    Ok((
        Arc::clone(&state.git),
        root.hosted.root.clone(),
        owner,
        seen,
    ))
}

// Pages of hidden changes one guest read passes over before answering with none.
const HIDDEN_PAGES_SKIPPED: usize = 10;

// Recent changes under guest note `under` (the whole root when None), newest first, at guest
// paths: only commits touching the root's namespace are read, and only pages the share holds
// now are listed, each since it was last missing. Changes made before the root last moved stay
// at its old path.
pub async fn changes(
    state: &AppState,
    user: &UserRow,
    vault_id: &str,
    under: Option<VaultPath>,
    before: Option<String>,
) -> Result<Vec<VaultChange>, ApiError> {
    let root = open(state, user, vault_id).await?;
    let (owner, present) = root
        .run(state, move |vault, view| {
            let owner = match &under {
                Some(guest) => present_note(vault, view, guest)?,
                None => VaultPath::parse(&view.scope.root())?,
            };
            let remade = vault.uncommitted_deletions()?;
            let present: HashMap<String, String> = vault
                .shared_notes(&view.scope)
                .map_err(|error| guest_error(error, ""))?
                .into_iter()
                .filter(|file| !remade.contains(file.owner.as_str()))
                .map(|file| (file.owner.as_str().to_owned(), file.guest))
                .collect();
            Ok((owner, present))
        })
        .await?;
    let (git, repo) = (Arc::clone(&state.git), root.hosted.root.clone());
    blocking(move || {
        let under = history::page_and_below(&owner);
        let mut before = before;
        // A page of only hidden changes is skipped, so the guest's cursor can move on.
        for _ in 0..HIDDEN_PAGES_SKIPPED {
            let mut page = history::recent_changes(&git, &repo, before.as_deref(), &under)?;
            let Some(last) = page.last() else {
                break;
            };
            before = Some(last.commit.clone());
            page.retain(|change| present.contains_key(&change.path));
            let visible: Vec<VaultChange> = history::guest_changes(&git, &repo, page)?
                .into_iter()
                .filter_map(|change| {
                    let path = present.get(&change.path)?.clone();
                    Some(VaultChange { path, ..change })
                })
                .collect();
            if !visible.is_empty() {
                return Ok(visible);
            }
        }
        Ok(Vec::new())
    })
    .await
}

// A heartbeat on a visible page, or on none.
pub async fn presence(
    state: &AppState,
    user: &UserRow,
    vault_id: &str,
    path: Option<VaultPath>,
) -> Result<(), ApiError> {
    let root = open(state, user, vault_id).await?;
    let path = root
        .run(state, move |_, view| {
            if let Some(path) = &path {
                owner_note(view, path)?;
            }
            Ok(path)
        })
        .await?;
    state
        .presence
        .heartbeat(vault_id, user, path.as_ref().map(VaultPath::as_str));
    Ok(())
}

// A comment operation on guest note `path`: commenting needs `comment`, resolving `edit`.
pub async fn comment(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: VaultPath,
    op: CommentOp,
) -> Result<Commented, ApiError> {
    let root = open(state, &session.user, vault_id).await?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let writer = session.user.name.clone();
    let guest = path.as_str().to_owned();
    root.change_checked(state, session, &guest, move |vault, view| {
        let owner = owner_note(view, &path)?;
        let needed = match op {
            CommentOp::Resolve { .. } => Level::Edit,
            _ => Level::Comment,
        };
        need(view, owner.as_str(), needed)?;
        vault
            .comment(&owner, &op, &writer, Some(&view.projection()), &actor)
            .map_err(|error| guest_error(error, path.as_str()))
    })
    .await
}

// The `change` events a guest gets for a change to an owner's vault: one per share root
// of theirs there, with the visible paths only. Shares are read afresh, so an ended one
// stops at once.
pub async fn translate(state: &AppState, user: &UserRow, event: &ServerEvent) -> Vec<ServerEvent> {
    let ServerEvent::Change { vault_id, paths } = event else {
        return Vec::new();
    };
    if is_share_root(vault_id) || user.vault() == Some(vault_id.as_str()) {
        return Vec::new();
    }
    let directory = Arc::clone(&state.directory);
    let (asking, owner) = (user.clone(), vault_id.clone());
    let grants = match blocking(move || Ok(directory.grants_in(&asking, &owner)?)).await {
        Ok(grants) => grants,
        Err(error) => {
            tracing::error!(?error, "Couldn't read a guest's shares");
            return Vec::new();
        }
    };
    let mut events = Vec::new();
    for grant in grants {
        let Some(hosted) = state.vaults.get_or_open(vault_id).await else {
            continue;
        };
        let share_vault_id = grant.share_vault_id();
        let changed = paths.clone();
        let seen = shares::with_view(&state.directory, &hosted, grant, move |_, view| {
            changed
                .iter()
                .filter_map(|path| view.guest_path(path))
                .collect::<Vec<_>>()
        })
        .await;
        if let Ok(Some(seen)) = seen
            && (!seen.is_empty() || paths.is_empty())
        {
            events.push(ServerEvent::Change {
                vault_id: share_vault_id,
                paths: seen,
            });
        }
    }
    events
}
