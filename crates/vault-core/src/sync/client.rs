// The client side of sync (docs/02 §4): one round of reconciliation between a device's
// Server-side copy and the server, over any `SyncTransport`.

mod removals;
mod spelling;

use std::collections::{BTreeSet, HashMap, HashSet};

use thiserror::Error;

use crate::error::{ErrorCode, VaultError};
use crate::index::indexer::vault_files;
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::path::{VaultPath, fold};
use crate::store::hash::RevHash;
use crate::store::writer::Change;
pub use crate::sync::client::removals::{Held, HeldAnswer, MANY_PAGES, server_went_back};
use crate::sync::client::removals::{Latest, latest, on_vault};
use crate::sync::client::spelling::take_spelling;
use crate::sync::client_state::{self, Cursor, CursorRow, PendingMove};
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::protocol::{Manifest, ManifestMove, Pushed, RemoteFile};
use crate::vault::{Vault, conflict_copy_bytes, conflict_copy_path};

// Numbered conflict copies tried before giving up on a free name.
const MAX_CONFLICT_COPIES: usize = 20;

// How a client reaches its server: HTTP in the apps, in process in tests.
pub trait SyncTransport {
    // Changes after `since` (all paths at 0), refused with RESYNC_REQUIRED when `epoch`
    // isn't the server's or `since` is past retention. `newest`: the newest versions synced
    // here, for `Manifest::base_lost`.
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError>;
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
    // Left as they are here until the user answers (`Vault::answer_held`), as removing them, or
    // going back to an older version, may lose pages. Every client must say so. The next rounds
    // find them again, and the rest syncs meanwhile.
    pub held: Vec<Held>,
    // Server moves made here, and local moves the server took, `(from, to)`.
    pub moved_here: Vec<(String, String)>,
    pub moves_sent: Vec<(String, String)>,
    // Conflict copies written here, each beside the note it was kept from.
    pub conflict_copies: Vec<String>,
    // Changed here while syncing (the user kept typing): left for the next round.
    pub skipped: Vec<String>,
    // Refused by the server, with its code; tried again next round.
    pub failed: Vec<(String, ErrorCode)>,
    // Of `failed`, notes that stay unsynced until the user acts, with why:
    // - The server refuses their text, in its words. One that changed there too is named by
    //   the conflict copy the text went to.
    // - They conflict, and no conflict copy can be named.
    pub unsaved: Vec<(String, String)>,
    // The whole vault was compared, after RESYNC_REQUIRED or on a first sync.
    pub full: bool,
    // The server was restored from a backup or set up again.
    pub went_back: bool,
}

impl SyncReport {
    // Whether the round changed nothing on either side; files may still be `held`.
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
        unsettled: false,
        last_move: 0,
    };
    round.send_moves()?;
    let Latest {
        manifest,
        cursor,
        went_back,
    } = latest(round.vault, transport)?;
    round.report.full = manifest.full;
    round.report.went_back = went_back;
    let sides = ServerSides::of(&manifest);
    for moved in &manifest.moves {
        round.apply_move(moved)?;
    }
    for moved in std::mem::take(&mut round.to_rebase) {
        round.settle_move(moved, MoveOutcome::FromGone)?;
    }
    round.reconcile_all(&sides)?;
    let report = &round.report;
    let held = report.held.clone();
    let clean = report.skipped.is_empty() && report.failed.is_empty() && held.is_empty();
    let (since, row) = match (clean, manifest.full) {
        (true, _) => (manifest.seq, CursorRow::newest(&manifest)),
        (false, true) => (0, None),
        (false, false) => (cursor.since, cursor.row),
    };
    let next = Cursor {
        since,
        epoch: Some(manifest.epoch),
        row,
    };
    let settled = went_back && held.is_empty() && !round.unsettled;
    round.on_vault(move |vault| {
        let conn = vault.writer_mut()?.state_mut().conn_mut();
        client_state::set_cursor(conn, &next)?;
        let paths: Vec<&str> = held.iter().map(|held| &*held.path).collect();
        client_state::set_held(conn, &paths)?;
        if settled {
            client_state::set_went_back(conn, false)?;
        }
        Ok(())
    })?;
    Ok(round.report)
}

// The server's side of one path for reconciliation.
#[derive(Clone)]
enum Remote {
    // Not in an incremental manifest: as at the base.
    Unchanged,
    Live { hash: RevHash, seq: i64 },
    // Deleted, or absent from a full manifest.
    Gone { seq: i64 },
}

