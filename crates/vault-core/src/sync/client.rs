// The client side of sync (docs/02 §4): one round of reconciliation between a device's
// Server-side copy and the server, over any `SyncTransport`.

use std::collections::{BTreeSet, HashMap};

use thiserror::Error;

use crate::error::{ErrorCode, VaultError};
use crate::index::indexer::vault_files;
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;
use crate::store::writer::Change;
use crate::sync::client_state::{self, Cursor};
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::protocol::{
    Manifest, ManifestMove, Pushed, RemoteFile, SYNC_VERSION, version_at_least,
};
use crate::vault::{Vault, conflict_copy_path};

// Numbered conflict copies tried before giving up on a free name.
const MAX_CONFLICT_COPIES: usize = 20;

// How a client reaches its server: HTTP in the apps, in process in tests.
pub trait SyncTransport {
    // Changes after `since` (all paths at 0), refused with RESYNC_REQUIRED when `epoch`
    // isn't the server's or `since` is past retention.
    fn manifest(&self, since: i64, epoch: Option<&str>) -> Result<Manifest, RemoteError>;
    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError>;
    // `base`: the version the client's edit started from, `None` for a create.
    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError>;
    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError>;
    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError>;
}

#[derive(Debug, Error)]
pub enum RemoteError {
    // The server answered with an error code; `current` is its hash on CONFLICT or STALE_REV.
    #[error("the server refused: {message}")]
    Refused {
        code: ErrorCode,
        message: String,
        current: Option<RevHash>,
    },
    // No answer, or one that isn't the protocol; the round stops and is retried later.
    #[error("the server can't be reached: {0}")]
    Unreachable(String),
}

impl From<VaultError> for RemoteError {
    fn from(error: VaultError) -> Self {
        let current = match &error {
            VaultError::Conflict { current, .. } | VaultError::StaleRev { current, .. } => {
                Some(current.clone())
            }
            _ => None,
        };
        Self::Refused {
            code: error.code(),
            message: error.to_string(),
            current,
        }
    }
}

#[derive(Debug, Error)]
pub enum SyncError {
    // This device's vault failed.
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Remote(#[from] RemoteError),
    // The server needs a newer client; local editing goes on (docs/02 §1).
    #[error("Update CortexMD to keep syncing")]
    UpdateRequired { min_client_version: String },
}

// Who syncs: the device's id names its conflict copies, and its user its history rows.
#[derive(Clone, Copy, Debug)]
pub struct SyncDevice<'a> {
    pub device_id: &'a str,
    pub user: &'a str,
}

// What one round did, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    // Server versions written here, and local deletes undone by a remote edit.
    pub pulled: Vec<String>,
    // Local versions the server stored as sent.
    pub pushed: Vec<String>,
    // Local versions the server merged; the merge was written here.
    pub merged: Vec<String>,
    // Deleted here, as the server had deleted them.
    pub removed: Vec<String>,
    // Local deletes the server took.
    pub deleted: Vec<String>,
    // Server moves made here, and local moves the server took, `(from, to)`.
    pub moved_here: Vec<(String, String)>,
    pub moves_sent: Vec<(String, String)>,
    // Conflict copies written here, each beside the note it was kept from.
    pub conflict_copies: Vec<String>,
    // Changed here while syncing (the user kept typing): left for the next round.
    pub skipped: Vec<String>,
    // Refused by the server, with its code; tried again next round.
    pub failed: Vec<(String, ErrorCode)>,
    // The whole vault was compared, after RESYNC_REQUIRED or on a first sync.
    pub full: bool,
}

impl SyncReport {
    // Whether the round changed nothing on either side.
    pub fn is_quiet(&self) -> bool {
        self.pulled.is_empty()
            && self.pushed.is_empty()
            && self.merged.is_empty()
            && self.removed.is_empty()
            && self.deleted.is_empty()
            && self.moved_here.is_empty()
            && self.moves_sent.is_empty()
            && self.conflict_copies.is_empty()
            && self.skipped.is_empty()
            && self.failed.is_empty()
    }
}

