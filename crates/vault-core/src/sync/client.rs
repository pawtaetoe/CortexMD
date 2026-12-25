// The client side of sync (docs/02 §4): one round of reconciliation between a device's
// Server-side copy and the server, over any `SyncTransport`.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::sync::mpsc;

use thiserror::Error;

use crate::error::{ErrorCode, VaultError};
use crate::index::indexer::vault_files;
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;
use crate::store::writer::Change;
use crate::sync::client_state::{self, Cursor, PendingMove};
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::protocol::{
    Manifest, ManifestMove, Pushed, RemoteFile, SYNC_VERSION, version_at_least,
};
use crate::vault::{Vault, conflict_copy_bytes, conflict_copy_path};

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

// Work for the device's vault: one short step of a round, never waiting on the server.
pub type SyncStep = Box<dyn FnOnce(&mut Vault) + Send>;

// How a round reaches the device's vault. A round calls the server only between steps,
// so an app running each step on the vault's own thread keeps its writes waiting at most
// a step, never a transfer (docs/02 §4, Client Apply). A `Vault` runs them in place.
pub trait SyncVault {
    // Runs `step` to the end, or fails with `SyncError::VaultClosed` without running it.
    fn step(&mut self, step: SyncStep) -> Result<(), SyncError>;
}

impl SyncVault for Vault {
    fn step(&mut self, step: SyncStep) -> Result<(), SyncError> {
        step(self);
        Ok(())
    }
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
    // The server refused the device token: the device was revoked and must pair again.
    #[error("the server no longer accepts this device")]
    Revoked,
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
    // The server needs a newer client; local editing goes on (docs/02 §4).
    #[error("Update CortexMD to keep syncing")]
    UpdateRequired { min_client_version: String },
    // The device's vault closed or was swapped mid-round; the next round starts afresh.
    #[error("the vault closed while syncing")]
    VaultClosed,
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
    // Of `failed`, notes the server takes only once their text is changed, with its words. One
    // that changed there too is named by the conflict copy the text went to.
    pub unsaved: Vec<(String, String)>,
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
// commit, so a file changed meanwhile (between steps, too) is left for the next round.
pub fn sync_once(
    vault: &mut dyn SyncVault,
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
        to_rebase: Vec::new(),
        held: BTreeSet::new(),
    };
    round.send_moves()?;
    let cursor =
        round.on_vault(|vault| Ok(client_state::cursor(vault.writer()?.state().conn())?))?;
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
    for moved in std::mem::take(&mut round.to_rebase) {
        round.settle_move(moved, MoveOutcome::FromGone)?;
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
    round.on_vault(move |vault| {
        let conn = vault.writer_mut()?.state_mut().conn_mut();
        Ok(client_state::set_cursor(conn, &next)?)
    })?;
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

// What a path needs from the server, decided on the vault from its file and base there.
enum Action {
    // Both sides agree; the base was brought up to date in the same step.
    Settled,
    // `behind`: the server's version isn't the base.
    Push { base: Option<Base>, behind: bool },
    PushDelete(Base),
    // Pull over the local version compared (`None`: nothing here).
    Pull(Option<RevHash>),
    Remove(RevHash),
}

struct Round<'a> {
    vault: &'a mut dyn SyncVault,
    transport: &'a dyn SyncTransport,
    device: SyncDevice<'a>,
    actor: Actor,
    report: SyncReport,
    // Both ends of moves the server refused: compared with the server directly this round.
    recheck: BTreeSet<String>,
    // Queued moves refused as `from` gone, still queued: rebased onto a server move of
    // `from` in this manifest, else settled as creates (docs/02 §4, Rename vs. Rename).
    to_rebase: Vec<PendingMove>,
    // Paths whose rebase was skipped: left alone this round, their moves still queued.
    held: BTreeSet<String>,
}

impl Round<'_> {
    // Runs `work` as one step on the device's vault and hands back its result.
    fn on_vault<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> Result<T, SyncError> + Send + 'static,
    ) -> Result<T, SyncError> {
        let (send, result) = mpsc::sync_channel(1);
        self.vault.step(Box::new(move |vault| {
            let _ = send.send(work(vault));
        }))?;
        result.recv().map_err(|_| SyncError::VaultClosed)?
    }

    // Moves made here, oldest first, before any file is pushed. A refused move is dropped:
    // its note then syncs at its new path as a create or edit (docs/02 §4, Renames).
    fn send_moves(&mut self) -> Result<(), SyncError> {
        let pending = self
            .on_vault(|vault| Ok(client_state::pending_moves(vault.writer()?.state().conn())?))?;
        for moved in pending {
            let paths = (VaultPath::parse(&moved.from), VaultPath::parse(&moved.to));
            let (Ok(from), Ok(to)) = paths else {
                self.settle_move(moved, MoveOutcome::Taken)?;
                continue;
            };
            let outcome = match self.transport.move_file(&from, &to) {
                Ok(_) => {
                    self.report
                        .moves_sent
                        .push((moved.from.clone(), moved.to.clone()));
                    MoveOutcome::Taken
                }
                // Another note holds `to` there: the base goes back to `from`, so the
                // server's `from` is deleted there, and this note sent as a create.
                Err(RemoteError::Refused {
                    code: ErrorCode::AlreadyExists,
                    ..
                }) => MoveOutcome::ToTaken,
                // `from` is gone there: this note is sent as a create.
                Err(RemoteError::Refused {
                    code: ErrorCode::NotFound | ErrorCode::PathInvalid,
                    ..
                }) => MoveOutcome::FromGone,
                Err(RemoteError::Refused { code, .. }) => {
                    self.report.failed.push((moved.to.clone(), code));
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if !matches!(outcome, MoveOutcome::Taken) {
                // The base `to` had before the move is gone, so ask what is there.
                self.recheck.insert(moved.from.clone());
                self.recheck.insert(moved.to.clone());
            }
            // Another device may have moved `from` first: settled once the manifest says.
            if matches!(outcome, MoveOutcome::FromGone) {
                self.to_rebase.push(moved);
                continue;
            }
            self.settle_move(moved, outcome)?;
        }
        Ok(())
    }

    // Drops a sent or refused move from the queue, moving its base as the refusal needs.
    fn settle_move(&mut self, moved: PendingMove, outcome: MoveOutcome) -> Result<(), SyncError> {
        self.on_vault(move |vault| {
            let conn = vault.writer_mut()?.state_mut().conn_mut();
            match outcome {
                MoveOutcome::Taken => {}
                MoveOutcome::ToTaken => client_state::move_base(conn, &moved.to, &moved.from)?,
                MoveOutcome::FromGone => client_state::set_base(conn, &moved.to, None)?,
            }
            Ok(client_state::drop_move(conn, moved.id)?)
        })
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
    // with nothing at the new path here. A note this device moved from the same `from`
    // follows the server's move instead of its own.
    fn apply_move(&mut self, moved: &ManifestMove) -> Result<(), SyncError> {
        let chain = self.take_rebase_chain(&moved.from);
        let here = chain.last().map_or(&moved.from, |mine| &mine.to).clone();
        if !chain.is_empty() && here == moved.to {
            // Both moved it to the same place: nothing to do but drop the queued moves.
            return self.settle_rebased(chain);
        }
        let (Ok(from), Ok(to)) = (VaultPath::parse(&here), VaultPath::parse(&moved.to)) else {
            self.to_rebase.extend(chain);
            return Ok(());
        };
        let (seq, actor) = (moved.seq, self.actor.clone());
        let to_report = to.clone();
        let applied = self.on_vault(move |vault| {
            let conn = vault.writer()?.state().conn();
            let Some(base) = client_state::base(conn, from.as_str())?.filter(|base| base.seq < seq)
            else {
                return Ok(Some(false));
            };
            if client_state::base(conn, to.as_str())?.is_some() || local(vault, &to)?.is_some() {
                return Ok(Some(false));
            }
            let Some((bytes, hash)) = local(vault, &from)? else {
                let conn = vault.writer_mut()?.state_mut().conn_mut();
                client_state::move_base(conn, from.as_str(), to.as_str())?;
                return Ok(Some(false));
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
            let bases = vec![(from, None), (to, Some(base))];
            Ok(commit(vault, changes, bases, &actor)?.then_some(true))
        })?;
        match applied {
            Some(true) => {
                self.report.moved_here.push((here, moved.to.clone()));
                self.settle_rebased(chain)?;
            }
            Some(false) => self.to_rebase.extend(chain),
            None => {
                self.report.skipped.push(to_report.as_str().to_owned());
                self.held.extend(chain.into_iter().map(|mine| mine.to));
            }
        }
        Ok(())
    }

    // The queued moves refused as gone that carried `from` here, in order: `from` → b → c.
    fn take_rebase_chain(&mut self, from: &str) -> Vec<PendingMove> {
        let mut chain = Vec::new();
        let mut at = from.to_owned();
        while let Some(index) = self.to_rebase.iter().position(|mine| mine.from == at) {
            let mine = self.to_rebase.remove(index);
            at = mine.to.clone();
            chain.push(mine);
        }
        chain
    }

    // Drops queued moves now following the server's; the base already went with the note.
    fn settle_rebased(&mut self, chain: Vec<PendingMove>) -> Result<(), SyncError> {
        for mine in chain {
            self.settle_move(mine, MoveOutcome::Taken)?;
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
        let (files, based) = self.on_vault(|vault| {
            let files = vault_files(vault.root())?;
            let bases = client_state::bases(vault.writer()?.state().conn())?;
            Ok((files, bases.into_keys().collect::<Vec<_>>()))
        })?;
        let mut paths: BTreeSet<String> = remote.keys().cloned().collect();
        paths.extend(files.iter().map(|path| path.as_str().to_owned()));
        paths.extend(based);
        paths.extend(self.recheck.iter().cloned());
        for path in paths {
            let Ok(parsed) = VaultPath::parse(&path) else {
                continue;
            };
            if self.held.contains(&path) {
                continue;
            }
            let side = match remote.remove(&path) {
                Some(side) => side,
                None if manifest.full => Remote::Gone { seq: 0 },
                None if self.recheck.contains(&path) => self.remote_now(&parsed)?,
                None => Remote::Unchanged,
            };
            self.reconcile(parsed, side)?;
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

    // Decides on the vault, from the file and base there now, then does what that needs.
    fn reconcile(&mut self, path: VaultPath, remote: Remote) -> Result<(), SyncError> {
        let at = path.clone();
        let action = self.on_vault(move |vault| decide(vault, &at, remote))?;
        match action {
            Action::Settled => Ok(()),
            Action::Push { base, behind } => self.push(&path, base.as_ref(), behind),
            Action::PushDelete(base) => self.push_delete(&path, &base),
            Action::Pull(local) => self.pull(&path, local),
            Action::Remove(local) => self.remove(&path, local),
        }
    }

    // Sends the local version on `base`, then adopts what the server stored.
    fn push(
        &mut self,
        path: &VaultPath,
        base: Option<&Base>,
        behind: bool,
    ) -> Result<(), SyncError> {
        let at = path.clone();
        let Some((bytes, hash)) = self.on_vault(move |vault| local(vault, &at))? else {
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
                self.set_base(path, Some(Base { hash: stored, seq }))?;
                self.report.pushed.push(path.as_str().to_owned());
            }
            Ok(Pushed::Merged {
                bytes,
                hash: stored,
                seq,
            }) if RevHash::of(&bytes) == stored => {
                let write = vec![write(path, bytes, Some(hash))];
                let base = Base { hash: stored, seq };
                if self.apply(write, vec![(path.clone(), Some(base))], path)? {
                    self.report.merged.push(path.as_str().to_owned());
                }
            }
            // A damaged merge, or no stored hash: the local file and base stay for a retry.
            Ok(Pushed::Merged { .. } | Pushed::Accepted { hash: None, .. }) => {
                self.report
                    .failed
                    .push((path.as_str().to_owned(), ErrorCode::Internal));
            }
            Err(RemoteError::Refused {
                code: ErrorCode::Conflict,
                ..
            }) => {
                self.keep_both(path, bytes, hash)?;
            }
            Err(RemoteError::Refused { code, message, .. })
                if path.is_note()
                    && matches!(code, ErrorCode::PathInvalid | ErrorCode::TooLarge) =>
            {
                // The server's edits arrive all the same.
                let copy = match behind {
                    true => self.keep_both(path, bytes, hash)?,
                    false => None,
                };
                let at = copy.as_ref().unwrap_or(path).as_str().to_owned();
                self.report.failed.push((at.clone(), code));
                self.report.unsaved.push((at, message));
            }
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
    fn pull(&mut self, path: &VaultPath, local: Option<RevHash>) -> Result<(), SyncError> {
        let Some(file) = self.fetch(path)? else {
            return Ok(());
        };
        let base = Base {
            hash: file.hash,
            seq: file.seq,
        };
        let changes = vec![write(path, file.bytes, local)];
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
    // in one commit (docs/02 §4, Server Push Handling). Returns the copy, if one was made.
    fn keep_both(
        &mut self,
        path: &VaultPath,
        mine: Vec<u8>,
        hash: RevHash,
    ) -> Result<Option<VaultPath>, SyncError> {
        let Some(file) = self.fetch(path)? else {
            return Ok(None);
        };
        let base = Base {
            hash: file.hash,
            seq: file.seq,
        };
        let (at, device_id, actor) = (
            path.clone(),
            self.device.device_id.to_owned(),
            self.actor.clone(),
        );
        // Named and written in one step, so the free name is still free at the commit.
        let kept = self.on_vault(move |vault| {
            let mine = conflict_copy_bytes(&at, mine);
            let copy = free_copy(vault, &at, &mine, &device_id)?;
            let mut changes = vec![write(&at, file.bytes, Some(hash))];
            if let Some(copy) = &copy {
                vault.flag_copy(&at, copy)?;
                changes.push(write(copy, mine, None));
            }
            let bases = vec![(at, Some(base))];
            Ok(commit(vault, changes, bases, &actor)?.then_some(copy))
        })?;
        let Some(copy) = kept else {
            self.report.skipped.push(path.as_str().to_owned());
            return Ok(None);
        };
        self.report
            .conflict_copies
            .extend(copy.iter().map(|copy| copy.as_str().to_owned()));
        Ok(copy)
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

    // Commits `changes` with `bases` as one step; a file changed since it was compared is
    // left for the next round.
    fn apply(
        &mut self,
        changes: Vec<Change<'static>>,
        bases: Vec<(VaultPath, Option<Base>)>,
        path: &VaultPath,
    ) -> Result<bool, SyncError> {
        let actor = self.actor.clone();
        let applied = self.on_vault(move |vault| commit(vault, changes, bases, &actor))?;
        if !applied {
            self.report.skipped.push(path.as_str().to_owned());
        }
        Ok(applied)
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

    fn set_base(&mut self, path: &VaultPath, base: Option<Base>) -> Result<(), SyncError> {
        let at = path.clone();
        self.on_vault(move |vault| {
            let conn = vault.writer()?.state().conn();
            Ok(client_state::set_base(conn, at.as_str(), base.as_ref())?)
        })
    }
}

// What the server said to a queued move.
enum MoveOutcome {
    // Moved there too, or a move no path can name: nothing left to do.
    Taken,
    // ALREADY_EXISTS: another note holds `to` there.
    ToTaken,
    // NOT_FOUND: `from` is gone there.
    FromGone,
}

// One row of docs/02 §4's reconciliation table, with deletes where edit wins. The file and
// base are read here, on the vault, so a write since the round began is compared as it is.
fn decide(vault: &mut Vault, path: &VaultPath, remote: Remote) -> Result<Action, SyncError> {
    let local = local(vault, path)?.map(|(_, hash)| hash);
    let conn = vault.writer()?.state().conn();
    let base = client_state::base(conn, path.as_str())?;
    let base_hash = base.as_ref().map(|base| &base.hash);
    let (remote, seq) = match remote {
        Remote::Unchanged => (base_hash.cloned(), base.as_ref().map_or(0, |base| base.seq)),
        Remote::Live { hash, seq } => (Some(hash), seq),
        Remote::Gone { seq } => (None, seq),
    };
    if local == remote {
        let agreed = local.map(|hash| Base { hash, seq });
        if agreed != base {
            client_state::set_base(conn, path.as_str(), agreed.as_ref())?;
        }
        return Ok(Action::Settled);
    }
    if remote.as_ref() == base_hash {
        return Ok(match (local, base) {
            (Some(_), base) => Action::Push {
                base,
                behind: false,
            },
            (None, Some(base)) => Action::PushDelete(base),
            (None, None) => Action::Settled,
        });
    }
    if local.as_ref() == base_hash {
        return Ok(match (remote, local) {
            (Some(_), local) => Action::Pull(local),
            (None, Some(local)) => Action::Remove(local),
            (None, None) => Action::Settled,
        });
    }
    Ok(match (local, remote) {
        (Some(_), Some(_)) => Action::Push { base, behind: true },
        // Edit wins: the note comes back on the server, or here.
        (Some(_), None) => Action::Push {
            base: None,
            behind: false,
        },
        (None, Some(_)) => Action::Pull(None),
        (None, None) => Action::Settled,
    })
}

// Commits `changes` with `bases` as one transaction. A file changed since it was compared
// fails the compare-and-swap: `false`, and nothing is written.
fn commit(
    vault: &mut Vault,
    changes: Vec<Change<'static>>,
    bases: Vec<(VaultPath, Option<Base>)>,
    actor: &Actor,
) -> Result<bool, SyncError> {
    let effects = SyncEffects {
        bases,
        ..SyncEffects::default()
    };
    match vault.commit_synced(changes, &effects, actor) {
        Ok(_) => Ok(true),
        Err(
            VaultError::StaleRev { .. } | VaultError::AlreadyExists(_) | VaultError::NotFound(_),
        ) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

// `<note>.conflict-<device_id>.md` (or the attachment's), numbered past copies holding
// other text, so an earlier copy is never replaced; `None` when one already holds `mine`.
fn free_copy(
    vault: &Vault,
    path: &VaultPath,
    mine: &[u8],
    device_id: &str,
) -> Result<Option<VaultPath>, SyncError> {
    for n in 1..=MAX_CONFLICT_COPIES {
        let device = match n {
            1 => device_id.to_owned(),
            n => format!("{device_id}-{n}"),
        };
        let copy = conflict_copy_path(path, &device)?;
        match vault.read(&copy) {
            Ok((bytes, _)) if bytes == mine => return Ok(None),
            Ok(_) => continue,
            Err(VaultError::NotFound(_)) if vault.writer()?.is_free(&copy)? => {
                return Ok(Some(copy));
            }
            Err(VaultError::NotFound(_)) => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(VaultError::AlreadyExists(conflict_copy_path(path, device_id)?.as_str().to_owned()).into())
}

// The local file's bytes and hash, if there is one.
fn local(vault: &Vault, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>, SyncError> {
    match vault.read(path) {
        Ok(file) => Ok(Some(file)),
        Err(VaultError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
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