// The server's side of every path its manifest names.
struct ServerSides<'a> {
    by_path: HashMap<&'a str, Remote>,
    // `fold` of each live path, and of each deleted one.
    live_folds: HashSet<String>,
    gone_folds: HashSet<String>,
    full: bool,
}

impl<'a> ServerSides<'a> {
    fn of(manifest: &'a Manifest) -> Self {
        let mut by_path = HashMap::new();
        for entry in &manifest.entries {
            let side = match entry.hash.as_deref().and_then(RevHash::parse) {
                Some(hash) => Remote::Live {
                    hash,
                    seq: entry.seq,
                },
                None => Remote::Gone { seq: entry.seq },
            };
            by_path.insert(entry.path.as_str(), side);
        }
        let mut sides = Self {
            by_path,
            live_folds: HashSet::new(),
            gone_folds: HashSet::new(),
            full: manifest.full,
        };
        sides.live_folds = sides.live().map(fold).collect();
        let gone = manifest.entries.iter().filter(|entry| entry.deleted);
        sides.gone_folds = gone.map(|entry| fold(&entry.path)).collect();
        sides
    }

    // The side of a path the manifest settles; `None` leaves it as at the base.
    fn get(&self, path: &str) -> Option<Remote> {
        let absent = self.full.then_some(Remote::Gone { seq: 0 });
        self.by_path.get(path).cloned().or(absent)
    }

    fn live(&self) -> impl Iterator<Item = &'a str> {
        self.by_path
            .iter()
            .filter(|(_, side)| matches!(side, Remote::Live { .. }))
            .map(|(path, _)| *path)
    }

    // Whether the manifest names `path` only in another case, as deleted: a sub-page deleted
    // there whose folder has been renamed here since.
    fn gone_as_spelled(&self, path: &str) -> bool {
        let key = fold(path);
        !self.by_path.contains_key(path)
            && self.gone_folds.contains(&key)
            && !self.live_folds.contains(&key)
    }

    // Whether the server has no file at `path`, as when it names it in another case; `based`:
    // whether it has a base here.
    fn lacks(&self, path: &str, based: bool) -> bool {
        match self.get(path) {
            Some(side) => matches!(side, Remote::Gone { .. }),
            None => !based || self.live_folds.contains(&fold(path)),
        }
    }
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
    // The server went back to `server`, a version replaced here by the one compared.
    GoBack { local: RevHash, server: Base },
    // The server went back and may never have had this base, which the file here still is.
    SendAgain(Base),
    Remove(RevHash),
    // Moved here since this round sent its moves: the next round sends the move first, or
    // the server would keep the page at both paths.
    Later,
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
    // A `SendAgain` that failed: the next round must still know that the server went back.
    unsettled: bool,
    // The newest move queued when this round sent its moves.
    last_move: i64,
}

