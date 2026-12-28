// The server side of sync (docs/02 §4): the manifest from `changes`, file transfers, and
// pushes, deletes and moves merged and committed under the vault's write lock.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Result, VaultError};
use crate::index::indexer::vault_files;
use crate::notes::actor::Actor;
use crate::notes::folder::CORTEX_DIR;
use crate::notes::merge::{Merge, merge, merge_unshared};
use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;
use crate::store::writer::{Change, Locked, VaultWriter, normalize_text};
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::log::{self, Departure};
use crate::sync::protocol::{
    MIN_CLIENT_VERSION, Manifest, ManifestEntry, Pushed, RemoteFile, SYNC_VERSION,
};
use crate::vault::{Vault, conflict_copy_bytes, slug_of};

// Hex digits of a new epoch.
const EPOCH_LEN: usize = 32;
// Where a sync route streams an upload before handing it over, inside `.cortex`.
const UPLOADS_DIR: &str = "uploads";

// The folder for uploads in flight to the vault at `root`, on the vault's own filesystem.
pub fn sync_upload_dir(root: &Path) -> PathBuf {
    root.join(CORTEX_DIR).join(UPLOADS_DIR)
}

impl Vault {
    // Makes this vault a sync server: an epoch if it has none, and every file on disk
    // logged as it is now, so the first manifest lists them all. Run at each open, as
    // files may have changed while the server was down.
    pub fn serve_sync(&mut self) -> Result<()> {
        let files = vault_files(self.root())?;
        let epoch = new_epoch(self.root());
        self.writer_mut()?.serve_sync(&epoch, &files)?;
        clear_uploads(self.root());
        Ok(())
    }

    // The changes after `since` (docs/02 §4, Server Sequence), or every live path and kept
    // tombstone when `since` is 0. RESYNC_REQUIRED when `since` is older than retention,
    // newer than this log (an older copy was restored), or `epoch` isn't this server's.
    pub fn sync_manifest(&self, since: i64, epoch: Option<&str>) -> Result<Manifest> {
        let conn = self.serving()?.state().conn();
        let current = log::epoch(conn)?.ok_or(VaultError::ResyncRequired)?;
        let seq = log::max_seq(conn)?;
        let stale = since < log::pruned_through(conn)?
            || since > seq
            || epoch.is_some_and(|epoch| epoch != current);
        if since > 0 && stale {
            return Err(VaultError::ResyncRequired);
        }
        let full = since <= 0;
        Ok(Manifest {
            server_version: SYNC_VERSION.to_owned(),
            min_client_version: MIN_CLIENT_VERSION.to_owned(),
            epoch: current,
            seq,
            full,
            entries: log::entries_since(conn, since.max(0))?,
            moves: if full {
                Vec::new()
            } else {
                log::moves_since(conn, since)?
            },
            base_lost: false,
        })
    }