// One sync round (docs/02 §4): queued moves first, then the manifest, the server's moves,
// and every path by the reconciliation table. Writes here go through the `VaultWriter`
// with compare-and-swap against the version compared, each with its new base in the same
// commit, so a file changed meanwhile is left for the next round.
pub fn sync_once(
    vault: &mut Vault,
    transport: &dyn SyncTransport,
    device: SyncDevice,
) -> Result<SyncReport, SyncError> {
    let mut round = Round {
        vault,
        transport,
        device,
        actor: Actor::new(device.user, ActorKind::Sync),
        report: SyncReport::default(),
        recheck: BTreeSet::new(),
    };
    round.send_moves()?;
    let cursor = client_state::cursor(round.vault.writer()?.state().conn())?;
    let manifest = round.manifest(&cursor)?;
    round.report.full = manifest.full;
    if !version_at_least(SYNC_VERSION, &manifest.min_client_version) {
        return Err(SyncError::UpdateRequired {
            min_client_version: manifest.min_client_version,
        });
    }
    for moved in &manifest.moves {
        round.apply_move(moved)?;
    }
    round.reconcile_all(&manifest)?;
    let clean = round.report.skipped.is_empty() && round.report.failed.is_empty();
    let since = match (clean, manifest.full) {
        (true, _) => manifest.seq,
        (false, true) => 0,
        (false, false) => cursor.since,
    };
    let next = Cursor {
        since,
        epoch: Some(manifest.epoch),
    };
    client_state::set_cursor(round.vault.writer_mut()?.state_mut().conn_mut(), &next)?;
    Ok(round.report)
}

// The server's side of one path for reconciliation.
enum Remote {
    // Not in an incremental manifest: as at the base.
    Unchanged,
    Live { hash: RevHash, seq: i64 },
    // Deleted, or absent from a full manifest.
    Gone { seq: i64 },
}

struct Round<'a> {
    vault: &'a mut Vault,
    transport: &'a dyn SyncTransport,
    device: SyncDevice<'a>,
    actor: Actor,
    report: SyncReport,
    // Both ends of moves the server refused: compared with the server directly this round.
    recheck: BTreeSet<String>,
}