impl Round<'_> {
    fn on_vault<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> Result<T, SyncError> + Send + 'static,
    ) -> Result<T, SyncError> {
        on_vault(self.vault, work)
    }

    // Moves made here, oldest first, before any file is pushed. A refused move is dropped:
    // its note then syncs at its new path as a create or edit (docs/02 §4, Renames).
    fn send_moves(&mut self) -> Result<(), SyncError> {
        let (mut pending, last_move) = self.on_vault(|vault| {
            let conn = vault.writer()?.state().conn();
            Ok((
                client_state::pending_moves(conn)?,
                client_state::last_move(conn)?,
            ))
        })?;
        self.last_move = last_move;
        while !pending.is_empty() {
            let mut moved = pending.remove(0);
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
            // An older server refuses every move only in case, though `from` is as it was.
            let refused_case = matches!(outcome, MoveOutcome::ToTaken) && is_only_case(&moved);
            if !matches!(outcome, MoveOutcome::Taken) && !refused_case {
                // The base `to` had before the move is gone, so ask what is there.
                self.recheck.insert(moved.from.clone());
                self.recheck.insert(moved.to.clone());
            }
            // Another device may have moved `from` first: settled once the manifest says.
            if matches!(outcome, MoveOutcome::FromGone) {
                self.to_rebase.push(moved);
                continue;
            }
            // The note's later moves start where the server never has it, so end here too.
            let later = match outcome {
                MoveOutcome::ToTaken => take_chain(&mut pending, &moved.to),
                _ => Vec::new(),
            };
            if let Some(last) = later.last() {
                moved.to.clone_from(&last.to);
            }
            self.settle_move(moved, outcome)?;
            self.settle_rebased(later)?;
        }
        Ok(())
    }

    // Drops a sent or refused move from the queue, moving its base as the refusal needs.
    fn settle_move(&mut self, moved: PendingMove, outcome: MoveOutcome) -> Result<(), SyncError> {
        self.on_vault(move |vault| {
            let to = match VaultPath::parse(&moved.to) {
                Ok(to) => vault.in_folders_here(&to)?.as_str().to_owned(),
                Err(_) => moved.to.clone(),
            };
            let conn = vault.writer_mut()?.state_mut().conn_mut();
            match outcome {
                // Moved back meanwhile, its base with it.
                MoveOutcome::ToTaken if to == moved.from => {}
                MoveOutcome::Taken if is_only_case(&moved) => {
                    client_state::respell_bases(conn, &moved.from, &moved.to)?;
                }
                MoveOutcome::Taken => {}
                MoveOutcome::ToTaken => {
                    client_state::move_base(conn, &to, &moved.from)?;
                    client_state::forget_seq(conn, &moved.from)?;
                }
                MoveOutcome::FromGone => client_state::set_base(conn, &to, None)?,
            }
            Ok(client_state::drop_move(conn, moved.id)?)
        })
    }

    // A server move made here, keeping the base, so an edit here merges at the new path
    // (docs/02 §4, Applying a Remote Move). Only for a note whose base predates the move,
    // with nothing at the new path here. A note this device moved from the same `from`
    // follows the server's move instead of its own.
    fn apply_move(&mut self, moved: &ManifestMove) -> Result<(), SyncError> {
        let chain = take_chain(&mut self.to_rebase, &moved.from);
        let here = chain.last().map_or(&moved.from, |mine| &mine.to).clone();
        if !chain.is_empty() && here == moved.to {
            // Both moved it to the same place: nothing to do but drop the queued moves.
            return self.settle_rebased(chain);
        }
        let (Ok(from), Ok(to)) = (VaultPath::parse(&here), VaultPath::parse(&moved.to)) else {
            self.to_rebase.extend(chain);
            return Ok(());
        };
        let (from, to) = self.on_vault(move |vault| {
            Ok((vault.in_folders_here(&from)?, vault.in_folders_here(&to)?))
        })?;
        if from == to {
            return self.settle_rebased(chain);
        }
        let only_case = from.fold_key() == to.fold_key();
        let (seq, actor) = (moved.seq, self.actor.clone());
        let to_report = to.clone();
        let applied = self.on_vault(move |vault| {
            let conn = vault.writer()?.state().conn();
            let Some(base) = client_state::base(conn, from.as_str())?.filter(|base| base.seq < seq)
            else {
                return Ok(Applied::NotHere);
            };
            if client_state::base(conn, to.as_str())?.is_some() {
                return Ok(Applied::NotHere);
            }
            if only_case {
                let applied = take_spelling(vault, &from, &to, true, &actor)?;
                if !matches!(applied, Applied::NotHere) {
                    return Ok(applied);
                }
            }
            if local(vault, &to)?.is_some() {
                return Ok(Applied::NotHere);
            }
            let Some((bytes, hash)) = local(vault, &from)? else {
                let conn = vault.writer_mut()?.state_mut().conn_mut();
                client_state::move_base(conn, from.as_str(), to.as_str())?;
                return Ok(Applied::NotHere);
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
            Ok(match commit(vault, changes, bases, &actor)? {
                true => Applied::Moved,
                false => Applied::Changed,
            })
        })?;
        match applied {
            Applied::Moved => {
                self.report.moved_here.push((here, moved.to.clone()));
                self.settle_rebased(chain)?;
            }
            Applied::NotHere => self.to_rebase.extend(chain),
            Applied::Changed => {
                self.report.skipped.push(to_report.as_str().to_owned());
                self.held.extend(chain.into_iter().map(|mine| mine.to));
            }
        }
        Ok(())
    }

    // Drops queued moves with nothing left to send; the base already went with the note.
    fn settle_rebased(&mut self, chain: Vec<PendingMove>) -> Result<(), SyncError> {
        for mine in chain {
            self.settle_move(mine, MoveOutcome::Taken)?;
        }
        Ok(())
    }

    // Every path the manifest, the disk or a base names, by the reconciliation table.
    fn reconcile_all(&mut self, sides: &ServerSides) -> Result<(), SyncError> {
        let (mut files, mut bases) = self.on_vault(list_vault)?;
        if self.follow_spellings(sides, &files, &bases)? {
            (files, bases) = self.on_vault(list_vault)?;
        }
        let ask = self.must_ask(sides, &files, &bases)?;
        let mut paths: BTreeSet<String> = sides
            .by_path
            .keys()
            .map(|path| (*path).to_owned())
            .collect();
        paths.extend(files.iter().cloned());
        paths.extend(bases.into_keys());
        paths.extend(self.recheck.iter().cloned());
        for path in paths {
            let Ok(parsed) = VaultPath::parse(&path) else {
                continue;
            };
            if self.held.contains(&path) {
                continue;
            }
            let side = match sides.get(&path) {
                Some(side) => side,
                None if self.recheck.contains(&path) || sides.gone_as_spelled(&path) => {
                    self.remote_now(&parsed)?
                }
                None => Remote::Unchanged,
            };
            self.reconcile(parsed, side, files.contains(&path), ask)?;
        }
        self.forget_freed_names();
        Ok(())
    }

    // A note refused for a name that a delete sent this round has freed is not unsaved: an
    // older server takes a rename only in case as that delete and a create, which goes next.
    fn forget_freed_names(&mut self) {
        let report = &mut self.report;
        let freed: HashSet<String> = report.deleted.iter().map(|path| fold(path)).collect();
        let taken = |path: &String| {
            let refusal = (path.clone(), ErrorCode::AlreadyExists);
            report.failed.contains(&refusal) && freed.contains(&fold(path))
        };
        report.unsaved.retain(|(path, _)| !taken(path));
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
    // `listed`: whether the vault's listing has the file by this exact name; `ask`: whether a
    // removal waits for the user.
    fn reconcile(
        &mut self,
        path: VaultPath,
        remote: Remote,
        listed: bool,
        ask: bool,
    ) -> Result<(), SyncError> {
        let (at, went_back, last_move) = (path.clone(), self.report.went_back, self.last_move);
        let action = self.on_vault(move |vault| {
            let conn = vault.writer()?.state().conn();
            match client_state::moved_after(conn, last_move, at.as_str())? {
                true => Ok(Action::Later),
                false => decide(vault, &at, remote, listed, went_back),
            }
        })?;
        match action {
            Action::Settled => Ok(()),
            Action::Later => {
                self.report.skipped.push(path.as_str().to_owned());
                Ok(())
            }
            Action::Push { base, behind } => self.push(&path, base.as_ref(), behind),
            Action::PushDelete(base) => self.push_delete(&path, &base),
            Action::Pull(local) => self.pull(&path, local),
            Action::GoBack { local, server } => {
                self.report.held.push(Held::new(&path, local, Some(server)));
                Ok(())
            }
            Action::SendAgain(base) => self.send_again(&path, base),
            Action::Remove(local) if ask => {
                self.report.held.push(Held::new(&path, local, None));
                Ok(())
            }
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
        let Some((bytes, hash)) = self.on_vault(move |vault| found(vault, &at))? else {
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
                if let ConflictCopy::NoName(why) = self.keep_both(path, bytes, hash)? {
                    self.unsaved(path, ErrorCode::Conflict, why);
                }
            }
            Err(RemoteError::Refused { code, message, .. })
                if path.is_note()
                    && matches!(code, ErrorCode::PathInvalid | ErrorCode::TooLarge) =>
            {
                // The server's edits arrive all the same.
                let copy = match behind {
                    true => self.keep_both(path, bytes, hash)?,
                    false => ConflictCopy::NotMade,
                };
                let at = match &copy {
                    ConflictCopy::At(copy) => copy,
                    ConflictCopy::NotMade | ConflictCopy::NoName(_) => path,
                };
                self.unsaved(at, code, message);
            }
            // The server has the name in another case, and this note couldn't take that one.
            Err(RemoteError::Refused {
                code: ErrorCode::AlreadyExists,
                message,
                ..
            }) if path.is_note() => self.unsaved(path, ErrorCode::AlreadyExists, message),
            Err(error) => self.refused(path, error)?,
        }
        Ok(())
    }

    // Sends the last synced version as an edit on itself:
    // - A server that had it answers with its own version, as a pull would bring.
    // - One that never did answers CONFLICT, so the text here goes to a conflict copy.
    // - One where this user can't write is pulled from.
    // - One that never takes this text has it go to a copy too, or the page would stay unsent
    //   and the server count as gone back for good.
    fn send_again(&mut self, path: &VaultPath, base: Base) -> Result<(), SyncError> {
        self.push(path, Some(&base), true)?;
        let at = path.as_str();
        let refusal = self.report.failed.last().filter(|(path, _)| path == at);
        match refusal.map(|(_, code)| *code) {
            Some(ErrorCode::PolicyDenied) => {
                self.report.failed.pop();
                // An edit made meanwhile isn't `base`, so stays.
                self.pull(path, Some(base.hash))?;
                self.unsettled |= self.was_skipped(path);
            }
            Some(ErrorCode::NotFound | ErrorCode::FrontmatterInvalid) => {
                self.unsettled |= !self.set_aside(path)?;
            }
            Some(_) => self.unsettled = true,
            None => self.unsettled |= self.was_skipped(path),
        }
        Ok(())
    }

    // Moves the text at `path` to a conflict copy and takes the server's; whether it did.
    fn set_aside(&mut self, path: &VaultPath) -> Result<bool, SyncError> {
        let at = path.clone();
        let Some((bytes, hash)) = self.on_vault(move |vault| found(vault, &at))? else {
            self.report.skipped.push(path.as_str().to_owned());
            return Ok(false);
        };
        Ok(match self.keep_both(path, bytes, hash)? {
            ConflictCopy::At(_) => true,
            ConflictCopy::NotMade => !self.was_skipped(path),
            ConflictCopy::NoName(why) => {
                self.unsaved(path, ErrorCode::Conflict, why);
                false
            }
        })
    }

    // Whether `path` was the last file left for the next round.
    fn was_skipped(&self, path: &VaultPath) -> bool {
        let last = self.report.skipped.last();
        last.is_some_and(|skipped| skipped == path.as_str())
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
        let (at, actor) = (path.clone(), self.actor.clone());
        let removed = self.on_vault(move |vault| remove_synced(vault, at, local, &actor))?;
        match removed {
            true => self.report.removed.push(path.as_str().to_owned()),
            false => self.report.skipped.push(path.as_str().to_owned()),
        }
        Ok(())
    }

    // CONFLICT: the local version goes to a conflict copy and the server's takes its place,
    // in one commit (docs/02 §4, Server Push Handling). With no name for the copy, nothing is
    // written.
    fn keep_both(
        &mut self,
        path: &VaultPath,
        mine: Vec<u8>,
        hash: RevHash,
    ) -> Result<ConflictCopy, SyncError> {
        let Some(file) = self.fetch(path)? else {
            return Ok(ConflictCopy::NotMade);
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
            match &copy {
                ConflictCopy::At(copy) => {
                    vault.flag_copy(&at, copy)?;
                    changes.push(write(copy, mine, None));
                }
                ConflictCopy::NotMade => {}
                ConflictCopy::NoName(_) => return Ok(Some(copy)),
            }
            let bases = vec![(at, Some(base))];
            Ok(commit(vault, changes, bases, &actor)?.then_some(copy))
        })?;
        let Some(copy) = kept else {
            self.report.skipped.push(path.as_str().to_owned());
            return Ok(ConflictCopy::NotMade);
        };
        if let ConflictCopy::At(copy) = &copy {
            self.report.conflict_copies.push(copy.as_str().to_owned());
        }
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

    // Fails `path` for the round; the user hears of a note, with `why`.
    fn unsaved(&mut self, path: &VaultPath, code: ErrorCode, why: String) {
        let at = path.as_str().to_owned();
        self.report.failed.push((at.clone(), code));
        if path.is_note() {
            self.report.unsaved.push((at, why));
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

// Takes the queued moves that carried the note at `from` on, in order: `from` → b → c.
fn take_chain(moves: &mut Vec<PendingMove>, from: &str) -> Vec<PendingMove> {
    let mut chain = Vec::new();
    let mut at = from.to_owned();
    while let Some(index) = moves.iter().position(|mine| mine.from == at) {
        let mine = moves.remove(index);
        at = mine.to.clone();
        chain.push(mine);
    }
    chain
}

fn is_only_case(moved: &PendingMove) -> bool {
    fold(&moved.from) == fold(&moved.to)
}

// Where a conflict keeps the local version.
enum ConflictCopy {
    At(VaultPath),
    // An earlier copy holds the same text, or the file changed meanwhile.
    NotMade,
    // No name is left for one, and why.
    NoName(String),
}

// What became of a server move here.
enum Applied {
    Moved,
    // Nothing to move: no such synced note here, or its new path is taken.
    NotHere,
    // The files changed meanwhile, or can't take the move: left for the next round.
    Changed,
}

// Every file on disk and every base, by path.
fn list_vault(vault: &mut Vault) -> Result<(HashSet<String>, HashMap<String, Base>), SyncError> {
    let files = vault_files(vault.root())?;
    let files = files.iter().map(|path| path.as_str().to_owned()).collect();
    let bases = client_state::bases(vault.writer()?.state().conn())?;
    Ok((files, bases))
}

// One row of docs/02 §4's reconciliation table, with deletes where edit wins. The file and
// base are read here, on the vault, so a write since the round began is compared as it is.
fn decide(
    vault: &mut Vault,
    path: &VaultPath,
    remote: Remote,
    listed: bool,
    went_back: bool,
) -> Result<Action, SyncError> {
    // A listed name needs no second look, which would list its whole folder for each file.
    let local = match listed {
        true => found(vault, path)?,
        false => local(vault, path)?,
    };
    let local = local.map(|(_, hash)| hash);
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
        // Neither matched with the server since it went back (`note_went_back`), nor an
        // attachment or views file, which never merge.
        let unmatched = base.filter(|base| went_back && base.seq == 0 && path.is_note());
        return Ok(match (remote, local) {
            (Some(hash), Some(local))
                if went_back && client_state::replaced_here(conn, path.as_str(), &hash)? =>
            {
                Action::GoBack {
                    local,
                    server: Base { hash, seq },
                }
            }
            (Some(_), local) => match unmatched {
                Some(base) => Action::SendAgain(base),
                None => Action::Pull(local),
            },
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
    landed(vault.commit_synced(changes, &effects, actor))
}

// Deletes the file at `path` with its base while it is still `expected`, through history.
fn remove_synced(
    vault: &mut Vault,
    path: VaultPath,
    expected: RevHash,
    actor: &Actor,
) -> Result<bool, SyncError> {
    // Renamed in case since it was compared, it isn't the file the server lacks.
    if vault.read_exact(&path)?.is_none() {
        return Ok(false);
    }
    let delete = Change::Delete {
        path: path.clone(),
        expected,
        op: None,
    };
    commit(vault, vec![delete], vec![(path, None)], actor)
}

// Whether a write landed; `false` when the files weren't as compared.
fn landed<T>(result: Result<T, VaultError>) -> Result<bool, SyncError> {
    match result {
        Ok(_) => Ok(true),
        Err(
            VaultError::StaleRev { .. } | VaultError::AlreadyExists(_) | VaultError::NotFound(_),
        ) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

// `<note>.conflict-<device_id>.md` (or the attachment's), numbered past copies holding
// other text, so an earlier copy is never replaced; `NotMade` when one already holds `mine`.
fn free_copy(
    vault: &Vault,
    path: &VaultPath,
    mine: &[u8],
    device_id: &str,
) -> Result<ConflictCopy, SyncError> {
    for n in 1..=MAX_CONFLICT_COPIES {
        let device = match n {
            1 => device_id.to_owned(),
            n => format!("{device_id}-{n}"),
        };
        let copy = match conflict_copy_path(path, &device) {
            Ok(copy) => copy,
            Err(error @ VaultError::PathInvalid { .. }) => {
                return Ok(ConflictCopy::NoName(error.to_string()));
            }
            Err(error) => return Err(error.into()),
        };
        match vault.read(&copy) {
            Ok((bytes, _)) if bytes == mine => return Ok(ConflictCopy::NotMade),
            Ok(_) => continue,
            Err(VaultError::NotFound(_)) if vault.writer()?.is_free(&copy)? => {
                return Ok(ConflictCopy::At(copy));
            }
            Err(VaultError::NotFound(_)) => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(ConflictCopy::NoName(format!(
        "{} already has {MAX_CONFLICT_COPIES} conflict copies",
        path.as_str(),
    )))
}

// The local file's bytes and hash, if there is one by exactly this name. Read first, as only
// a file that is found needs its folder listed.
fn local(vault: &Vault, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>, SyncError> {
    match found(vault, path)? {
        Some(_) => Ok(vault.read_exact(path)?),
        None => Ok(None),
    }
}

// As `local`, in any case where the filesystem ignores it.
fn found(vault: &Vault, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>, SyncError> {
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