    // `sync_manifest`, also telling whether the log lost one of `newest`, the newest versions the
    // client synced. Whether, and no more: the rows in their place may be ones it can't see.
    pub fn sync_manifest_after(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest> {
        let mut manifest = self.sync_manifest(since, epoch)?;
        let conn = self.serving()?.state().conn();
        for base in newest {
            manifest.base_lost |= log::lost(conn, base)?;
        }
        Ok(manifest)
    }

    // `sync_manifest_after` for a member who joined at `joined`, in unix seconds, never naming a
    // path deleted or moved away by then:
    // - A full manifest leaves it out, so the app takes it as gone.
    // - Changes naming one are RESYNC_REQUIRED, as the app takes a path left out as unchanged.
    // - Older changes naming none are sent: apps ask for the row at their cursor again, so
    //   refusing them all would resync a quiet vault every round.
    pub fn sync_manifest_joined(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
        joined: i64,
    ) -> Result<Manifest> {
        let mut manifest = self.sync_manifest_after(since, epoch, newest)?;
        let before = log::newest_by(self.serving()?.state().conn(), since, joined)?;
        let is_hidden = |entry: &ManifestEntry| entry.deleted && entry.seq <= before;
        if manifest.full {
            manifest.entries.retain(|entry| !is_hidden(entry));
        } else if manifest.entries.iter().any(is_hidden)
            || manifest.moves.iter().any(|moved| moved.seq <= before)
        {
            return Err(VaultError::ResyncRequired);
        }
        Ok(manifest)
    }

    // A file with the `changes` row it came from (0 if not logged yet).
    pub fn sync_file(&self, path: &VaultPath) -> Result<RemoteFile> {
        self.serving()?;
        let (bytes, hash) = self.read(path)?;
        let seq = self.logged_seq(path, Some(&hash))?;
        Ok(RemoteFile { bytes, hash, seq })
    }

    // A client's version of `path`, made on `base` (`None`: no base, or a create), stored
    // per docs/02 §4, Server Push Handling:
    // - No file here: created, also over a tombstone (edit wins).
    // - Unchanged since `base`, or already this version: stored as sent.
    // - Otherwise a note merges with `base` from the blob store; overlapping edits, a
    //   missing base or an attachment are CONFLICT, the server's version kept.
    pub fn sync_push(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<Pushed> {
        self.push(path, bytes, base, actor, Some(merge))
    }

    // As `sync_push`, for a page no guest sees: it merges all that a shared page's push leaves
    // as a CONFLICT for putting a link in code, where a guest would see it.
    pub fn sync_push_unshared(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<Pushed> {
        self.push(path, bytes, base, actor, Some(merge_unshared))
    }

    // As `sync_push`, but CONFLICT instead of a merge, for text checked as it is to be stored.
    pub fn sync_push_checked(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<Pushed> {
        self.push(path, bytes, base, actor, None)
    }

    // A page renamed only in case may come as deletes and creates, from an app that sends no
    // such move, while another device's sub-page keeps the folder's old name. The folder then
    // follows the page.
    fn push(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
        actor: &Actor,
        merge: Option<MergeFn>,
    ) -> Result<Pushed> {
        match self.push_as_spelled(path, bytes, base, actor, merge) {
            Err(VaultError::AlreadyExists(_)) if self.respell_folders(path, actor)? => {
                self.push_as_spelled(path, bytes, base, actor, merge)
            }
            pushed => pushed,
        }
    }

    fn push_as_spelled(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
        actor: &Actor,
        merge: Option<MergeFn>,
    ) -> Result<Pushed> {
        self.serving()?;
        self.flag_pushed_copy(path)?;
        let pushed = if path.is_note() {
            normalize_text(bytes)
        } else {
            bytes.to_vec()
        };
        let stored = self.writer_mut()?.locked(|locked| {
            let Some(current) = locked.read_exact(path)? else {
                if let Some(base) = base {
                    locked.state().flag_as_before(path, base)?;
                }
                locked.state().flag_arrived(path, &RevHash::of(&pushed))?;
                write(locked, path, &pushed, None, actor)?;
                return Ok(pushed);
            };
            if current == pushed {
                return Ok(current);
            }
            let current_hash = RevHash::of(&current);
            if base == Some(&current_hash) {
                write(locked, path, &pushed, Some(current_hash), actor)?;
                return Ok(pushed);
            }
            let merged = match base.filter(|_| path.is_note()).zip(merge) {
                Some((base, merge)) => merged(locked, base, &current, &pushed, merge)?,
                None => None,
            };
            let Some(merged) = merged else {
                return Err(VaultError::Conflict {
                    path: path.as_str().to_owned(),
                    current: current_hash,
                });
            };
            write(locked, path, &merged, Some(current_hash), actor)?;
            Ok(merged)
        })?;
        self.refresh_index(vec![path.clone()])?;
        let hash = RevHash::of(&stored);
        let seq = self.logged_seq(path, Some(&hash))?;
        self.folder_follows(path, actor);
        Ok(match stored == bytes {
            true => Pushed::Accepted {
                hash: Some(hash),
                seq,
            },
            false => Pushed::Merged {
                bytes: stored,
                hash,
                seq,
            },
        })
    }

    // A client's delete of `path`, made on `base`: done while the server still has `base`,
    // CONFLICT once it has another version (edit wins), nothing if it is already gone. The reply
    // to that has no `seq`, which would tell whether there ever was such a page.
    pub fn sync_delete(
        &mut self,
        path: &VaultPath,
        base: &RevHash,
        actor: &Actor,
    ) -> Result<Pushed> {
        self.serving()?;
        let deleted = self.writer_mut()?.locked(|locked| {
            let Some(current) = locked.read_exact(path)? else {
                return Ok(false);
            };
            let current = RevHash::of(&current);
            if &current != base {
                return Err(VaultError::Conflict {
                    path: path.as_str().to_owned(),
                    current,
                });
            }
            let delete = Change::Delete {
                path: path.clone(),
                expected: current,
                op: None,
            };
            locked.commit(vec![delete], actor)?;
            Ok(true)
        })?;
        self.refresh_index(vec![path.clone()])?;
        let seq = match deleted {
            true => self.logged_seq(path, None)?,
            false => 0,
        };
        Ok(Pushed::Accepted { hash: None, seq })
    }

    // A client's move of one note, logged as a rename (docs/02 §4, Renames). It moves the
    // server's version, whatever edits it has; sub-pages and links follow as their own
    // moves and edits from the client, except in `sync_move_case`.
    pub fn sync_move(&mut self, from: &VaultPath, to: &VaultPath, actor: &Actor) -> Result<Pushed> {
        self.sync_move_with(from, to, Vec::new(), actor)
    }

    // `sync_move` committing `extra` changes, link rewrites, in the same commit. A move only
    // in case leaves them out, as links ignore case.
    pub(crate) fn sync_move_with(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        extra: Vec<Change<'static>>,
        actor: &Actor,
    ) -> Result<Pushed> {
        self.serving()?;
        if !from.is_note() || !to.is_note() {
            return Err(VaultError::PathInvalid {
                path: to.as_str().to_owned(),
                reason: "only notes can be moved",
            });
        }
        if from != to && from.fold_key() == to.fold_key() {
            return self.sync_move_case(from, to, actor);
        }
        let mut refreshed = vec![from.clone(), to.clone()];
        refreshed.extend(extra.iter().map(|change| change.path().clone()));
        let copied_id = self.has_copied_id(from, to)?;
        if copied_id {
            self.flag_by_path(from)?;
        }
        let hash = self.writer_mut()?.locked(|locked| {
            let mut bytes = locked
                .read_exact(from)?
                .ok_or_else(|| VaultError::NotFound(from.as_str().to_owned()))?;
            if !locked.is_free(to)? {
                return Err(VaultError::AlreadyExists(to.as_str().to_owned()));
            }
            let current = RevHash::of(&bytes);
            if copied_id {
                bytes = conflict_copy_bytes(from, bytes);
            }
            let hash = RevHash::of(&bytes);
            let mut changes = vec![
                Change::Write {
                    path: to.clone(),
                    bytes,
                    expected: None,
                    op: None,
                },
                Change::Delete {
                    path: from.clone(),
                    expected: current,
                    op: None,
                },
            ];
            changes.extend(extra);
            let effects = SyncEffects {
                moves: vec![(from.clone(), to.clone())],
                ..SyncEffects::default()
            };
            locked.commit_synced(changes, &effects, actor)?;
            Ok(hash)
        })?;
        self.refresh_index(refreshed)?;
        let seq = self.logged_seq(to, Some(&hash))?;
        self.folder_follows(to, actor);
        Ok(Pushed::Accepted {
            hash: Some(hash),
            seq,
        })
    }

    // A move only in case takes the page's sub-pages along, other devices' too, as they share
    // one folder. The client's own moves of them then find it done.
    fn sync_move_case(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        actor: &Actor,
    ) -> Result<Pushed> {
        // The folders' own names go with the pages they are of. One that can't follow its page
        // stays, as for `folder_follows`.
        let _ = self.respell_folders(to, actor);
        let (from, to) = (self.in_folders_here(from)?, self.in_folders_here(to)?);
        let hash = match (self.read_exact(&from)?, self.read_exact(&to)?) {
            (Some((_, hash)), None) => {
                self.rename_case(&from, &to, &hash, actor)?;
                hash
            }
            (None, Some((_, hash))) => hash,
            (Some((_, hash)), Some(_)) if from == to => hash,
            (Some(_), Some(_)) => return Err(VaultError::AlreadyExists(to.as_str().to_owned())),
            (None, None) => return Err(VaultError::NotFound(from.as_str().to_owned())),
        };
        let seq = self.logged_seq(&to, Some(&hash))?;
        self.folder_follows(&to, actor);
        Ok(Pushed::Accepted {
            hash: Some(hash),
            seq,
        })
    }

    // Gives the sub-page folder of the page now at `path` that page's spelling, so no device is
    // left with the two apart. Its path stays as the client sent it. A folder that can't be
    // renamed stays: the page itself is stored, and its next push or the next start tries again.
    fn folder_follows(&mut self, path: &VaultPath, actor: &Actor) {
        if path.is_note() {
            let _ = self.respell_folder(slug_of(path), actor);
        }
    }

    // A note version a client may have pushed on, while the blob store keeps it.
    pub fn sync_base(&self, hash: &RevHash) -> Result<Option<Vec<u8>>> {
        self.serving()?.sync_blob(hash)
    }

    // The paths deleted or moved away since the last Git commit, even if back by now.
    pub fn uncommitted_deletions(&self) -> Result<HashSet<String>> {
        log::uncommitted_deletions(self.serving()?.state().conn())
    }

    // Each path's deletions and moves away, oldest first, for as long as the log keeps them.
    pub fn departures(&self) -> Result<HashMap<String, Vec<Departure>>> {
        log::departures(self.serving()?.state().conn())
    }

    // Runs `commit` under the write lock with the vault's root and `uncommitted_deletions`,
    // which count as committed once it succeeds.
    pub fn with_git_commit<T, E>(
        &mut self,
        commit: impl FnOnce(&Path, &HashSet<String>) -> std::result::Result<T, E>,
    ) -> Result<std::result::Result<T, E>> {
        let deleted = self.uncommitted_deletions()?;
        let seq = log::max_seq(self.serving()?.state().conn())?;
        let committed = self.with_write_lock(|root| commit(root, &deleted))?;
        if committed.is_ok() {
            log::set_committed_through(self.serving()?.state().conn(), seq)?;
        }
        Ok(committed)
    }

    // Whether this vault serves sync; NOT_FOUND to a client otherwise.
    fn serving(&self) -> Result<&VaultWriter> {
        let writer = self.writer()?;
        match writer.serves_sync() {
            true => Ok(writer),
            false => Err(VaultError::NotFound("sync".to_owned())),
        }
    }

    // The newest row of `path`, if it has `hash` (`None`: deleted); else 0, as another app's
    // change isn't logged yet, and a device takes another hash at that row for a restored log.
    fn logged_seq(&self, path: &VaultPath, hash: Option<&RevHash>) -> Result<i64> {
        let conn = self.serving()?.state().conn();
        let newest = log::latest(conn, path.as_str())?;
        Ok(newest
            .filter(|(logged, _)| logged.as_ref() == hash)
            .map_or(0, |(_, seq)| seq))
    }
}

// The merge of a base, the text here and the text pushed.
type MergeFn = fn(&str, &str, &str) -> Merge;

fn write(
    locked: &mut Locked,
    path: &VaultPath,
    bytes: &[u8],
    expected: Option<RevHash>,
    actor: &Actor,
) -> Result<()> {
    let change = Change::Write {
        path: path.clone(),
        bytes: bytes.to_vec(),
        expected,
        op: None,
    };
    locked.commit(vec![change], actor).map(drop)
}

// The three-way merge of a pushed note with the server's, or `None` when it overlaps, the
// base is no longer kept, or either side isn't UTF-8 text.
fn merged(
    locked: &Locked,
    base: &RevHash,
    current: &[u8],
    pushed: &[u8],
    merge: MergeFn,
) -> Result<Option<Vec<u8>>> {
    let Some(base) = locked.sync_blob(base)? else {
        return Ok(None);
    };
    let base = normalize_text(&base);
    let current = normalize_text(current);
    let texts = (
        std::str::from_utf8(&base),
        std::str::from_utf8(&current),
        std::str::from_utf8(pushed),
    );
    let (Ok(base), Ok(current), Ok(pushed)) = texts else {
        return Ok(None);
    };
    Ok(match merge(base, current, pushed) {
        Merge::Clean(text) => Some(text.into_bytes()),
        Merge::Conflict => None,
    })
}

// A new random-enough epoch: the hash of this vault's place, the time and the process.
fn new_epoch(root: &Path) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let seed = format!("{}:{nanos}:{}", root.display(), std::process::id());
    RevHash::of(seed.as_bytes()).as_str()[..EPOCH_LEN].to_owned()
}

// Uploads cut short by a restart are dropped; the client sends them again.
fn clear_uploads(root: &Path) {
    let _ = std::fs::remove_dir_all(sync_upload_dir(root));
}