impl Round<'_> {
    // Moves made here, oldest first, before any file is pushed. A refused move is dropped:
    // its note then syncs at its new path as a create or edit (docs/02 §4, Renames).
    fn send_moves(&mut self) -> Result<(), SyncError> {
        let pending = client_state::pending_moves(self.vault.writer()?.state().conn())?;
        for moved in pending {
            let paths = (VaultPath::parse(&moved.from), VaultPath::parse(&moved.to));
            if let (Ok(from), Ok(to)) = paths {
                match self.transport.move_file(&from, &to) {
                    Ok(_) => self
                        .report
                        .moves_sent
                        .push((moved.from.clone(), moved.to.clone())),
                    // Another note holds `to` there: the base goes back to `from`, so the
                    // server's `from` is deleted there, and this note sent as a create.
                    Err(RemoteError::Refused {
                        code: ErrorCode::AlreadyExists,
                        ..
                    }) => {
                        let conn = self.vault.writer_mut()?.state_mut().conn_mut();
                        client_state::move_base(conn, to.as_str(), from.as_str())?;
                        self.recheck.insert(moved.from.clone());
                        // The base `to` had before the move is gone, so ask what is there.
                        self.recheck.insert(moved.to.clone());
                    }
                    // `from` is gone there: this note is sent as a create.
                    Err(RemoteError::Refused {
                        code: ErrorCode::NotFound | ErrorCode::PathInvalid,
                        ..
                    }) => {
                        self.set_base(&to, None)?;
                        self.recheck.insert(moved.from.clone());
                        self.recheck.insert(moved.to.clone());
                    }
                    Err(RemoteError::Refused { code, .. }) => {
                        self.report.failed.push((moved.to.clone(), code));
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            client_state::drop_move(self.vault.writer()?.state().conn(), moved.id)?;
        }
        Ok(())
    }

    // The manifest after the cursor, or the whole vault's after RESYNC_REQUIRED.
    fn manifest(&mut self, cursor: &Cursor) -> Result<Manifest, SyncError> {
        let since = if cursor.epoch.is_some() {
            cursor.since
        } else {
            0
        };
        match self.transport.manifest(since, cursor.epoch.as_deref()) {
            Err(RemoteError::Refused {
                code: ErrorCode::ResyncRequired,
                ..
            }) => Ok(self.transport.manifest(0, None)?),
            result => Ok(result?),
        }
    }

    // A server move made here, keeping the base, so an edit here merges at the new path
    // (docs/02 §4, Applying a Remote Move). Only for a note whose base predates the move,
    // with nothing at the new path here.
    fn apply_move(&mut self, moved: &ManifestMove) -> Result<(), SyncError> {
        let (Ok(from), Ok(to)) = (VaultPath::parse(&moved.from), VaultPath::parse(&moved.to))
        else {
            return Ok(());
        };
        let bases = client_state::bases(self.vault.writer()?.state().conn())?;
        let Some(base) = bases.get(from.as_str()).filter(|base| base.seq < moved.seq) else {
            return Ok(());
        };
        if bases.contains_key(to.as_str()) || self.local(&to)?.is_some() {
            return Ok(());
        }
        let Some((bytes, hash)) = self.local(&from)? else {
            let conn = self.vault.writer_mut()?.state_mut().conn_mut();
            client_state::move_base(conn, from.as_str(), to.as_str())?;
            return Ok(());
        };
        let changes = vec![
            Change::Write {
                path: to.clone(),
                bytes,
                expected: None,
                op: None,
            },
            Change::Delete {
                path: from.clone(),
                expected: hash,
                op: None,
            },
        ];
        let bases = vec![(from.clone(), None), (to.clone(), Some(base.clone()))];
        if self.apply(changes, bases, &to)? {
            self.report
                .moved_here
                .push((moved.from.clone(), moved.to.clone()));
        }
        Ok(())
    }

    // Every path the manifest, the disk or a base names, by the reconciliation table.
    fn reconcile_all(&mut self, manifest: &Manifest) -> Result<(), SyncError> {
        let mut remote: HashMap<String, Remote> = HashMap::new();
        for entry in &manifest.entries {
            let side = match entry.hash.as_deref().and_then(RevHash::parse) {
                Some(hash) => Remote::Live {
                    hash,
                    seq: entry.seq,
                },
                None => Remote::Gone { seq: entry.seq },
            };
            remote.insert(entry.path.clone(), side);
        }
        let files = vault_files(self.vault.root())?;
        let bases = client_state::bases(self.vault.writer()?.state().conn())?;
        let mut paths: BTreeSet<String> = remote.keys().cloned().collect();
        paths.extend(files.iter().map(|path| path.as_str().to_owned()));
        paths.extend(bases.keys().cloned());
        paths.extend(self.recheck.iter().cloned());
        for path in paths {
            let Ok(parsed) = VaultPath::parse(&path) else {
                continue;
            };
            let side = match remote.remove(&path) {
                Some(side) => side,
                None if manifest.full => Remote::Gone { seq: 0 },
                None if self.recheck.contains(&path) => self.remote_now(&parsed)?,
                None => Remote::Unchanged,
            };
            self.reconcile(&parsed, bases.get(&path), side)?;
        }
        Ok(())
    }

    // The server's side of a path asked for directly, when the cursor can't be trusted for it.
    fn remote_now(&self, path: &VaultPath) -> Result<Remote, SyncError> {
        match self.transport.get_file(path) {
            Ok(file) => Ok(Remote::Live {
                hash: file.hash,
                seq: file.seq,
            }),
            Err(RemoteError::Refused {
                code: ErrorCode::NotFound,
                ..
            }) => Ok(Remote::Gone { seq: 0 }),
            Err(error) => Err(error.into()),
        }
    }

    // One row of docs/02 §4's reconciliation table, with deletes where edit wins.
    fn reconcile(
        &mut self,
        path: &VaultPath,
        base: Option<&Base>,
        remote: Remote,
    ) -> Result<(), SyncError> {
        let local = self.local(path)?.map(|(_, hash)| hash);
        let base_hash = base.map(|base| &base.hash);
        let (remote, seq) = match remote {
            Remote::Unchanged => (base_hash.cloned(), base.map_or(0, |base| base.seq)),
            Remote::Live { hash, seq } => (Some(hash), seq),
            Remote::Gone { seq } => (None, seq),
        };
        if local == remote {
            let agreed = local.map(|hash| Base { hash, seq });
            if agreed.as_ref() != base {
                self.set_base(path, agreed.as_ref())?;
            }
            return Ok(());
        }
        if remote.as_ref() == base_hash {
            return match (local, base) {
                (Some(_), _) => self.push(path, base),
                (None, Some(base)) => self.push_delete(path, base),
                (None, None) => Ok(()),
            };
        }
        if local.as_ref() == base_hash {
            return match (remote, local) {
                (Some(_), local) => self.pull(path, local.as_ref()),
                (None, Some(local)) => self.remove(path, local),
                (None, None) => Ok(()),
            };
        }
        match (local, remote) {
            (Some(_), Some(_)) => self.push(path, base),
            // Edit wins: the note comes back on the server, or here.
            (Some(_), None) => self.push(path, None),
            (None, Some(_)) => self.pull(path, None),
            (None, None) => Ok(()),
        }
    }

    // Sends the local version on `base`, then adopts what the server stored.
    fn push(&mut self, path: &VaultPath, base: Option<&Base>) -> Result<(), SyncError> {
        let Some((bytes, hash)) = self.local(path)? else {
            self.report.skipped.push(path.as_str().to_owned());
            return Ok(());
        };
        let pushed = self
            .transport
            .put_file(path, &bytes, base.map(|base| &base.hash));
        match pushed {
            Ok(Pushed::Accepted {
                hash: Some(stored),
                seq,
            }) => {
                self.set_base(path, Some(&Base { hash: stored, seq }))?;
                self.report.pushed.push(path.as_str().to_owned());
            }
            Ok(Pushed::Merged {
                bytes,
                hash: stored,
                seq,
            }) => {
                let write = vec![write(path, bytes, Some(hash))];
                let base = Base { hash: stored, seq };
                if self.apply(write, vec![(path.clone(), Some(base))], path)? {
                    self.report.merged.push(path.as_str().to_owned());
                }
            }
            Ok(Pushed::Accepted { hash: None, .. }) => {
                self.report
                    .failed
                    .push((path.as_str().to_owned(), ErrorCode::Internal));
            }
            Err(RemoteError::Refused {
                code: ErrorCode::Conflict,
                ..
            }) => self.keep_both(path, bytes, hash)?,
            Err(error) => self.refused(path, error)?,
        }
        Ok(())
    }

    // Sends a local delete; a server edit since `base` wins and comes back here.
    fn push_delete(&mut self, path: &VaultPath, base: &Base) -> Result<(), SyncError> {
        match self.transport.delete_file(path, &base.hash) {
            Ok(_) => {
                self.set_base(path, None)?;
                self.report.deleted.push(path.as_str().to_owned());
            }
            Err(RemoteError::Refused {
                code: ErrorCode::Conflict,
                ..
            }) => self.pull(path, None)?,
            Err(error) => self.refused(path, error)?,
        }
        Ok(())
    }

    // Writes the server's version over `local` (`None`: nothing here).
    fn pull(&mut self, path: &VaultPath, local: Option<&RevHash>) -> Result<(), SyncError> {
        let Some(file) = self.fetch(path)? else {
            return Ok(());
        };
        let base = Base {
            hash: file.hash,
            seq: file.seq,
        };
        let changes = vec![write(path, file.bytes, local.cloned())];
        if self.apply(changes, vec![(path.clone(), Some(base))], path)? {
            self.report.pulled.push(path.as_str().to_owned());
        }
        Ok(())
    }

    // Deletes the local file the server deleted, through history (docs/03 §2).
    fn remove(&mut self, path: &VaultPath, local: RevHash) -> Result<(), SyncError> {
        let delete = Change::Delete {
            path: path.clone(),
            expected: local,
            op: None,
        };
        if self.apply(vec![delete], vec![(path.clone(), None)], path)? {
            self.report.removed.push(path.as_str().to_owned());
        }
        Ok(())
    }

    // CONFLICT: the local version goes to a conflict copy and the server's takes its place,
    // in one commit (docs/02 §4, Server Push Handling).
    fn keep_both(
        &mut self,
        path: &VaultPath,
        mine: Vec<u8>,
        hash: RevHash,
    ) -> Result<(), SyncError> {
        let Some(file) = self.fetch(path)? else {
            return Ok(());
        };
        let copy = self.free_copy(path, &mine)?;
        let mut changes = vec![write(path, file.bytes, Some(hash))];
        if let Some(copy) = &copy {
            changes.push(write(copy, mine, None));
        }
        let base = Base {
            hash: file.hash,
            seq: file.seq,
        };
        if self.apply(changes, vec![(path.clone(), Some(base))], path)? {
            self.report
                .conflict_copies
                .extend(copy.map(|copy| copy.as_str().to_owned()));
        }
        Ok(())
    }

    // `<note>.conflict-<device_id>.md` (or the attachment's), numbered past copies holding
    // other text, so an earlier copy is never replaced; `None` when one already holds `mine`.
    fn free_copy(&self, path: &VaultPath, mine: &[u8]) -> Result<Option<VaultPath>, SyncError> {
        for n in 1..=MAX_CONFLICT_COPIES {
            let device = match n {
                1 => self.device.device_id.to_owned(),
                n => format!("{}-{n}", self.device.device_id),
            };
            let copy = conflict_copy_path(path, &device)?;
            match self.vault.read(&copy) {
                Ok((bytes, _)) if bytes == mine => return Ok(None),
                Ok(_) => continue,
                Err(VaultError::NotFound(_)) if self.vault.writer()?.is_free(&copy)? => {
                    return Ok(Some(copy));
                }
                Err(VaultError::NotFound(_)) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(VaultError::AlreadyExists(
            conflict_copy_path(path, self.device.device_id)?
                .as_str()
                .to_owned(),
        )
        .into())
    }

    // The server's file, checked against its hash; `None` (and skipped) if it went meanwhile.
    fn fetch(&mut self, path: &VaultPath) -> Result<Option<RemoteFile>, SyncError> {
        match self.transport.get_file(path) {
            Ok(file) if RevHash::of(&file.bytes) == file.hash => Ok(Some(file)),
            Ok(_) => {
                Err(RemoteError::Unreachable(format!("{} arrived damaged", path.as_str())).into())
            }
            Err(RemoteError::Refused {
                code: ErrorCode::NotFound,
                ..
            }) => {
                self.report.skipped.push(path.as_str().to_owned());
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    // Commits `changes` with `bases` as one transaction. A file changed since it was
    // compared fails the compare-and-swap and leaves everything for the next round.
    fn apply(
        &mut self,
        changes: Vec<Change<'static>>,
        bases: Vec<(VaultPath, Option<Base>)>,
        path: &VaultPath,
    ) -> Result<bool, SyncError> {
        let effects = SyncEffects {
            bases,
            ..SyncEffects::default()
        };
        match self.vault.commit_synced(changes, &effects, &self.actor) {
            Ok(_) => Ok(true),
            Err(
                VaultError::StaleRev { .. }
                | VaultError::AlreadyExists(_)
                | VaultError::NotFound(_),
            ) => {
                self.report.skipped.push(path.as_str().to_owned());
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }

    // A refusal fails this path for the round; no answer stops the round.
    fn refused(&mut self, path: &VaultPath, error: RemoteError) -> Result<(), SyncError> {
        match error {
            RemoteError::Refused { code, .. } => {
                self.report.failed.push((path.as_str().to_owned(), code));
                Ok(())
            }
            error => Err(error.into()),
        }
    }

    // The local file's bytes and hash, if there is one.
    fn local(&self, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>, SyncError> {
        match self.vault.read(path) {
            Ok(file) => Ok(Some(file)),
            Err(VaultError::NotFound(_)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn set_base(&mut self, path: &VaultPath, base: Option<&Base>) -> Result<(), SyncError> {
        let conn = self.vault.writer()?.state().conn();
        Ok(client_state::set_base(conn, path.as_str(), base)?)
    }
}

fn write(path: &VaultPath, bytes: Vec<u8>, expected: Option<RevHash>) -> Change<'static> {
    Change::Write {
        path: path.clone(),
        bytes,
        expected,
        op: None,
    }
}
