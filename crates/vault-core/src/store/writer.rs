use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fd_lock::RwLock;
use unicode_normalization::UnicodeNormalization;

use crate::error::{Result, VaultError};
use crate::index::extract::NoteFacts;
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::envelope::Envelope;
use crate::notes::path::{VIEWS_SUFFIX, VaultPath, fold};
use crate::notes::policy::{AgentOp, authorize_change};
use crate::notes::portable::SlugRename;
use crate::notes::schema::check_frontmatter;
use crate::store::atomic_fs::{
    check_folder_writable, check_free, clear_dir, rename_new, stage, write_atomic,
};
use crate::store::hash::RevHash;
use crate::store::journal::{Move, Step, is_listed};
use crate::store::state_db::{
    Archived, Before, BinChange, BinEntry, Binned, Head, HistoryEntry, OpRecord, StateDb,
};
use crate::sync::effects::{Logged, SyncEffects};
use crate::sync::log;
use crate::sync::protocol::SYNC_RETENTION_SECS;

use crate::notes::folder::CORTEX_DIR;
use crate::notes::format::{is_newer, record_format};
const HISTORY_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
// A sync server's content-addressed copies of committed note versions (docs/02 §4).
const SYNC_BLOBS_DIR: &str = "blobs";
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
// Prefix of a rename's stop-over name when only Unicode normalization changes.
const STOPOVER_PREFIX: &str = "renaming-";

// One file mutation inside an all-or-nothing commit:
// - `expected: None` creates; `Some(rev)` replaces only if the file still hashes to `rev`.
// - `op` is what the change is to an agent, checked under the write lock against the policy
//   on disk then (docs/01 §2); `None` for changes outside the matrix.
#[derive(Clone, Debug)]
pub enum Change<'a> {
    Write {
        path: VaultPath,
        bytes: Vec<u8>,
        expected: Option<RevHash>,
        op: Option<AgentOp<'a>>,
    },
    Delete {
        path: VaultPath,
        expected: RevHash,
        op: Option<AgentOp<'a>>,
    },
}

impl<'a> Change<'a> {
    pub(crate) fn path(&self) -> &VaultPath {
        match self {
            Self::Write { path, .. } | Self::Delete { path, .. } => path,
        }
    }

    fn op(&self) -> Option<AgentOp<'a>> {
        match self {
            Self::Write { op, .. } | Self::Delete { op, .. } => *op,
        }
    }
}

// A commit that landed: the vault paths it touched (a renamed folder by its old and new
// path) and who made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    pub paths: Vec<String>,
    pub actor: Actor,
}

// Hears each commit after the write lock is released: the server's change events and Git
// worker (docs/02 §1, §5). It must return quickly, as the writer waits for it.
pub type CommitListener = Box<dyn Fn(&Committed) + Send>;

// The only code that mutates a vault root (docs/03 §2). `&mut self` serializes
// writes in-process; the advisory lock excludes other processes.
pub struct VaultWriter {
    lock: RwLock<File>,
    store: Store,
    listener: Option<CommitListener>,
    // Paths committed while `tracking` runs; None otherwise, so nothing builds up.
    tracked: Option<BTreeSet<String>>,
}

impl VaultWriter {
    // Refuses a vault in a newer format with ReadOnly: its files and state stay as they are.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        if is_newer(&root)? {
            return Err(VaultError::ReadOnly);
        }
        let cortex = root.join(CORTEX_DIR);
        let history_dir = cortex.join("history");
        fs::create_dir_all(&history_dir)?;
        let lock_file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(cortex.join("write.lock"))?;
        let state = StateDb::open(&cortex.join("state.db"))?;
        let serving = log::epoch(state.conn())?.is_some();
        let mut writer = Self {
            lock: RwLock::new(lock_file),
            store: Store {
                staging: cortex.join("staging"),
                blobs_dir: cortex.join(SYNC_BLOBS_DIR),
                state,
                root,
                history_dir,
                committed: Vec::new(),
                serving,
            },
            listener: None,
            tracked: None,
        };
        {
            let _guard = writer.lock.write()?;
            record_format(&writer.store.root)?;
            writer.store.recover()?;
            writer.store.prune_history(now())?;
            if serving {
                writer.store.prune_sync()?;
            }
        }
        Ok(writer)
    }

    // Whether this vault is a sync server, logging every commit in `changes`.
    pub(crate) fn serves_sync(&self) -> bool {
        self.store.serving
    }

    // Makes this vault a sync server from now on: an epoch, if it has none, and every
    // file on disk logged as it is.
    pub(crate) fn serve_sync(&mut self, epoch: &str, files: &[VaultPath]) -> Result<()> {
        self.locked(|locked| {
            let store = &mut *locked.0;
            if log::epoch(store.state.conn())?.is_none() {
                log::set_epoch(store.state.conn(), epoch)?;
            }
            fs::create_dir_all(&store.blobs_dir)?;
            store.serving = true;
            let mut paths = files.to_vec();
            paths.extend(
                log::live(store.state.conn())?
                    .into_keys()
                    .filter_map(|path| VaultPath::parse(&path).ok()),
            );
            store.log_disk(&paths)
        })
    }

    // Logs `paths` as they are on disk where that differs from their newest row: edits made
    // outside the writer (docs/02 §2, Out-of-Band Edits). Only a sync server logs.
    pub(crate) fn log_outside(&mut self, paths: &[VaultPath]) -> Result<()> {
        if !self.store.serving {
            return Ok(());
        }
        self.locked(|locked| locked.0.log_disk(paths))
    }

    pub(crate) fn state(&self) -> &StateDb {
        &self.store.state
    }

    pub(crate) fn state_mut(&mut self) -> &mut StateDb {
        &mut self.store.state
    }

    // A commit that also records sync effects at its commit point.
    pub(crate) fn commit_synced(
        &mut self,
        changes: Vec<Change>,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        self.locked(|locked| locked.commit_synced(changes, effects, actor))
    }

    pub fn read(&self, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
        read_file(&self.store.root, path)
    }

    pub fn is_free(&self, path: &VaultPath) -> Result<bool> {
        is_free(&self.store.root, path)
    }

    // A whole-note rewrite to an agent.
    pub fn write(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        expected: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<RevHash> {
        let change = Change::Write {
            path: path.clone(),
            bytes: bytes.to_vec(),
            expected: expected.cloned(),
            op: Some(AgentOp::PatchReplace),
        };
        self.commit(vec![change], actor)?
            .into_iter()
            .flatten()
            .next()
            .ok_or_else(|| not_found(path))
    }

    // Removing a note is moving it, to an agent.
    pub fn delete(&mut self, path: &VaultPath, expected: &RevHash, actor: &Actor) -> Result<()> {
        let change = Change::Delete {
            path: path.clone(),
            expected: expected.clone(),
            op: Some(AgentOp::MoveSubject),
        };
        self.commit(vec![change], actor).map(drop)
    }

    // Applies every change or none. Returns the new hash per change (`None` for deletes).
    pub fn commit(&mut self, changes: Vec<Change>, actor: &Actor) -> Result<Vec<Option<RevHash>>> {
        self.commit_with_bin(changes, &BinChange::None, actor)
    }

    // `commit`, also changing the Bin at its commit point.
    pub fn commit_with_bin(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        let effects = SyncEffects::default();
        self.locked(|locked| locked.0.commit(changes, bin, &effects, actor))
    }

    // Holds the write lock through `pass`, for work spanning several commits.
    pub(crate) fn locked<T>(&mut self, pass: impl FnOnce(&mut Locked) -> Result<T>) -> Result<T> {
        let result = {
            let _guard = self.lock.write()?;
            pass(&mut Locked(&mut self.store))
        };
        self.announce();
        result
    }

    // Runs `work` holding the write lock, so it sees no multi-file commit half applied
    // (the server's Git worker staging, docs/02 §5). `work` must not write to the vault.
    pub fn hold_lock<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        let _guard = self.lock.write()?;
        Ok(work())
    }

    // `listener` hears every later commit; see `CommitListener`.
    pub fn set_commit_listener(&mut self, listener: CommitListener) {
        self.listener = Some(listener);
    }

    // Starts collecting committed paths for `take_tracked`; see `Vault::tracking_commits`.
    pub(crate) fn track(&mut self) {
        self.tracked = Some(BTreeSet::new());
    }

    // The paths committed since `track`, sorted, and stops collecting.
    pub(crate) fn take_tracked(&mut self) -> Vec<String> {
        self.tracked
            .take()
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    // Tells the listener and any `tracking` run of the commits since the last call.
    fn announce(&mut self) {
        let committed = std::mem::take(&mut self.store.committed);
        if let Some(tracked) = &mut self.tracked {
            tracked.extend(
                committed
                    .iter()
                    .flat_map(|commit| commit.paths.iter().cloned()),
            );
        }
        if let Some(listener) = &self.listener {
            for commit in &committed {
                listener(commit);
            }
        }
    }

    // Records what other apps did to the notes at `paths` (docs/02 §2): an edit becomes a
    // version in history, a delete a version plus a Bin entry. Returns the paths that could
    // not be read; the rest are taken in.
    pub fn adopt_external(
        &mut self,
        paths: &[VaultPath],
        user: &str,
    ) -> Result<Vec<(VaultPath, VaultError)>> {
        let _guard = self.lock.write()?;
        self.store.adopt(paths, user)
    }

    // Every note's newest known version, by path.
    pub fn heads(&self) -> Result<HashMap<String, RevHash>> {
        self.store.state.heads()
    }

    pub fn bin(&self) -> Result<Vec<BinEntry>> {
        self.store.state.bin()
    }

    pub fn forget_binned(&mut self, batch: i64) -> Result<bool> {
        let _guard = self.lock.write()?;
        self.store.state.forget_binned(batch)
    }

    // The pruning `open` runs, again now, for a vault kept open for days.
    pub(crate) fn prune(&mut self) -> Result<()> {
        self.prune_at(now())
    }

    // As `prune`, at a chosen time, so tests need not wait 30 days.
    pub(crate) fn prune_at(&mut self, now: i64) -> Result<()> {
        let _guard = self.lock.write()?;
        self.store.prune_history(now)
    }

    pub fn mark_external(&mut self, page_id: &str) -> Result<()> {
        let _guard = self.lock.write()?;
        self.store.state.mark_external(page_id)
    }

    pub fn unmark_external(&mut self, page_id: &str) -> Result<()> {
        let _guard = self.lock.write()?;
        self.store.state.unmark_external(page_id)
    }

    pub fn is_external(&self, page_id: &str) -> Result<bool> {
        self.store.state.is_external(page_id)
    }

    // See `StateDb::was_external`.
    pub fn was_external(&self, path: &VaultPath, hash: &RevHash) -> Result<bool> {
        self.store.state.was_external(path, hash)
    }

    pub fn past_paths(&self) -> Result<Vec<String>> {
        self.store.state.past_paths()
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        self.store.state.history(path)
    }

    // A note version from the sync blob store, if kept.
    pub fn sync_blob(&self, hash: &RevHash) -> Result<Option<Vec<u8>>> {
        read_existing(&self.store.blobs_dir.join(hash.as_str()))
    }

    pub fn history_version(&self, hash: &RevHash) -> Result<Vec<u8>> {
        let blob = self.store.history_dir.join(hash.as_str());
        read_existing(&blob)?.ok_or_else(|| VaultError::NotFound(format!("history version {hash}")))
    }
}

// The writer while `VaultWriter::locked` holds its lock.
pub(crate) struct Locked<'a>(&'a mut Store);

impl Locked<'_> {
    pub(crate) fn commit(
        &mut self,
        changes: Vec<Change>,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        self.0
            .commit(changes, &BinChange::None, &SyncEffects::default(), actor)
    }

    pub(crate) fn commit_synced(
        &mut self,
        changes: Vec<Change>,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        self.0.commit(changes, &BinChange::None, effects, actor)
    }

    pub(crate) fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>> {
        read_existing(&resolve(&self.0.root, path)?)
    }

    // As `read`, but `None` unless the file has exactly this name. Read first, as only a file
    // that is found needs its folders listed.
    pub(crate) fn read_exact(&self, path: &VaultPath) -> Result<Option<Vec<u8>>> {
        if self.read(path)?.is_none() {
            return Ok(None);
        }
        let found = read_exact(&self.0.root, path, &mut Listings::default())?;
        Ok(found.map(|(bytes, _)| bytes))
    }

    pub(crate) fn is_free(&self, path: &VaultPath) -> Result<bool> {
        is_free(&self.0.root, path)
    }

    // A note version from the sync blob store, if kept.
    pub(crate) fn sync_blob(&self, hash: &RevHash) -> Result<Option<Vec<u8>>> {
        read_existing(&self.0.blobs_dir.join(hash.as_str()))
    }

    // Renames entries other apps named (docs/03 §2, Startup renames) as one journaled op,
    // never replacing. Every note they carry is recorded as moved by `actor`, as `move_note`
    // records it; `link`, the rename as slugs, is pending in state from its commit point.
    pub(crate) fn rename(
        &mut self,
        renames: &[Move],
        link: Option<&SlugRename>,
        actor: &Actor,
    ) -> Result<()> {
        self.0.rename(renames, link, actor)
    }

    pub(crate) fn state(&mut self) -> &mut StateDb {
        &mut self.0.state
    }
}

// Vault files and state; every method assumes the caller holds the write lock.
struct Store {
    root: PathBuf,
    staging: PathBuf,
    history_dir: PathBuf,
    blobs_dir: PathBuf,
    state: StateDb,
    // Commits made under the current lock, announced once it is released.
    committed: Vec<Committed>,
    // A sync server logs each commit in `changes` and keeps note versions in `blobs_dir`.
    serving: bool,
}

// A validated change; nothing has touched disk yet.
struct Planned {
    path: VaultPath,
    // `None` deletes.
    new_bytes: Option<Vec<u8>>,
    // The hash of `new_bytes`.
    new_rev: Option<RevHash>,
    replaced: Option<Vec<u8>>,
}

// A file a commit changes, by its versions before and after; `None` is no file.
struct Changed {
    path: VaultPath,
    old: Option<RevHash>,
    new: Option<RevHash>,
}

// Disk effects of an op before its commit point, undone if the op fails.
#[derive(Default)]
struct Staged {
    steps: Vec<Step>,
    changed: Vec<Changed>,
    archived: Vec<Archived>,
    heads: Vec<Head>,
    created_blobs: Vec<PathBuf>,
    // A startup rename whose links are pending once this op commits.
    link: Option<SlugRename>,
    // A sync server's `changes` rows.
    log: Vec<Logged>,
}

// A journaled op whose steps are not yet applied.
struct Prepared {
    op_id: i64,
    steps: Vec<Step>,
    // For `begin_undo`; empty for a rename or a replayed op.
    changed: Vec<Changed>,
    // For any undo; empty for a replayed op.
    before: Before,
}

impl Store {
    fn commit(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        debug_assert!(actor.kind != ActorKind::Outside);
        // What another app did to these notes first is history of its own, not the actor's.
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        self.adopt_first(&paths, actor)?;
        let (results, prepared) = self.prepare(changes, bin, effects, actor)?;
        if let Some(prepared) = prepared {
            self.apply_or_undo(&prepared, bin)?;
            self.committed.push(Committed {
                paths: paths.iter().map(|path| path.as_str().to_owned()).collect(),
                actor: actor.clone(),
            });
        }
        Ok(results)
    }

    // Validates everything, then stages and archives, then commits the journal.
    fn prepare(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<(Vec<Option<RevHash>>, Option<Prepared>)> {
        let (planned, results) = self.plan(changes, actor)?;
        let mut staged = Staged::default();
        let staging = self.stage(planned, effects, &mut staged);
        Ok((results, self.journal(staged, staging, bin, effects, actor)?))
    }

    // An op that fails here changed nothing, rather than wait for the next open to replay it.
    fn apply_or_undo(&mut self, prepared: &Prepared, bin: &BinChange) -> Result<()> {
        self.apply(prepared).or_else(|error| {
            self.begin_undo(prepared, bin)
                .and_then(|undo| self.finish_undo(prepared, &undo))?;
            Err(error)
        })
    }

    // Takes back a failed commit's records, and journals the steps putting its files back in
    // place of its own, so a crash from here on finishes the undo.
    fn begin_undo(&mut self, prepared: &Prepared, bin: &BinChange) -> Result<Vec<Step>> {
        let mut steps = Vec::new();
        for changed in prepared.changed.iter().rev() {
            match self.undo_step(changed) {
                Ok(step) => steps.extend(step),
                // Stop: a file the commit made may hold the only copy of this one's text.
                Err(_) => break,
            }
        }
        let heads: Vec<Head> = prepared
            .changed
            .iter()
            .filter(|changed| changed.path.is_note())
            .map(|changed| (changed.path.clone(), changed.old.clone()))
            .collect();
        let json = steps_json(&steps)?;
        self.state
            .begin_undo(prepared.op_id, &json, &heads, bin, &prepared.before)?;
        Ok(steps)
    }

    // A file that can't be put back ends the op too: its text counts as an outside edit.
    fn finish_undo(&mut self, prepared: &Prepared, undo: &[Step]) -> Result<()> {
        let _ = undo.iter().try_for_each(|step| step.apply(&self.root));
        self.drop_temps(&prepared.steps);
        self.drop_temps(undo);
        self.state.finish_op(prepared.op_id)
    }

    // The step putting a file back; `None` if the commit never got to it, or it has changed
    // or can't be read since.
    fn undo_step(&self, changed: &Changed) -> Result<Option<Step>> {
        let now = resolve(&self.root, &changed.path).and_then(|file| read_existing(&file));
        if !now.is_ok_and(|bytes| bytes.as_deref().map(RevHash::of) == changed.new) {
            return Ok(None);
        }
        let target = changed.path.as_str().to_owned();
        Ok(Some(match &changed.old {
            Some(old) => {
                let bytes = fs::read(self.history_dir.join(old.as_str()))?;
                Step::Publish {
                    temp: self.relative(&stage(&self.staging, &bytes)?)?,
                    target,
                }
            }
            None => Step::Remove { target },
        }))
    }

    // See `Locked::rename`.
    fn rename(&mut self, renames: &[Move], link: Option<&SlugRename>, actor: &Actor) -> Result<()> {
        let Some(prepared) = self.prepare_rename(renames, link, actor)? else {
            return Ok(());
        };
        self.apply(&prepared).or_else(|error| {
            self.undo_renames(&prepared)?;
            Err(error)
        })?;
        self.committed.push(Committed {
            paths: renames
                .iter()
                .flat_map(|moved| [moved.from.clone(), moved.to.clone()])
                .collect(),
            actor: actor.clone(),
        });
        Ok(())
    }

    // Moves back what a refused rename op moved and puts back the heads, a client's bases and a
    // server's log, ending the op; its history rows stay, as a move and its undo.
    fn undo_renames(&mut self, prepared: &Prepared) -> Result<()> {
        for step in prepared.steps.iter().rev() {
            let Step::Rename(moved) = step else {
                continue;
            };
            let (from, to) = (moved.source(&self.root), self.root.join(&moved.to));
            if is_listed(&to)? && !is_listed(&from)? {
                rename_new(&to, &from)?;
            }
        }
        let (mut heads, mut moves) = (Vec::new(), Vec::new());
        for moved in rename_pairs(&prepared.steps) {
            let source = moved.source(&self.root);
            if !is_listed(&source)? {
                continue;
            }
            for inner in notes_in(&source)? {
                let hash = RevHash::of(&fs::read(inside(&source, &inner))?);
                let (old, new) = (old_path(&moved, &inner), exact(&joined(&moved.to, &inner)));
                moves.extend(old.clone().zip(new.clone()));
                heads.extend(new.map(|path| (path, None)));
                heads.extend(old.map(|path| (path, Some(hash))));
            }
        }
        self.state
            .undo_op(prepared.op_id, &heads, &moves, &prepared.before)
    }

    // Checked before the commit point, as a journaled rename that fails would fail again at
    // every open; what slips past (a flag the mode bits don't show, a racing app) is undone.
    fn prepare_rename(
        &mut self,
        renames: &[Move],
        link: Option<&SlugRename>,
        actor: &Actor,
    ) -> Result<Option<Prepared>> {
        let mut moved = Vec::new();
        for rename in renames {
            let source = rename.source(&self.root);
            check_movable(&source)?;
            for target in rename_steps(rename).iter().map(Step::target) {
                if is_taken(&self.root.join(target), &source)? {
                    return Err(VaultError::AlreadyExists(target.to_owned()));
                }
            }
            for inner in notes_in(&source)? {
                let file = inside(&source, &inner);
                moved.push((file, old_path(rename, &inner), joined(&rename.to, &inner)));
            }
        }
        let olds: Vec<VaultPath> = moved.iter().filter_map(|(_, old, _)| old.clone()).collect();
        self.adopt_first(&olds, actor)?;
        let mut staged = Staged::default();
        let folder_case = renames
            .iter()
            .all(|rename| !rename.to.ends_with(".md") && fold(&rename.from) == fold(&rename.to));
        let staging = self
            .stage_moves(&moved, folder_case, &mut staged)
            .and_then(|()| self.log_moved_views(renames, &mut staged));
        staged.steps.extend(renames.iter().flat_map(rename_steps));
        staged.link = link.cloned();
        let effects = SyncEffects {
            moves: moved
                .into_iter()
                .filter_map(|(_, old, new)| Some((old?, exact(&new)?)))
                .collect(),
            // Sync's own renames follow the server, so aren't sent back.
            queue_moves: link.is_none() && actor.kind != ActorKind::Sync,
            ..SyncEffects::default()
        };
        self.journal(staged, staging, &BinChange::None, &effects, actor)
    }

    // History rows and heads of notes moving from one path to another, as a delete at the
    // old path and a create at the new; a path `VaultPath` rejects has neither. Each move is
    // the note's file, its old path and its new.
    // `folder_case`: only a folder's case changes, which clients aren't told as moves. Apps up
    // to 0.5.1 stop syncing at such a move, and newer ones follow the names of its files.
    fn stage_moves(
        &self,
        moved: &[(PathBuf, Option<VaultPath>, String)],
        folder_case: bool,
        staged: &mut Staged,
    ) -> Result<()> {
        for (file, old, new) in moved {
            let bytes = fs::read(file)?;
            let hash = self.keep_blob(&bytes, &mut staged.created_blobs)?;
            if self.serving
                && let (Some(old), Some(new)) = (old, exact(new))
            {
                self.keep_sync_blob(&bytes, &mut staged.created_blobs)?;
                staged.log.push(Logged {
                    path: new.as_str().to_owned(),
                    hash: Some(hash.clone()),
                    renamed_from: (!folder_case).then(|| old.as_str().to_owned()),
                });
                staged.log.push(tombstone(old));
            }
            if let Some(path) = old.clone() {
                staged.archived.push(Archived {
                    path: path.clone(),
                    hash: hash.clone(),
                    replaced_by: None,
                    outside: None,
                });
                staged.heads.push((path, None));
            }
            if let Some(path) = exact(new) {
                staged.heads.push((path, Some(hash)));
            }
        }
        Ok(())
    }

    // A sync server's log rows for views files moving along, each a create and a delete.
    fn log_moved_views(&self, renames: &[Move], staged: &mut Staged) -> Result<()> {
        if !self.serving {
            return Ok(());
        }
        for rename in renames {
            let source = rename.source(&self.root);
            for inner in views_in(&source)? {
                let new = exact(&joined(&rename.to, &inner));
                let (Some(old), Some(new)) = (old_path(rename, &inner), new) else {
                    continue;
                };
                staged.log.push(Logged {
                    path: new.as_str().to_owned(),
                    hash: Some(RevHash::of(&fs::read(inside(&source, &inner))?)),
                    renamed_from: None,
                });
                staged.log.push(tombstone(&old));
            }
        }
        Ok(())
    }

    fn adopt_first(&mut self, paths: &[VaultPath], actor: &Actor) -> Result<()> {
        match self.adopt(paths, &actor.user)?.into_iter().next() {
            Some((_, error)) => Err(error),
            None => Ok(()),
        }
    }

    // Commits `staged` to the journal, for `apply`; undone if `staging` or the commit fails.
    fn journal(
        &mut self,
        staged: Staged,
        staging: Result<()>,
        bin: &BinChange,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Option<Prepared>> {
        match staging.and_then(|()| self.begin(&staged, bin, effects, actor)) {
            Ok(begun) => Ok(begun.map(|(op_id, before)| Prepared {
                op_id,
                steps: staged.steps,
                changed: staged.changed,
                before,
            })),
            Err(error) => {
                self.discard(&staged);
                Err(error)
            }
        }
    }

    // Validation only: reads disk, never writes it. Policy and frontmatter are checked
    // against the files as they are now, under the lock (docs/01 §2).
    fn plan(
        &self,
        changes: Vec<Change>,
        actor: &Actor,
    ) -> Result<(Vec<Planned>, Vec<Option<RevHash>>)> {
        let mut currents = Vec::new();
        let mut seen = HashSet::new();
        for change in &changes {
            let path = change.path();
            if !seen.insert(path.fold_key()) {
                return Err(VaultError::PathInvalid {
                    path: path.as_str().to_owned(),
                    reason: "the same path appears twice in one change",
                });
            }
            let current = read_existing(&resolve(&self.root, path)?)?;
            // Every denial comes ahead of any STALE_REV, so the agent doesn't retry.
            authorize_change(actor, change.op(), path, current.as_deref())?;
            currents.push(current);
        }
        // Frontmatter a file this commit replaces or deletes already has is carried, as in a move.
        let carried: HashSet<String> = changes
            .iter()
            .zip(&currents)
            .filter(|(change, _)| actor.kind == ActorKind::Agent && change.path().is_note())
            .filter_map(|(_, current)| frontmatter_block(current.as_deref()?))
            .collect();
        let mut planned = Vec::new();
        let mut results = Vec::new();
        for (change, current) in changes.into_iter().zip(currents) {
            let path = change.path().clone();
            match change {
                Change::Write {
                    bytes, expected, ..
                } => {
                    let bytes = if path.is_note() {
                        normalize_text(&bytes)
                    } else {
                        bytes
                    };
                    match (&expected, &current) {
                        (None, Some(_)) => {
                            return Err(VaultError::AlreadyExists(path.as_str().to_owned()));
                        }
                        (None, None) => reject_case_conflict(&self.root, &path)?,
                        (Some(_), None) => return Err(not_found(&path)),
                        (Some(expected), Some(current)) => check_rev(&path, expected, current)?,
                    }
                    if actor.kind == ActorKind::Agent && path.is_note() {
                        // `bytes` is already normalized here.
                        let text = String::from_utf8_lossy(&bytes);
                        let block = Envelope::split(&text).frontmatter;
                        if block.is_none_or(|block| !carried.contains(block)) {
                            let replaced = current.as_deref().map(String::from_utf8_lossy);
                            check_frontmatter(&path, &text, replaced.as_deref())?;
                        }
                    }
                    let new_rev = Some(RevHash::of(&bytes));
                    results.push(new_rev.clone());
                    if current.as_deref() != Some(bytes.as_slice()) {
                        planned.push(Planned {
                            path,
                            new_bytes: Some(bytes),
                            new_rev,
                            replaced: current,
                        });
                    }
                }
                Change::Delete { expected, .. } => {
                    let current = current.ok_or_else(|| not_found(&path))?;
                    check_rev(&path, &expected, &current)?;
                    results.push(None);
                    planned.push(Planned {
                        path,
                        new_bytes: None,
                        new_rev: None,
                        replaced: Some(current),
                    });
                }
            }
        }
        Ok((planned, results))
    }

    // Writes staged files and history blobs, recording each in `staged` for undo.
    fn stage(
        &self,
        planned: Vec<Planned>,
        effects: &SyncEffects,
        staged: &mut Staged,
    ) -> Result<()> {
        for change in planned {
            if self.serving {
                if let Some(bytes) = change
                    .new_bytes
                    .as_deref()
                    .filter(|_| change.path.is_note())
                {
                    self.keep_sync_blob(bytes, &mut staged.created_blobs)?;
                }
                // Another app deleted the file and the log hasn't heard yet.
                if change.replaced.is_none()
                    && let Some((Some(_), _)) =
                        log::latest(self.state.conn(), change.path.as_str())?
                {
                    staged.log.push(tombstone(&change.path));
                }
                staged.log.push(Logged {
                    path: change.path.as_str().to_owned(),
                    hash: change.new_rev.clone(),
                    renamed_from: effects
                        .moved_from(&change.path)
                        .map(|from| from.as_str().to_owned()),
                });
            }
            let mut old = None;
            if let Some(replaced) = &change.replaced {
                // Past the commit point a held file would leave the op half-applied.
                check_free(&change.path.to_fs_path(&self.root))?;
                let replaced_by = change.new_rev.clone();
                let archived = self.archive(&change.path, replaced, replaced_by, staged)?;
                old = Some(archived.hash.clone());
                staged.archived.push(archived);
            }
            // A note's new version is kept too, so another app's edit to it can be undone.
            if change.path.is_note() {
                let head = match &change.new_bytes {
                    Some(bytes) => Some(self.keep_blob(bytes, &mut staged.created_blobs)?),
                    None => None,
                };
                staged.heads.push((change.path.clone(), head));
            }
            let target = change.path.as_str().to_owned();
            staged.steps.push(match change.new_bytes {
                Some(bytes) => Step::Publish {
                    temp: self.relative(&stage(&self.staging, &bytes)?)?,
                    target,
                },
                None => Step::Remove { target },
            });
            staged.changed.push(Changed {
                path: change.path,
                old,
                new: change.new_rev,
            });
        }
        Ok(())
    }

    // Nothing to do on disk is no op, so a Bin change needs file changes to ride on; a
    // client's bases are still recorded.
    fn begin(
        &mut self,
        staged: &Staged,
        bin: &BinChange,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Option<(i64, Before)>> {
        if staged.steps.is_empty() {
            self.state.record_sync(effects)?;
            return Ok(None);
        }
        let steps = steps_json(&staged.steps)?;
        let op = OpRecord {
            archived: &staged.archived,
            heads: &staged.heads,
            bin,
            link: staged.link.as_ref(),
            replaced_at: now(),
            log: &staged.log,
            sync: effects,
        };
        let before = self.state.before(&op)?;
        Ok(Some((self.state.begin_op(&steps, &op, actor)?, before)))
    }

    fn apply(&mut self, prepared: &Prepared) -> Result<()> {
        for step in &prepared.steps {
            step.apply(&self.root)?;
        }
        self.state.finish_op(prepared.op_id)
    }

    // Finishes ops interrupted by a crash, then drops temp files of uncommitted ones. A
    // rename op refused now goes back rather than keep the vault shut; the next startup pass
    // tries it again and logs it. Steps a later write took the place of are left out.
    fn recover(&mut self) -> Result<()> {
        for (op_id, steps) in self.state.pending_ops()? {
            let journaled: Vec<Step> = serde_json::from_str(&steps)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            let mut steps = Vec::new();
            for step in journaled {
                if !self.is_superseded(&step)? {
                    steps.push(step);
                }
            }
            let prepared = Prepared {
                op_id,
                steps,
                changed: Vec::new(),
                before: Before::default(),
            };
            match self.apply(&prepared) {
                Err(_) if prepared.steps.iter().all(Step::is_rename) => {
                    self.undo_renames(&prepared)?;
                }
                result => result?,
            }
        }
        clear_dir(&self.staging)?;
        Ok(())
    }

    // Whether a note's head is no longer what a journaled step leaves there, as the note was
    // written since. Other files have no head to tell by.
    fn is_superseded(&self, step: &Step) -> Result<bool> {
        let left = match step {
            Step::Publish { temp, .. } => match read_existing(&self.root.join(temp))? {
                Some(bytes) => Some(RevHash::of(&bytes)),
                None => return Ok(false),
            },
            Step::Remove { .. } => None,
            Step::Rename(_) => return Ok(false),
        };
        match exact(step.target()).filter(VaultPath::is_note) {
            Some(path) => Ok(self.state.head(&path)? != left),
            None => Ok(false),
        }
    }

    // Drops history and Bin batches past retention as of `now`, then their unused blobs.
    fn prune_history(&mut self, now: i64) -> Result<()> {
        for hash in self.state.prune_history(now - HISTORY_RETENTION_SECS)? {
            match fs::remove_file(self.history_dir.join(hash.as_str())) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }

    // Keeps the replaced bytes restorable for the retention window. `replaced_by` is the hash
    // of what replaces them, `None` for a delete.
    fn archive(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        replaced_by: Option<RevHash>,
        staged: &mut Staged,
    ) -> Result<Archived> {
        Ok(Archived {
            path: path.clone(),
            hash: self.keep_blob(bytes, &mut staged.created_blobs)?,
            replaced_by,
            outside: None,
        })
    }

    // Stores a note version in the sync blob store, where merges find their bases.
    fn keep_sync_blob(&self, bytes: &[u8], created: &mut Vec<PathBuf>) -> Result<()> {
        let blob = self.blobs_dir.join(RevHash::of(bytes).as_str());
        if !blob.exists() {
            write_atomic(&blob, bytes)?;
            created.push(blob);
        }
        Ok(())
    }

    // Drops `changes` rows and blobs past retention (docs/02 §4, Retention Window).
    fn prune_sync(&mut self) -> Result<()> {
        let unused = log::prune(self.state.conn_mut(), now() - SYNC_RETENTION_SECS)?;
        for hash in unused {
            match fs::remove_file(self.blobs_dir.join(hash.as_str())) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }

    // Logs each of `paths` whose file differs from its newest row: a new version (its blob
    // kept, for a note), or a tombstone once the file is gone.
    fn log_disk(&mut self, paths: &[VaultPath]) -> Result<()> {
        let mut rows = Vec::new();
        let mut created = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path.as_str()) {
                continue;
            }
            let bytes = read_existing(&resolve(&self.root, path)?)?;
            let hash = bytes.as_deref().map(RevHash::of);
            let logged = log::latest(self.state.conn(), path.as_str())?.and_then(|(hash, _)| hash);
            if hash == logged {
                continue;
            }
            if let Some(bytes) = bytes.as_deref().filter(|_| path.is_note()) {
                self.keep_sync_blob(bytes, &mut created)?;
            }
            rows.push(Logged {
                path: path.as_str().to_owned(),
                hash,
                renamed_from: None,
            });
        }
        if rows.is_empty() {
            return Ok(());
        }
        self.state.log(&rows, now()).inspect_err(|_| {
            for blob in &created {
                let _ = fs::remove_file(blob);
            }
        })
    }

    // Stores `bytes` in history unless an identical blob is there; returns their hash.
    fn keep_blob(&self, bytes: &[u8], created: &mut Vec<PathBuf>) -> Result<RevHash> {
        let hash = RevHash::of(bytes);
        let blob = self.history_dir.join(hash.as_str());
        if !blob.exists() {
            write_atomic(&blob, bytes)?;
            created.push(blob);
        }
        Ok(hash)
    }

    // Compares each note at `paths` with its head and records what changed since as
    // another app's doing; see `VaultWriter::adopt_external`.
    // - A note seen for the first time only gets a head; a lone Bin page with that text
    //   leaves the Bin, as it came back (`git checkout`) or arrived after a move.
    // - A change of line endings or BOM only moves the head.
    // - A delete goes to the Bin, unless another note has the same text (a move).
    fn adopt(&mut self, paths: &[VaultPath], user: &str) -> Result<Vec<(VaultPath, VaultError)>> {
        let now = now();
        let mut failed = Vec::new();
        let mut created = Vec::new();
        let (mut archived, mut heads, mut forget) = (Vec::new(), Vec::new(), Vec::new());
        let mut gone = Vec::new();
        let mut appeared = HashSet::new();
        // Old heads only a line-ending change replaced, whose blobs may now be unused.
        let mut dropped = Vec::new();
        let mut seen = HashSet::new();
        let mut listings = Listings::default();
        let mut note_change = |path: &VaultPath| -> Result<()> {
            let head = self.state.head(path)?;
            let Some((bytes, file)) = read_exact(&self.root, path, &mut listings)? else {
                if let Some(head) = head {
                    gone.push((path.clone(), head));
                }
                return Ok(());
            };
            let hash = RevHash::of(&bytes);
            if head.as_ref() == Some(&hash) {
                return Ok(());
            }
            self.keep_blob(&bytes, &mut created)?;
            appeared.insert(hash.clone());
            match head {
                None => forget.extend(self.state.lone_bin_batch_with(&hash)?),
                Some(head) if RevHash::of(&normalize_text(&bytes)) == head => dropped.push(head),
                Some(head) => {
                    let floor = self.state.last_replaced_at(path)?.unwrap_or(0);
                    let at = modified_secs(&file).unwrap_or(now);
                    archived.push(Archived {
                        path: path.clone(),
                        hash: head,
                        replaced_by: Some(hash.clone()),
                        outside: Some(at.clamp(floor.min(now), now)),
                    });
                }
            }
            heads.push((path.clone(), Some(hash)));
            Ok(())
        };
        for path in paths {
            if !path.is_note() || !seen.insert(path.as_str().to_owned()) {
                continue;
            }
            if let Err(error) = note_change(path) {
                failed.push((path.clone(), error));
            }
        }
        let mut binned = Vec::new();
        for (path, head) in gone {
            archived.push(Archived {
                path: path.clone(),
                hash: head.clone(),
                replaced_by: None,
                outside: Some(now),
            });
            heads.push((path.clone(), None));
            let moved = appeared.contains(&head) || self.state.has_head_elsewhere(&head, &path)?;
            if !moved {
                binned.push(Binned {
                    title: self.title_of(&path, &head),
                    path,
                    hash: head,
                    top: true,
                });
            }
        }
        let empty = archived.is_empty() && heads.is_empty() && forget.is_empty();
        if !empty
            && let Err(error) = self
                .state
                .adopt(&archived, &heads, &binned, &forget, now, user)
        {
            for blob in &created {
                let _ = fs::remove_file(blob);
            }
            return Err(error);
        }
        for hash in dropped {
            if !self.state.blob_referenced(&hash)? {
                let _ = fs::remove_file(self.history_dir.join(hash.as_str()));
            }
        }
        Ok(failed)
    }

    // A binned note's title as its text gives it, or its file name.
    fn title_of(&self, path: &VaultPath, hash: &RevHash) -> String {
        let blob = read_existing(&self.history_dir.join(hash.as_str()));
        match blob {
            Ok(Some(bytes)) => NoteFacts::extract(path, &String::from_utf8_lossy(&bytes)).title,
            _ => path.as_str().to_owned(),
        }
    }

    // Undoes a failed op's staged files and the history blobs it created.
    fn discard(&self, staged: &Staged) {
        self.drop_temps(&staged.steps);
        for blob in &staged.created_blobs {
            let _ = fs::remove_file(blob);
        }
    }

    // Removes the temp files `steps` never published.
    fn drop_temps(&self, steps: &[Step]) {
        for step in steps {
            if let Step::Publish { temp, .. } = step {
                let _ = fs::remove_file(self.root.join(temp));
            }
        }
    }

    fn relative(&self, path: &Path) -> Result<String> {
        let relative = path.strip_prefix(&self.root).map_err(io::Error::other)?;
        Ok(relative.to_string_lossy().into_owned())
    }
}

fn steps_json(steps: &[Step]) -> Result<String> {
    Ok(serde_json::to_string(steps).map_err(io::Error::other)?)
}

// A vault file and its hash. Lock-free: files are only ever replaced atomically.
pub(crate) fn read_file(root: &Path, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
    let target = resolve(root, path)?;
    let bytes = read_existing(&target)?.ok_or_else(|| not_found(path))?;
    let hash = RevHash::of(&bytes);
    Ok((bytes, hash))
}

// The bytes and file at `path`, if a file by exactly that name is there: on a
// case-insensitive filesystem a lookup of `Plan.md` would also find `plan.md`. Names
// compare in NFC, as macOS may keep them decomposed. `listings` keeps each folder's
// listing for later calls.
pub(crate) fn read_exact(
    root: &Path,
    path: &VaultPath,
    listings: &mut Listings,
) -> Result<Option<(Vec<u8>, PathBuf)>> {
    let mut dir = root.to_path_buf();
    for segment in path.segments() {
        if !listings.contains_key(&dir) {
            let listed = list_nfc(&dir)?;
            listings.insert(dir.clone(), listed);
        }
        let Some((name, is_link)) = listings[&dir].as_ref().and_then(|names| names.get(segment))
        else {
            return Ok(None);
        };
        if *is_link {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "path goes through a symlink",
            });
        }
        dir.push(name);
    }
    Ok(read_existing(&dir)?.map(|bytes| (bytes, dir)))
}

// Whether a create at `path` would pass: nothing there, nor a name differing only in case.
pub(crate) fn is_free(root: &Path, path: &VaultPath) -> Result<bool> {
    match reject_case_conflict(root, path) {
        Err(VaultError::AlreadyExists(_)) => Ok(false),
        Err(error) => Err(error),
        Ok(()) => Ok(read_existing(&resolve(root, path)?)?.is_none()),
    }
}

// Joins under the root, refusing any symlink on the way (docs/03 §2).
fn resolve(root: &Path, path: &VaultPath) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    for segment in path.segments() {
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(VaultError::PathInvalid {
                    path: path.as_str().to_owned(),
                    reason: "path goes through a symlink",
                });
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(path.to_fs_path(root))
}

// Folder listings by folder: each name in NFC to its name on disk and whether it is a
// symlink; `None` for a folder that is not there. Names that aren't UTF-8 are left out, so
// none stands in for a name with U+FFFD.
pub(crate) type Listings = HashMap<PathBuf, Option<HashMap<String, (std::ffi::OsString, bool)>>>;

fn list_nfc(dir: &Path) -> Result<Option<HashMap<String, (std::ffi::OsString, bool)>>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut names = HashMap::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            continue;
        };
        let is_link = entry.file_type()?.is_symlink();
        names.insert(text.nfc().collect(), (name, is_link));
    }
    Ok(Some(names))
}

// A create must not differ only in case from an existing entry on any segment.
// Listed names, not lookups: case-insensitive filesystems resolve `Projects` to `projects`.
fn reject_case_conflict(root: &Path, path: &VaultPath) -> Result<()> {
    let mut dir = root.to_path_buf();
    for segment in path.segments() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let wanted = fold(segment);
        let (mut exact, mut variant) = (false, false);
        for entry in entries {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            if name == segment {
                exact = true;
            } else if fold(&name) == wanted {
                variant = true;
            }
        }
        if exact {
            dir.push(segment);
        } else if variant {
            return Err(VaultError::AlreadyExists(path.as_str().to_owned()));
        } else {
            return Ok(());
        }
    }
    Ok(())
}

// Whether `entry` can move: its folder takes changes, and no other app holds a file in it.
fn check_movable(entry: &Path) -> Result<()> {
    check_folder_writable(entry.parent().unwrap_or(entry))?;
    for file in files_in(entry)? {
        check_free(&inside(entry, file))?;
    }
    Ok(())
}

// The steps moving `from` to `to`. A name differing only in normalization is the same name
// on APFS, so it moves by way of a visible stop-over name: a crash between leaves nothing
// hidden.
fn rename_steps(moved: &Move) -> Vec<Step> {
    let Move { from, to, .. } = moved;
    if fold(from) != fold(to) {
        return vec![Step::Rename(moved.clone())];
    }
    let stopover = match to.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/{STOPOVER_PREFIX}{name}"),
        None => format!("{STOPOVER_PREFIX}{to}"),
    };
    let first = Move {
        to: stopover.clone(),
        ..moved.clone()
    };
    vec![Step::Rename(first), Step::Rename(Move::new(&stopover, to))]
}

// The whole moves of a rename op's steps, stop-overs joined up.
fn rename_pairs(steps: &[Step]) -> Vec<Move> {
    let mut pairs: Vec<Move> = Vec::new();
    for step in steps {
        let Step::Rename(moved) = step else {
            continue;
        };
        match pairs.last_mut() {
            Some(last) if last.to == moved.from => last.to.clone_from(&moved.to),
            _ => pairs.push(moved.clone()),
        }
    }
    pairs
}

// A note's old path, `inner` from what `moved` moves, if `VaultPath` takes it as written; a
// name that isn't UTF-8 never had one.
fn old_path(moved: &Move, inner: &str) -> Option<VaultPath> {
    match moved.from_name {
        Some(_) => None,
        None => exact(&joined(&moved.from, inner)),
    }
}

// The file `inner` from `entry`, `entry` itself when `inner` is empty: joining "" adds a
// trailing separator, which Windows refuses for a file.
fn inside(entry: &Path, inner: impl AsRef<Path>) -> PathBuf {
    let inner = inner.as_ref();
    match inner.as_os_str().is_empty() {
        true => entry.to_path_buf(),
        false => entry.join(inner),
    }
}

// Whether an entry beside `target`, other than `source`, has its name in any case or
// normalization: the vault reads those as one name, as APFS does (NTFS only for case).
fn is_taken(target: &Path, source: &Path) -> io::Result<bool> {
    let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
        return Ok(false);
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let wanted = fold(&name.to_string_lossy());
    for entry in entries {
        let entry = entry?;
        if entry.path() != source && fold(&entry.file_name().to_string_lossy()) == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

// Notes at or under `entry`; see `named_in`.
fn notes_in(entry: &Path) -> Result<Vec<String>> {
    named_in(entry, |name| {
        Path::new(name).extension() == Some(OsStr::new("md"))
    })
}

// Pages' views files at or under `entry`; see `named_in`.
fn views_in(entry: &Path) -> Result<Vec<String>> {
    named_in(entry, |name| {
        name.to_str()
            .is_some_and(|name| name.ends_with(VIEWS_SUFFIX))
    })
}

// Files at or under `entry` whose name `keep` takes, as `/`-separated paths from it ("" for
// `entry` itself), outside hidden folders; names that aren't UTF-8 are left out.
fn named_in(entry: &Path, keep: impl Fn(&OsStr) -> bool) -> Result<Vec<String>> {
    let segments = |file: PathBuf| -> Option<Vec<String>> {
        file.iter()
            .map(|segment| segment.to_str().map(str::to_owned))
            .collect()
    };
    let named = files_in(entry)?
        .into_iter()
        .filter_map(segments)
        .filter(|segments| !segments.iter().any(|segment| segment.starts_with('.')))
        .map(|segments| segments.join("/"))
        .filter(|inner| match inner.is_empty() {
            true => keep(entry.as_os_str()),
            false => keep(inner.as_ref()),
        });
    Ok(named.collect())
}

// Files at or under `entry`, as paths from it ("" for `entry` itself), without following
// symlinks.
fn files_in(entry: &Path) -> Result<Vec<PathBuf>> {
    if !fs::symlink_metadata(entry)?.is_dir() {
        return Ok(vec![PathBuf::new()]);
    }
    let mut files = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(entry.join(&dir))? {
            let item = item?;
            let inner = dir.join(item.file_name());
            let kind = item.file_type()?;
            if kind.is_dir() {
                pending.push(inner);
            } else if kind.is_file() {
                files.push(inner);
            }
        }
    }
    Ok(files)
}

// `inner` under `base`, both `/`-separated; `base` itself when `inner` is empty.
fn joined(base: &str, inner: &str) -> String {
    match inner {
        "" => base.to_owned(),
        inner => format!("{base}/{inner}"),
    }
}

// The path when `VaultPath` takes it exactly as written.
fn exact(path: &str) -> Option<VaultPath> {
    VaultPath::parse(path)
        .ok()
        .filter(|parsed| parsed.as_str() == path)
}

fn tombstone(path: &VaultPath) -> Logged {
    Logged {
        path: path.as_str().to_owned(),
        hash: None,
        renamed_from: None,
    }
}

fn check_rev(path: &VaultPath, expected: &RevHash, current: &[u8]) -> Result<()> {
    let current = RevHash::of(current);
    if &current == expected {
        return Ok(());
    }
    Err(VaultError::StaleRev {
        path: path.as_str().to_owned(),
        current,
    })
}

// A note's frontmatter block as it is stored, fences included.
fn frontmatter_block(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(&normalize_text(bytes)).into_owned();
    Envelope::split(&text).frontmatter.map(str::to_owned)
}

fn read_existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

// Notes are stored as UTF-8 with LF line endings and no BOM.
pub(crate) fn normalize_text(bytes: &[u8]) -> Vec<u8> {
    let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let mut normalized = Vec::with_capacity(bytes.len());
    let mut iter = bytes.iter().peekable();
    while let Some(&byte) = iter.next() {
        if byte == b'\r' && iter.peek() == Some(&&b'\n') {
            continue;
        }
        normalized.push(byte);
    }
    normalized
}

fn not_found(path: &VaultPath) -> VaultError {
    VaultError::NotFound(path.as_str().to_owned())
}

// When the file at `path` last changed, in unix seconds.
fn modified_secs(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::ActorKind;

    fn setup() -> (tempfile::TempDir, VaultWriter) {
        let dir = tempfile::tempdir().unwrap();
        let writer = VaultWriter::open(dir.path()).unwrap();
        (dir, writer)
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn create(path: &str, bytes: &[u8]) -> Change<'static> {
        Change::Write {
            path: note(path),
            bytes: bytes.to_vec(),
            expected: None,
            op: None,
        }
    }

    fn listen(writer: &mut VaultWriter) -> std::sync::mpsc::Receiver<Committed> {
        let (heard, hear) = std::sync::mpsc::channel();
        writer.set_commit_listener(Box::new(move |commit| {
            heard.send(commit.clone()).unwrap();
        }));
        hear
    }

    #[test]
    fn the_listener_hears_each_commit_with_its_paths_and_actor() {
        let (_dir, mut writer) = setup();
        let hear = listen(&mut writer);
        let agent = Actor::new("me", ActorKind::Agent);
        writer
            .commit(vec![create("a.md", b"A\n"), create("b.md", b"B\n")], &agent)
            .unwrap();
        assert_eq!(
            hear.try_recv().unwrap(),
            Committed {
                paths: vec!["a.md".to_owned(), "b.md".to_owned()],
                actor: agent,
            },
        );
        assert!(hear.try_recv().is_err());
    }

    #[test]
    fn a_refused_or_empty_commit_is_not_heard() {
        let (_dir, mut writer) = setup();
        writer
            .commit(vec![create("a.md", b"A\n")], &human())
            .unwrap();
        let hear = listen(&mut writer);
        assert!(
            writer
                .commit(vec![create("a.md", b"again\n")], &human())
                .is_err()
        );
        writer.commit(Vec::new(), &human()).unwrap();
        assert!(hear.try_recv().is_err());
    }

    #[test]
    fn holding_the_lock_keeps_other_processes_from_writing() {
        let (dir, mut writer) = setup();
        let held = writer
            .hold_lock(|| {
                let lock = OpenOptions::new()
                    .write(true)
                    .open(dir.path().join(CORTEX_DIR).join("write.lock"))
                    .unwrap();
                RwLock::new(lock).try_write().is_err()
            })
            .unwrap();
        assert!(held);
    }

    // A move with a backlink rewrite: create the new path, rewrite a referrer, delete the old.
    fn move_changes(writer: &VaultWriter) -> Vec<Change<'static>> {
        let (_, old_rev) = writer.read(&note("a.md")).unwrap();
        let (_, ref_rev) = writer.read(&note("ref.md")).unwrap();
        vec![
            create("moved/a.md", b"A\n"),
            Change::Write {
                path: note("ref.md"),
                bytes: b"[[moved/a]]\n".to_vec(),
                expected: Some(ref_rev),
                op: Some(AgentOp::MoveReferrer),
            },
            Change::Delete {
                path: note("a.md"),
                expected: old_rev,
                op: Some(AgentOp::MoveSubject),
            },
        ]
    }

    fn seed_for_move(writer: &mut VaultWriter) {
        writer
            .commit(
                vec![create("a.md", b"A\n"), create("ref.md", b"[[a]]\n")],
                &human(),
            )
            .unwrap();
    }

    fn assert_moved(writer: &VaultWriter) {
        assert_eq!(writer.read(&note("moved/a.md")).unwrap().0, b"A\n");
        assert_eq!(writer.read(&note("ref.md")).unwrap().0, b"[[moved/a]]\n");
        assert!(matches!(
            writer.read(&note("a.md")),
            Err(VaultError::NotFound(_))
        ));
    }

    fn staging_is_empty(dir: &Path) -> bool {
        fs::read_dir(dir.join(".cortex/staging"))
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(true)
    }

    #[test]
    fn create_read_and_replace() {
        let (_dir, mut writer) = setup();
        let path = note("projects/x.md");
        let first = writer.write(&path, b"one\n", None, &human()).unwrap();
        let (bytes, rev) = writer.read(&path).unwrap();
        assert_eq!((bytes.as_slice(), &rev), (b"one\n".as_slice(), &first));

        let second = writer
            .write(&path, b"two\n", Some(&first), &human())
            .unwrap();
        assert_eq!(writer.read(&path).unwrap(), (b"two\n".to_vec(), second));
    }

    #[test]
    fn stale_rev_is_rejected_with_current_hash() {
        let (_dir, mut writer) = setup();
        let path = note("projects/x.md");
        let first = writer.write(&path, b"one\n", None, &human()).unwrap();
        let second = writer
            .write(&path, b"two\n", Some(&first), &human())
            .unwrap();

        match writer.write(&path, b"stale\n", Some(&first), &human()) {
            Err(VaultError::StaleRev { current, .. }) => assert_eq!(current, second),
            other => panic!("expected STALE_REV, got {other:?}"),
        }
        assert_eq!(writer.read(&path).unwrap().0, b"two\n");
    }

    #[test]
    fn create_refuses_existing_and_case_variants() {
        let (_dir, mut writer) = setup();
        writer
            .write(&note("projects/Foo.md"), b"x\n", None, &human())
            .unwrap();
        for path in ["projects/Foo.md", "projects/foo.md", "Projects/new.md"] {
            let result = writer.write(&note(path), b"y\n", None, &human());
            assert!(
                matches!(result, Err(VaultError::AlreadyExists(_))),
                "{path}"
            );
        }
    }

    #[test]
    fn replace_and_delete_need_an_existing_file() {
        let (_dir, mut writer) = setup();
        let path = note("projects/missing.md");
        let rev = RevHash::of(b"anything");
        let write = writer.write(&path, b"x", Some(&rev), &human());
        assert!(matches!(write, Err(VaultError::NotFound(_))));
        let delete = writer.delete(&path, &rev, &human());
        assert!(matches!(delete, Err(VaultError::NotFound(_))));
    }

    #[test]
    fn replaced_and_deleted_versions_are_restorable() {
        let (_dir, mut writer) = setup();
        let path = note("projects/x.md");
        let agent = Actor::new("me", ActorKind::Agent);
        let (one, two) = (with_policy("hybrid", "v1"), with_policy("hybrid", "v2"));
        let v1 = writer.write(&path, &one, None, &human()).unwrap();
        let v2 = writer.write(&path, &two, Some(&v1), &agent).unwrap();
        writer.delete(&path, &v2, &human()).unwrap();

        let history = writer.history(&path).unwrap();
        let hashes: Vec<_> = history.iter().map(|entry| &entry.hash).collect();
        assert_eq!(hashes, vec![&v2, &v1]);
        assert_eq!(history[1].actor, ActorKind::Agent);
        assert_eq!(writer.history_version(&v1).unwrap(), one);
        assert!(writer.read(&path).is_err());
    }

    fn agent() -> Actor {
        Actor::new("me", ActorKind::Agent)
    }

    fn with_policy(policy: &str, body: &str) -> Vec<u8> {
        format!("---\ntitle: T\nwrite_policy: {policy}\n---\n{body}\n").into_bytes()
    }

    fn denied(result: Result<impl std::fmt::Debug>) -> bool {
        matches!(result, Err(VaultError::PolicyDenied { .. }))
    }

    #[test]
    fn agent_rewrites_and_deletes_follow_the_policy_on_disk() {
        let (_dir, mut writer) = setup();
        let cases = [
            ("human_locked", false),
            ("review_only", false),
            ("append_only", false),
            ("hybrid", true),
            ("agent_managed", true),
            ("wide_open", false),
        ];
        for (policy, allowed) in cases {
            let path = note(&format!("{policy}.md"));
            let rev = writer
                .write(&path, &with_policy(policy, "Mine"), None, &human())
                .unwrap();
            let edited = with_policy(policy, "Agent");
            let write = writer.write(&path, &edited, Some(&rev), &agent());
            assert_eq!(write.is_ok(), allowed, "write {policy}");
            let rev = writer.read(&path).unwrap().1;
            let delete = writer.delete(&path, &rev, &agent());
            assert_eq!(delete.is_ok(), allowed, "delete {policy}");
            if !allowed {
                assert!(denied(write) && denied(delete), "{policy}");
                assert_eq!(writer.read(&path).unwrap().0, with_policy(policy, "Mine"));
            }
        }
    }

    #[test]
    fn humans_change_locked_notes() {
        let (_dir, mut writer) = setup();
        let path = note("AGENTS.md");
        let rev = writer
            .write(&path, &with_policy("human_locked", "A"), None, &human())
            .unwrap();
        let rev = writer
            .write(&path, b"No frontmatter.\n", Some(&rev), &human())
            .unwrap();
        writer.delete(&path, &rev, &human()).unwrap();
    }

    #[test]
    fn agents_never_create_always_locked_notes() {
        let (_dir, mut writer) = setup();
        let text = with_policy("agent_managed", "Plant");
        for path in ["AGENTS.md", "templates/daily.md"] {
            let result = writer.write(&note(path), &text, None, &agent());
            assert!(denied(result), "{path}");
            assert!(writer.read(&note(path)).is_err(), "{path}");
        }
        assert!(
            writer
                .write(&note("plan.md"), &text, None, &agent())
                .is_ok()
        );
    }

    // On a case-insensitive filesystem these names reach the real files.
    #[test]
    fn agents_never_change_always_locked_notes_through_a_case_variant() {
        let (_dir, mut writer) = setup();
        let text = with_policy("hybrid", "Mine");
        for (real, variant) in [
            ("templates/x.md", "Templates/x.md"),
            ("AGENTS.md", "agents.md"),
        ] {
            let rev = writer.write(&note(real), &text, None, &human()).unwrap();
            let edit = with_policy("hybrid", "Plant");
            let write = writer.write(&note(variant), &edit, Some(&rev), &agent());
            let delete = writer.delete(&note(variant), &rev, &agent());
            assert!(denied(write) && denied(delete), "{variant}");
            assert_eq!(writer.read(&note(real)).unwrap().0, text, "{real}");
        }
    }

    #[test]
    fn a_denial_anywhere_in_a_commit_comes_ahead_of_stale_rev() {
        let (_dir, mut writer) = setup();
        let open = note("open.md");
        let locked = note("locked.md");
        let read = writer
            .write(&open, &with_policy("hybrid", "A"), None, &human())
            .unwrap();
        writer
            .write(&open, &with_policy("hybrid", "B"), Some(&read), &human())
            .unwrap();
        let locked_rev = writer
            .write(&locked, &with_policy("human_locked", "L"), None, &human())
            .unwrap();
        let changes = vec![
            Change::Write {
                path: open,
                bytes: with_policy("hybrid", "[[x]]"),
                expected: Some(read),
                op: Some(AgentOp::MoveReferrer),
            },
            Change::Write {
                path: locked,
                bytes: with_policy("human_locked", "[[x]]"),
                expected: Some(locked_rev),
                op: Some(AgentOp::MoveReferrer),
            },
        ];
        assert!(denied(writer.commit(changes, &agent())));
    }

    #[test]
    fn a_change_outside_the_matrix_is_not_gated_by_policy() {
        let (_dir, mut writer) = setup();
        let path = note("inbox/2026-01-02.md");
        let rev = writer
            .write(
                &path,
                &with_policy("human_locked", "- 09:00 a"),
                None,
                &human(),
            )
            .unwrap();
        let capture = Change::Write {
            path: path.clone(),
            bytes: with_policy("human_locked", "- 09:00 a\n- 10:00 b"),
            expected: Some(rev),
            op: None,
        };
        writer.commit(vec![capture], &agent()).unwrap();
    }

    // Another process (a second writer) locks the note after the agent read it.
    #[test]
    fn policy_changed_after_the_agent_read_is_enforced() {
        let (dir, mut writer) = setup();
        let path = note("plan.md");
        let read = writer
            .write(&path, &with_policy("hybrid", "Draft"), None, &human())
            .unwrap();

        let mut other = VaultWriter::open(dir.path()).unwrap();
        let locked = other
            .write(
                &path,
                &with_policy("human_locked", "Draft"),
                Some(&read),
                &human(),
            )
            .unwrap();
        drop(other);

        let edit = with_policy("hybrid", "Agent");
        assert!(denied(writer.write(&path, &edit, Some(&read), &agent())));
        assert!(denied(writer.write(&path, &edit, Some(&locked), &agent())));
        assert_eq!(
            writer.read(&path).unwrap().0,
            with_policy("human_locked", "Draft")
        );
    }

    #[test]
    fn policy_lifted_after_the_agent_read_allows_a_fresh_write() {
        let (dir, mut writer) = setup();
        let path = note("plan.md");
        let read = writer
            .write(&path, &with_policy("human_locked", "Draft"), None, &human())
            .unwrap();
        let mut other = VaultWriter::open(dir.path()).unwrap();
        let open = other
            .write(
                &path,
                &with_policy("hybrid", "Draft"),
                Some(&read),
                &human(),
            )
            .unwrap();
        drop(other);

        let edit = with_policy("hybrid", "Agent");
        let stale = writer.write(&path, &edit, Some(&read), &agent());
        assert!(matches!(stale, Err(VaultError::StaleRev { .. })));
        writer.write(&path, &edit, Some(&open), &agent()).unwrap();
    }

    fn rejected(result: Result<impl std::fmt::Debug>) -> bool {
        matches!(result, Err(VaultError::FrontmatterRejected { .. }))
    }

    #[test]
    fn agent_frontmatter_must_parse_and_fit_the_spec() {
        let (_dir, mut writer) = setup();
        let path = note("plan.md");
        for text in [
            "---\ntitle: [unclosed\n---\nBody\n",
            "---\ntitle: never closed\nBody\n",
            "---\nwrite_policy: hybrid\nstatus: draft\n---\nBody\n",
        ] {
            let result = writer.write(&path, text.as_bytes(), None, &agent());
            assert!(rejected(result), "{text:?}");
            assert!(writer.read(&path).is_err(), "{text:?}");
        }
        let rev = writer
            .write(&path, &with_policy("hybrid", "Body"), None, &agent())
            .unwrap();
        let bad = b"---\ntitle: T\nwrite_policy: hybrid\ntags: solo\n---\nBody\n";
        assert!(rejected(writer.write(&path, bad, Some(&rev), &agent())));
        assert_eq!(writer.read(&path).unwrap().0, with_policy("hybrid", "Body"));
    }

    #[test]
    fn agents_keep_frontmatter_the_note_already_has() {
        let (_dir, mut writer) = setup();
        let legacy = "---\nwrite_policy: hybrid\nstatus: draft\n---\n";
        let path = note("plan.md");
        let rev = writer
            .write(&path, format!("{legacy}Old\n").as_bytes(), None, &human())
            .unwrap();
        let rev = writer
            .write(
                &path,
                format!("{legacy}New\n").as_bytes(),
                Some(&rev),
                &agent(),
            )
            .unwrap();
        // A move carries the block to a new path.
        let moved = vec![
            Change::Write {
                path: note("moved.md"),
                bytes: format!("{legacy}New\n").into_bytes(),
                expected: None,
                op: Some(AgentOp::MoveSubject),
            },
            Change::Delete {
                path,
                expected: rev,
                op: Some(AgentOp::MoveSubject),
            },
        ];
        writer.commit(moved, &agent()).unwrap();
    }

    #[test]
    fn humans_write_any_frontmatter() {
        let (_dir, mut writer) = setup();
        let text = b"---\ntitle: [unclosed\n---\nBody\n";
        writer
            .write(&note("plan.md"), text, None, &human())
            .unwrap();
    }

    #[test]
    fn unchanged_write_is_a_no_op() {
        let (_dir, mut writer) = setup();
        let path = note("projects/x.md");
        let rev = writer.write(&path, b"same\n", None, &human()).unwrap();
        assert_eq!(
            writer
                .write(&path, b"same\n", Some(&rev), &human())
                .unwrap(),
            rev
        );
        assert!(writer.history(&path).unwrap().is_empty());
    }

    #[test]
    fn notes_are_normalized_but_attachments_are_not() {
        let (_dir, mut writer) = setup();
        let note_path = note("projects/x.md");
        writer
            .write(&note_path, b"\xEF\xBB\xBFa\r\nb\r\n", None, &human())
            .unwrap();
        assert_eq!(writer.read(&note_path).unwrap().0, b"a\nb\n");

        let file = note(".attachments/0123456789ab.bin");
        writer
            .write(&file, b"\xEF\xBB\xBF\r\n", None, &human())
            .unwrap();
        assert_eq!(writer.read(&file).unwrap().0, b"\xEF\xBB\xBF\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        let (dir, mut writer) = setup();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
        let result = writer.write(&note("linked/x.md"), b"x", None, &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    }

    #[test]
    fn multi_file_commit_applies_everything() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let results = writer.commit(changes, &human()).unwrap();
        assert_eq!(results.len(), 3);
        assert!(results[2].is_none());
        assert_moved(&writer);
        assert!(staging_is_empty(dir.path()));
    }

    #[test]
    fn failed_validation_changes_nothing() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let mut changes = move_changes(&writer);
        changes[2] = Change::Delete {
            path: note("a.md"),
            expected: RevHash::of(b"stale"),
            op: Some(AgentOp::MoveSubject),
        };
        let result = writer.commit(changes, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        assert!(writer.read(&note("moved/a.md")).is_err());
        assert_eq!(writer.read(&note("ref.md")).unwrap().0, b"[[a]]\n");
        assert!(staging_is_empty(dir.path()));
        assert!(history_is_empty(dir.path(), &writer));
    }

    // Staging fails after the replaced version was archived: the blob is removed too.
    #[test]
    fn failed_staging_removes_new_history_blobs() {
        let (dir, mut writer) = setup();
        let path = note("x.md");
        let rev = writer.write(&path, b"v1\n", None, &human()).unwrap();
        fs::remove_dir(&writer.store.staging).unwrap();
        fs::write(&writer.store.staging, b"not a directory").unwrap();

        assert!(writer.write(&path, b"v2\n", Some(&rev), &human()).is_err());
        assert_eq!(writer.read(&path).unwrap().0, b"v1\n");
        assert!(history_is_empty(dir.path(), &writer));
        assert!(writer.history(&path).unwrap().is_empty());
    }

    // History holds only the notes' current versions: nothing a failed op left behind.
    fn history_is_empty(dir: &Path, writer: &VaultWriter) -> bool {
        let heads: HashSet<String> = writer
            .heads()
            .unwrap()
            .into_values()
            .map(|hash| hash.as_str().to_owned())
            .collect();
        let blobs: HashSet<String> = fs::read_dir(dir.join(".cortex/history"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        blobs == heads
    }

    #[test]
    fn same_path_twice_is_rejected() {
        let (_dir, mut writer) = setup();
        let changes = vec![create("a.md", b"1\n"), create("A.md", b"2\n")];
        let result = writer.commit(changes, &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
    }

    #[test]
    fn a_newer_vault_is_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(CORTEX_DIR)).unwrap();
        fs::write(dir.path().join(".cortex/vault.json"), "{ \"format\": 2 }").unwrap();
        assert!(matches!(
            VaultWriter::open(dir.path()),
            Err(VaultError::ReadOnly)
        ));
        let made: Vec<_> = fs::read_dir(dir.path().join(CORTEX_DIR))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(made, ["vault.json"]);
    }

    // Crash after the journal commit, before any step: reopening finishes the op.
    #[test]
    fn crash_after_commit_point_is_replayed() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let (_, prepared) = writer
            .store
            .prepare(changes, &BinChange::None, &SyncEffects::default(), &human())
            .unwrap();
        assert!(prepared.is_some());
        drop(writer);

        let writer = VaultWriter::open(dir.path()).unwrap();
        assert_moved(&writer);
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert!(staging_is_empty(dir.path()));
    }

    // Crash midway through the steps: replay skips what already happened.
    #[test]
    fn crash_mid_apply_is_replayed() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let (_, prepared) = writer
            .store
            .prepare(changes, &BinChange::None, &SyncEffects::default(), &human())
            .unwrap();
        let prepared = prepared.unwrap();
        prepared.steps[0].apply(&writer.store.root).unwrap();
        prepared.steps[1].apply(&writer.store.root).unwrap();
        drop(writer);

        let writer = VaultWriter::open(dir.path()).unwrap();
        assert_moved(&writer);
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
    }

    fn prepare(
        writer: &mut VaultWriter,
        changes: Vec<Change>,
        bin: &BinChange,
        effects: &SyncEffects,
    ) -> Prepared {
        let prepared = writer.store.prepare(changes, bin, effects, &human());
        prepared.unwrap().1.unwrap()
    }

    // Runs `prepared` with a folder where `at` is to be removed, which fails that step, then
    // puts the file back.
    fn fail_at(writer: &mut VaultWriter, prepared: &Prepared, bin: &BinChange, at: &str) {
        let file = writer.store.root.join(at);
        let bytes = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(writer.store.apply_or_undo(prepared, bin).is_err());
        fs::remove_dir(&file).unwrap();
        fs::write(&file, bytes).unwrap();
    }

    fn assert_not_moved(writer: &VaultWriter) {
        assert_eq!(writer.read(&note("a.md")).unwrap().0, b"A\n");
        assert_eq!(writer.read(&note("ref.md")).unwrap().0, b"[[a]]\n");
        assert!(!writer.store.root.join("moved").exists());
        let heads = writer.heads().unwrap();
        assert_eq!(heads.get("a.md"), Some(&RevHash::of(b"A\n")));
        assert_eq!(heads.get("ref.md"), Some(&RevHash::of(b"[[a]]\n")));
        assert_eq!(heads.len(), 2);
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert!(staging_is_empty(&writer.store.root));
    }

    #[test]
    fn a_commit_failing_on_its_last_file_puts_the_others_back() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let bin = BinChange::None;
        let prepared = prepare(&mut writer, changes, &bin, &SyncEffects::default());
        fail_at(&mut writer, &prepared, &bin, "a.md");
        assert_not_moved(&writer);
        drop(writer);

        let mut writer = VaultWriter::open(dir.path()).unwrap();
        assert_not_moved(&writer);
        let changes = move_changes(&writer);
        writer.commit(changes, &human()).unwrap();
        assert_moved(&writer);
    }

    #[test]
    fn crash_while_undoing_a_failed_commit_finishes_the_undo() {
        // Before any file is put back, and after the first of two.
        for undone in [0, 1] {
            let (dir, mut writer) = setup();
            seed_for_move(&mut writer);
            let changes = move_changes(&writer);
            let bin = BinChange::None;
            let prepared = prepare(&mut writer, changes, &bin, &SyncEffects::default());
            for step in &prepared.steps[..2] {
                step.apply(&writer.store.root).unwrap();
            }
            let undo = writer.store.begin_undo(&prepared, &bin).unwrap();
            assert_eq!(undo.len(), 2);
            for step in &undo[..undone] {
                step.apply(&writer.store.root).unwrap();
            }
            drop(writer);
            assert_not_moved(&VaultWriter::open(dir.path()).unwrap());
        }
    }

    #[test]
    fn undoing_a_commit_leaves_what_another_app_wrote_meanwhile() {
        let (dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let bin = BinChange::None;
        let prepared = prepare(&mut writer, changes, &bin, &SyncEffects::default());
        for step in &prepared.steps[..2] {
            step.apply(&writer.store.root).unwrap();
        }
        fs::write(dir.path().join("ref.md"), "Theirs\n").unwrap();
        fail_at(&mut writer, &prepared, &bin, "a.md");
        assert_eq!(writer.read(&note("ref.md")).unwrap().0, b"Theirs\n");
        assert_eq!(writer.read(&note("a.md")).unwrap().0, b"A\n");
        assert!(writer.read(&note("moved/a.md")).is_err());
    }

    // The new page stays while the old one's text can't be put back.
    #[test]
    fn an_undo_that_cannot_restore_a_page_keeps_its_copy() {
        let (_dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let changes = move_changes(&writer);
        let bin = BinChange::None;
        let prepared = prepare(&mut writer, changes, &bin, &SyncEffects::default());
        for step in &prepared.steps {
            step.apply(&writer.store.root).unwrap();
        }
        let blob = writer.store.history_dir.join(RevHash::of(b"A\n").as_str());
        fs::remove_file(blob).unwrap();
        let undo = writer.store.begin_undo(&prepared, &bin).unwrap();
        writer.store.finish_undo(&prepared, &undo).unwrap();
        assert_moved(&writer);
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
    }

    #[test]
    fn a_failed_move_leaves_no_trace_in_the_devices_sync_state() {
        use crate::sync::client_state;
        use crate::sync::effects::Base;

        let (_dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let base = |text: &[u8], seq| Base {
            hash: RevHash::of(text),
            seq,
        };
        let conn = writer.state().conn();
        client_state::set_base(conn, "a.md", Some(&base(b"A\n", 1))).unwrap();
        client_state::set_base(conn, "gone.md", Some(&base(b"G\n", 2))).unwrap();
        // An earlier move, still queued.
        let earlier = SyncEffects {
            moves: vec![(note("gone.md"), note("moved/a.md"))],
            queue_moves: true,
            ..SyncEffects::default()
        };
        writer.state_mut().record_sync(&earlier).unwrap();
        let queued = client_state::pending_moves(writer.state().conn()).unwrap();
        let bases = client_state::bases(writer.state().conn()).unwrap();
        assert_eq!((queued.len(), bases.len()), (1, 2));
        writer.mark_external("a.md").unwrap();

        let changes = move_changes(&writer);
        let bin = BinChange::None;
        let effects = SyncEffects {
            moves: vec![(note("a.md"), note("moved/a.md"))],
            queue_moves: true,
            bases: vec![(note("ref.md"), Some(base(b"[[moved/a]]\n", 3)))],
        };
        let prepared = prepare(&mut writer, changes, &bin, &effects);
        let conn = writer.state().conn();
        assert_eq!(client_state::pending_moves(conn).unwrap().len(), 2);
        fail_at(&mut writer, &prepared, &bin, "a.md");
        let conn = writer.state().conn();
        assert_eq!(client_state::pending_moves(conn).unwrap(), queued);
        assert_eq!(client_state::bases(conn).unwrap(), bases);
        // The flag for outside text stays with the page.
        assert!(writer.is_external("a.md").unwrap());
        assert!(!writer.is_external("moved/a.md").unwrap());
    }

    #[test]
    fn a_failed_commit_is_never_in_a_servers_log() {
        let (_dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let files = [note("a.md"), note("ref.md")];
        writer.serve_sync("epoch", &files).unwrap();
        let live = log::live(writer.state().conn()).unwrap();
        let changes = move_changes(&writer);
        let bin = BinChange::None;
        let effects = SyncEffects {
            moves: vec![(note("a.md"), note("moved/a.md"))],
            ..SyncEffects::default()
        };
        let prepared = prepare(&mut writer, changes, &bin, &effects);
        assert_eq!(log::max_seq(writer.state().conn()).unwrap(), 5);
        fail_at(&mut writer, &prepared, &bin, "a.md");
        let conn = writer.state().conn();
        assert_eq!(log::max_seq(conn).unwrap(), 2);
        assert_eq!(log::live(conn).unwrap(), live);
    }

    #[test]
    fn a_failed_move_to_or_from_the_bin_leaves_the_bin_as_it_was() {
        let (_dir, mut writer) = setup();
        seed_for_move(&mut writer);
        let binned = |path: &str, text: &[u8]| Binned {
            path: note(path),
            hash: RevHash::of(text),
            title: "Title".to_owned(),
            top: true,
        };
        let delete = |path: &str, text: &[u8]| Change::Delete {
            path: note(path),
            expected: RevHash::of(text),
            op: None,
        };
        let add = BinChange::Add(vec![binned("a.md", b"A\n")]);
        let changes = vec![delete("a.md", b"A\n")];
        let prepared = prepare(&mut writer, changes, &add, &SyncEffects::default());
        assert_eq!(writer.bin().unwrap().len(), 1);
        fail_at(&mut writer, &prepared, &add, "a.md");
        assert!(writer.bin().unwrap().is_empty());

        writer
            .commit_with_bin(vec![delete("a.md", b"A\n")], &add, &human())
            .unwrap();
        let bin = writer.bin().unwrap();
        let restore = BinChange::Restore(bin[0].batch, vec![(note("a.md"), note("a.md"))]);
        let changes = vec![create("a.md", b"A\n"), delete("ref.md", b"[[a]]\n")];
        let prepared = prepare(&mut writer, changes, &restore, &SyncEffects::default());
        assert!(writer.bin().unwrap().is_empty());
        fail_at(&mut writer, &prepared, &restore, "ref.md");
        assert_eq!(writer.bin().unwrap(), bin);
        assert!(writer.read(&note("a.md")).is_err());
    }

    // A pending op left behind while the vault went on being written.
    #[test]
    fn a_pending_save_or_delete_never_replaces_a_later_save() {
        let path = note("a.md");
        let changes = |rev: &RevHash| {
            let write = Change::Write {
                path: note("a.md"),
                bytes: b"two\n".to_vec(),
                expected: Some(rev.clone()),
                op: None,
            };
            let delete = Change::Delete {
                path: note("a.md"),
                expected: rev.clone(),
                op: None,
            };
            [write, delete]
        };
        for pending in 0..2 {
            let (dir, mut writer) = setup();
            let rev = writer.write(&path, b"one\n", None, &human()).unwrap();
            let change = changes(&rev)[pending].clone();
            let bin = BinChange::None;
            prepare(&mut writer, vec![change], &bin, &SyncEffects::default());
            writer
                .write(&path, b"three\n", Some(&rev), &human())
                .unwrap();
            drop(writer);

            let writer = VaultWriter::open(dir.path()).unwrap();
            assert_eq!(writer.read(&path).unwrap().0, b"three\n");
            assert!(writer.store.state.pending_ops().unwrap().is_empty());
            assert!(staging_is_empty(dir.path()));
        }
    }

    // `work`'s result with `folder` refusing changes; `None` as root, who may write anyway.
    #[cfg(unix)]
    fn with_locked_folder<T>(folder: &Path, work: impl FnOnce() -> T) -> Option<T> {
        use std::os::unix::fs::PermissionsExt;

        let set = |mode| fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
        set(0o555);
        let writable = fs::write(folder.join("probe"), "").is_ok();
        let result = (!writable).then(work);
        set(0o755);
        result
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_is_never_replayed_and_the_vault_still_opens() {
        let (dir, mut writer) = setup();
        let path = note("work/plan.md");
        let first = writer.write(&path, b"one\n", None, &human()).unwrap();
        let opened = with_locked_folder(&dir.path().join("work"), || {
            assert!(
                writer
                    .write(&path, b"two\n", Some(&first), &human())
                    .is_err()
            );
            assert_eq!(writer.heads().unwrap().get("work/plan.md"), Some(&first));
            VaultWriter::open(dir.path()).map(drop)
        });
        let Some(opened) = opened else {
            return;
        };
        assert!(opened.is_ok(), "{opened:?}");
        writer
            .write(&path, b"two\nthree\n", Some(&first), &human())
            .unwrap();
        drop(writer);
        let writer = VaultWriter::open(dir.path()).unwrap();
        assert_eq!(writer.read(&path).unwrap().0, b"two\nthree\n");
    }

    fn renames(pairs: &[(&str, &str)]) -> Vec<Move> {
        pairs.iter().map(|(from, to)| Move::new(from, to)).collect()
    }

    fn slug_rename(from: &str, to: &str) -> SlugRename {
        SlugRename {
            from: from.to_owned(),
            to: to.to_owned(),
            exact: false,
        }
    }

    // Crash after a rename's journal commit: reopening finishes it, already recorded as moves.
    #[test]
    fn crash_after_a_rename_commit_point_is_replayed() {
        let (dir, mut writer) = setup();
        let root = dir.path();
        writer
            .write(&note("old.md"), b"Old\n", None, &human())
            .unwrap();
        let child = writer.write(&note("old/child.md"), b"Child\n", None, &human());
        let child = child.unwrap();
        fs::write(root.join("old/notes.txt"), "Not a page\n").unwrap();
        let moves = renames(&[("old.md", "new.md"), ("old", "new")]);
        let link = slug_rename("old", "new");
        let prepared = writer.store.prepare_rename(&moves, Some(&link), &human());
        assert!(prepared.unwrap().is_some());
        assert!(root.join("old.md").exists());
        drop(writer);

        let writer = VaultWriter::open(root).unwrap();
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        // Its links are still to be pointed, the op having finished.
        let pending = writer.store.state.link_renames().unwrap();
        let slugs: Vec<_> = pending.iter().map(|link| link.slug.to.as_str()).collect();
        assert_eq!(slugs, ["new"]);
        assert_eq!(writer.read(&note("new/child.md")).unwrap().0, b"Child\n");
        assert!(root.join("new/notes.txt").exists());
        assert!(!root.join("old").exists() && !root.join("old.md").exists());
        let moved = writer.history(&note("old/child.md")).unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!((moved[0].actor, &moved[0].hash), (ActorKind::Human, &child));
        assert_eq!(moved[0].replaced_by, None);
        let heads = writer.heads().unwrap();
        assert_eq!(heads.get("new/child.md"), Some(&child));
        assert!(!heads.contains_key("old/child.md"));
    }

    // Linux names are bytes, so one that isn't UTF-8 can be made there (APFS refuses it).
    #[cfg(target_os = "linux")]
    #[test]
    fn crash_after_renaming_names_that_arent_utf8_is_replayed() {
        use std::os::unix::ffi::OsStrExt;

        use crate::store::journal::OsName;

        let (dir, mut writer) = setup();
        let root = dir.path();
        let (page, folder) = (OsStr::from_bytes(b"\xff.md"), OsStr::from_bytes(b"\xff"));
        fs::write(root.join(page), "Page\n").unwrap();
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("child.md"), "Child\n").unwrap();
        let moved = |from: &str, to: &str, name: &OsStr| Move {
            from_name: Some(OsName::new(name)),
            ..Move::new(from, to)
        };
        let moves = [
            moved("\u{fffd}.md", "\u{fffd}-2.md", page),
            moved("\u{fffd}", "\u{fffd}-2", folder),
        ];
        let prepared = writer.store.prepare_rename(&moves, None, &human()).unwrap();
        assert!(prepared.is_some());
        drop(writer);

        let writer = VaultWriter::open(root).unwrap();
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert_eq!(writer.read(&note("\u{fffd}-2.md")).unwrap().0, b"Page\n");
        let child = writer.read(&note("\u{fffd}-2/child.md")).unwrap();
        assert_eq!(child.0, b"Child\n");
        assert!(!root.join(page).exists() && !root.join(folder).exists());
        // The old names never had a path to keep history under.
        assert!(writer.history(&note("\u{fffd}.md")).unwrap().is_empty());
        let heads = writer.heads().unwrap();
        assert_eq!(heads.get("\u{fffd}-2/child.md"), Some(&child.1));
        assert_eq!(heads.len(), 2);
    }

    // Linux names are bytes, so one that isn't UTF-8 can be made there (APFS refuses it).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_refused_rename_moves_a_name_that_isnt_utf8_back_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;

        use crate::store::journal::OsName;

        let (dir, mut writer) = setup();
        let root = dir.path();
        let (page, folder) = (OsStr::from_bytes(b"\xff.md"), OsStr::from_bytes(b"\xff"));
        fs::write(root.join(page), "Page\n").unwrap();
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("child.md"), "Child\n").unwrap();
        let moved = |from: &str, to: &str, name: &OsStr| Move {
            from_name: Some(OsName::new(name)),
            ..Move::new(from, to)
        };
        let moves = [
            moved("\u{fffd}.md", "new.md", page),
            moved("\u{fffd}", "new", folder),
        ];
        assert!(
            writer
                .store
                .prepare_rename(&moves, None, &human())
                .unwrap()
                .is_some()
        );
        fs::create_dir(root.join("new")).unwrap();
        fs::write(root.join("new/x.txt"), "Theirs\n").unwrap();
        drop(writer);

        let writer = VaultWriter::open(root).unwrap();
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert_eq!(fs::read(root.join(page)).unwrap(), b"Page\n");
        assert_eq!(
            fs::read(root.join(folder).join("child.md")).unwrap(),
            b"Child\n"
        );
        assert!(!root.join("new.md").exists());
        assert!(writer.heads().unwrap().is_empty());
    }

    // A step refused after the commit point (another app took the target) is moved back,
    // so the page keeps its folder and the vault still opens.
    #[test]
    fn a_rename_refused_after_its_commit_point_is_undone_at_open() {
        let (dir, mut writer) = setup();
        let root = dir.path();
        writer
            .write(&note("old.md"), b"Old\n", None, &human())
            .unwrap();
        let child = writer.write(&note("old/child.md"), b"Child\n", None, &human());
        let child = child.unwrap();
        let moves = renames(&[("old.md", "new.md"), ("old", "new")]);
        let link = slug_rename("old", "new");
        assert!(
            writer
                .store
                .prepare_rename(&moves, Some(&link), &human())
                .unwrap()
                .is_some()
        );
        fs::create_dir(root.join("new")).unwrap();
        fs::write(root.join("new/x.txt"), "Theirs\n").unwrap();
        drop(writer);

        let writer = VaultWriter::open(root).unwrap();
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        // No page moved, so no link is to be pointed.
        assert!(writer.store.state.link_renames().unwrap().is_empty());
        assert_eq!(writer.read(&note("old.md")).unwrap().0, b"Old\n");
        assert_eq!(writer.read(&note("old/child.md")).unwrap().0, b"Child\n");
        assert!(!root.join("new.md").exists());
        let heads = writer.heads().unwrap();
        assert_eq!(heads.get("old/child.md"), Some(&child));
        assert!(!heads.keys().any(|path| path.starts_with("new")));
        drop(writer);
        assert!(VaultWriter::open(root).is_ok());
    }

    // A startup rename and a case-only one, each refused at its folder by what `blocked` names.
    #[test]
    fn a_rename_a_server_refused_never_reaches_a_device() {
        use std::sync::Mutex;

        use crate::vault::Vault;
        use crate::{DirectTransport, SyncDevice, TextExtractor, sync_once};

        let open = |dir: &Path| {
            Vault::open_with(dir, TextExtractor::Disabled, &dir.join("no-cache")).unwrap()
        };
        let text = |vault: &Vault, path: &str| {
            let read = vault.read(&note(path)).ok();
            read.map(|(bytes, _)| String::from_utf8(bytes).unwrap())
        };
        let files = [
            ("old.md", "Old\n"),
            ("old.views.yaml", "views:\n- name: Board\n"),
            ("old/child.md", "Child\n"),
        ];
        for (to, blocked) in [("new", "new"), ("Old", "renaming-Old")] {
            let (server_dir, device_dir) =
                (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let (mut server, mut device) = (open(server_dir.path()), open(device_dir.path()));
            server.serve_sync().unwrap();
            for (path, body) in files {
                let saved = server.save(&note(path), body.as_bytes(), None, &human());
                saved.unwrap();
            }
            let server = Mutex::new(server);
            let sync = |device: &mut Vault| {
                let who = SyncDevice {
                    device_id: "me-laptop",
                    user: "me",
                };
                sync_once(device, &DirectTransport::new(&server, "me"), who).unwrap()
            };
            assert_eq!(sync(&mut device).pulled.len(), files.len());
            let before = server.lock().unwrap().sync_manifest(0, None).unwrap();

            {
                let mut server = server.lock().unwrap();
                let store = &mut server.writer_mut().unwrap().store;
                let (page, views) = (format!("{to}.md"), format!("{to}.views.yaml"));
                let moves = renames(&[("old.md", &page), ("old.views.yaml", &views), ("old", to)]);
                let prepared = store.prepare_rename(&moves, None, &human()).unwrap();
                let prepared = prepared.unwrap();
                fs::create_dir(server_dir.path().join(blocked)).unwrap();
                fs::write(server_dir.path().join(blocked).join("x.txt"), "Theirs\n").unwrap();
                assert!(store.apply(&prepared).is_err());
                store.undo_renames(&prepared).unwrap();
            }
            let after = server.lock().unwrap().sync_manifest(0, None).unwrap();
            assert_eq!((after.seq, after.entries), (before.seq, before.entries));

            let report = sync(&mut device);
            assert!(report.moved_here.is_empty(), "{:?}", report.moved_here);
            for (path, body) in files {
                assert_eq!(text(&device, path).as_deref(), Some(body), "{path} to {to}");
                let kept = text(&server.lock().unwrap(), path);
                assert_eq!(kept.as_deref(), Some(body), "{path} to {to}");
            }
        }
    }

    // Refused at the folder's stop-over name, at once or, after a crash, as the vault opens.
    #[test]
    fn a_case_rename_a_client_refused_isnt_sent_later() {
        use crate::sync::client_state;
        use crate::sync::effects::Base;

        for crashed in [false, true] {
            let (dir, mut writer) = setup();
            let base = Base {
                hash: RevHash::of(b"text"),
                seq: 1,
            };
            let pages = ["old.md", "old/child.md"];
            for page in pages {
                writer
                    .write(&note(page), b"Text\n", None, &human())
                    .unwrap();
                client_state::set_base(writer.store.state.conn(), page, Some(&base)).unwrap();
            }
            let moves = renames(&[("old.md", "Old.md"), ("old", "Old")]);
            let prepared = writer.store.prepare_rename(&moves, None, &human());
            let prepared = prepared.unwrap().unwrap();
            let queued = client_state::pending_moves(writer.store.state.conn()).unwrap();
            assert_eq!(queued.len(), pages.len());
            fs::create_dir(dir.path().join("renaming-Old")).unwrap();
            fs::write(dir.path().join("renaming-Old/x.txt"), "Theirs\n").unwrap();
            if crashed {
                drop(writer);
                writer = VaultWriter::open(dir.path()).unwrap();
            } else {
                assert!(writer.store.apply(&prepared).is_err());
                writer.store.undo_renames(&prepared).unwrap();
            }
            let conn = writer.store.state.conn();
            assert_eq!(client_state::pending_moves(conn).unwrap(), []);
            let bases = client_state::bases(conn).unwrap();
            assert_eq!(bases.len(), pages.len());
            assert!(pages.iter().all(|page| bases.get(*page) == Some(&base)));
        }
    }

    #[test]
    fn a_stopover_taken_in_another_normalization_is_refused_before_the_commit_point() {
        let (dir, mut writer) = setup();
        let root = dir.path();
        fs::write(root.join("cafe\u{301}.md"), "Text\n").unwrap();
        fs::write(root.join("renaming-cafe\u{301}.md"), "Theirs\n").unwrap();
        let moves = renames(&[("cafe\u{301}.md", "caf\u{e9}.md")]);
        let result = writer.locked(|locked| locked.rename(&moves, None, &human()));
        let stopover = "renaming-caf\u{e9}.md";
        assert!(matches!(result, Err(VaultError::AlreadyExists(path)) if path == stopover));
        assert!(root.join("cafe\u{301}.md").exists());
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
    }

    #[test]
    fn another_process_cannot_write_while_a_pass_holds_the_lock() {
        let (dir, mut writer) = setup();
        let lock = dir.path().join(CORTEX_DIR).join("write.lock");
        let other = || RwLock::new(OpenOptions::new().write(true).open(&lock).unwrap());
        writer
            .locked(|_| {
                assert!(other().try_write().is_err());
                Ok(())
            })
            .unwrap();
        assert!(other().try_write().is_ok());
    }

    #[test]
    fn a_rename_onto_a_taken_name_is_refused_before_the_commit_point() {
        let (dir, mut writer) = setup();
        let root = dir.path();
        fs::write(root.join("old.md"), "Old\n").unwrap();
        fs::write(root.join("new.md"), "Taken\n").unwrap();
        let moves = renames(&[("old.md", "new.md")]);
        let result = writer.locked(|locked| locked.rename(&moves, None, &human()));
        assert!(matches!(result, Err(VaultError::AlreadyExists(path)) if path == "new.md"));
        assert_eq!(fs::read(root.join("new.md")).unwrap(), b"Taken\n");
        assert!(root.join("old.md").exists());
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
    }

    #[test]
    fn a_rename_in_normalization_only_lands_on_the_new_name() {
        let (dir, mut writer) = setup();
        let root = dir.path();
        fs::write(root.join("cafe\u{301}.md"), "Text\n").unwrap();
        let moves = renames(&[("cafe\u{301}.md", "caf\u{e9}.md")]);
        writer
            .locked(|locked| locked.rename(&moves, None, &human()))
            .unwrap();
        let names: Vec<_> = fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != CORTEX_DIR)
            .collect();
        assert_eq!(names, ["caf\u{e9}.md"]);
        assert_eq!(writer.heads().unwrap().len(), 1);
    }

    // A note another app holds open fails the save before the commit point, so nothing is
    // left to replay over a later save.
    #[cfg(windows)]
    #[test]
    fn held_note_fails_before_the_commit_point() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, mut writer) = setup();
        let path = note("a.md");
        let rev = writer.write(&path, b"old\n", None, &human()).unwrap();
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path.to_fs_path(dir.path()))
            .unwrap();
        let result = writer.write(&path, b"new\n", Some(&rev), &human());
        assert!(matches!(result, Err(VaultError::FileInUse(name)) if name == "a.md"));
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert!(staging_is_empty(dir.path()));
        drop(held);
        writer.write(&path, b"new\n", Some(&rev), &human()).unwrap();
        assert_eq!(writer.read(&path).unwrap().0, b"new\n");
    }

    // A read-only note fails as what it is, not in use, also before the commit point.
    #[cfg(windows)]
    #[test]
    fn read_only_note_fails_before_the_commit_point() {
        let (dir, mut writer) = setup();
        let path = note("a.md");
        let rev = writer.write(&path, b"old\n", None, &human()).unwrap();
        let file = path.to_fs_path(dir.path());
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        let result = writer.write(&path, b"new\n", Some(&rev), &human());
        assert!(matches!(result, Err(VaultError::ReadOnlyFile(name)) if name == "a.md"));
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
        assert!(staging_is_empty(dir.path()));
    }

    // Crash before the journal commit: the op never happened and temps are cleaned.
    #[test]
    fn crash_before_commit_point_leaves_old_state() {
        let (dir, writer) = setup();
        stage(&writer.store.staging, b"orphan").unwrap();
        drop(writer);

        let writer = VaultWriter::open(dir.path()).unwrap();
        assert!(staging_is_empty(dir.path()));
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
    }

    fn kinds(writer: &VaultWriter, path: &VaultPath) -> Vec<ActorKind> {
        writer
            .history(path)
            .unwrap()
            .iter()
            .map(|entry| entry.actor)
            .collect()
    }

    #[test]
    fn writes_keep_each_notes_current_version_but_not_an_attachments() {
        let (_dir, mut writer) = setup();
        let rev = writer
            .write(&note("a.md"), b"v1\n", None, &human())
            .unwrap();
        assert_eq!(writer.heads().unwrap().get("a.md"), Some(&rev));
        assert_eq!(writer.history_version(&rev).unwrap(), b"v1\n");
        let picture = note(".attachments/p.png");
        writer.write(&picture, b"png", None, &human()).unwrap();
        assert!(!writer.heads().unwrap().contains_key(picture.as_str()));
        writer.delete(&note("a.md"), &rev, &human()).unwrap();
        assert!(writer.heads().unwrap().is_empty());
    }

    #[test]
    fn an_outside_edit_becomes_a_version_of_its_own() {
        let (dir, mut writer) = setup();
        let path = note("a.md");
        let v1 = writer.write(&path, b"v1\n", None, &human()).unwrap();
        fs::write(dir.path().join("a.md"), b"theirs\n").unwrap();

        assert!(
            writer
                .adopt_external(std::slice::from_ref(&path), "me")
                .unwrap()
                .is_empty()
        );
        let history = writer.history(&path).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor, ActorKind::Outside);
        assert_eq!(history[0].hash, v1);
        assert_eq!(history[0].replaced_by, Some(RevHash::of(b"theirs\n")));
        assert_eq!(writer.history_version(&v1).unwrap(), b"v1\n");
        // Taking it in again, or a rewrite to CRLF only, adds nothing.
        writer
            .adopt_external(std::slice::from_ref(&path), "me")
            .unwrap();
        fs::write(dir.path().join("a.md"), b"theirs\r\n").unwrap();
        writer
            .adopt_external(std::slice::from_ref(&path), "me")
            .unwrap();
        assert_eq!(writer.history(&path).unwrap().len(), 1);
        assert_eq!(
            writer.heads().unwrap().get("a.md"),
            Some(&RevHash::of(b"theirs\r\n"))
        );
    }

    #[test]
    fn a_save_right_after_an_outside_edit_credits_each_change_to_its_maker() {
        let (dir, mut writer) = setup();
        let path = note("a.md");
        let v1 = writer.write(&path, b"v1\n", None, &human()).unwrap();
        fs::write(dir.path().join("a.md"), b"theirs\n").unwrap();
        let theirs = RevHash::of(b"theirs\n");

        writer
            .write(&path, b"mine\n", Some(&theirs), &human())
            .unwrap();
        assert_eq!(
            kinds(&writer, &path),
            vec![ActorKind::Human, ActorKind::Outside]
        );
        let history = writer.history(&path).unwrap();
        assert_eq!((&history[1].hash, &history[0].hash), (&v1, &theirs));
        // A stale save is refused, but what the other app did is still taken in.
        fs::write(dir.path().join("a.md"), b"again\n").unwrap();
        let stale = writer.write(&path, b"late\n", Some(&v1), &human());
        assert!(matches!(stale, Err(VaultError::StaleRev { .. })));
        assert_eq!(writer.history(&path).unwrap().len(), 3);
    }

    #[test]
    fn an_unknown_note_is_only_noted() {
        let (dir, mut writer) = setup();
        fs::write(dir.path().join("new.md"), b"# New\n").unwrap();
        writer.adopt_external(&[note("new.md")], "me").unwrap();
        assert!(writer.history(&note("new.md")).unwrap().is_empty());
        assert_eq!(
            writer.heads().unwrap().get("new.md"),
            Some(&RevHash::of(b"# New\n"))
        );
    }

    #[test]
    fn an_outside_delete_goes_to_the_bin_and_leaves_it_if_the_page_comes_back() {
        let (dir, mut writer) = setup();
        let path = note("plan.md");
        let rev = writer
            .write(&path, b"---\ntitle: The plan\n---\nBody\n", None, &human())
            .unwrap();
        fs::remove_file(dir.path().join("plan.md")).unwrap();

        writer
            .adopt_external(std::slice::from_ref(&path), "me")
            .unwrap();
        assert_eq!(kinds(&writer, &path), vec![ActorKind::Outside]);
        assert_eq!(writer.history(&path).unwrap()[0].replaced_by, None);
        let bin = writer.bin().unwrap();
        assert_eq!(bin[0].pages[0].title, "The plan");
        assert_eq!(bin[0].pages[0].hash, rev);
        assert!(writer.heads().unwrap().is_empty());

        // `git checkout` brings it back as it was.
        fs::write(
            dir.path().join("plan.md"),
            b"---\ntitle: The plan\n---\nBody\n",
        )
        .unwrap();
        writer.adopt_external(&[path], "me").unwrap();
        assert!(writer.bin().unwrap().is_empty());
    }

    #[test]
    fn an_outside_move_is_a_delete_without_a_bin_entry() {
        let (dir, mut writer) = setup();
        writer
            .write(&note("a.md"), b"text\n", None, &human())
            .unwrap();
        fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();

        writer
            .adopt_external(&[note("a.md"), note("b.md")], "me")
            .unwrap();
        assert!(writer.bin().unwrap().is_empty());
        assert_eq!(kinds(&writer, &note("a.md")), vec![ActorKind::Outside]);
        assert!(writer.heads().unwrap().contains_key("b.md"));
    }

    #[test]
    fn a_move_taken_in_over_two_passes_leaves_nothing_in_the_bin() {
        for new_first in [true, false] {
            let (dir, mut writer) = setup();
            writer
                .write(&note("a.md"), b"text\n", None, &human())
                .unwrap();
            fs::create_dir(dir.path().join("archive")).unwrap();
            fs::rename(dir.path().join("a.md"), dir.path().join("archive/a.md")).unwrap();
            let (first, second) = if new_first {
                (note("archive/a.md"), note("a.md"))
            } else {
                (note("a.md"), note("archive/a.md"))
            };
            writer.adopt_external(&[first], "me").unwrap();
            writer.adopt_external(&[second], "me").unwrap();
            assert!(writer.bin().unwrap().is_empty(), "new first: {new_first}");
        }
    }

    #[test]
    fn a_line_ending_change_leaves_no_unused_copy_behind() {
        let (dir, mut writer) = setup();
        let lf = writer
            .write(&note("a.md"), b"text\n", None, &human())
            .unwrap();
        fs::write(dir.path().join("a.md"), b"text\r\n").unwrap();
        writer.adopt_external(&[note("a.md")], "me").unwrap();
        assert!(writer.history_version(&lf).is_err());
        assert!(history_is_empty(dir.path(), &writer));
    }

    #[test]
    fn a_name_kept_decomposed_on_disk_is_the_same_note() {
        let (dir, mut writer) = setup();
        // "Réunions" as macOS Finder may store it: e + combining acute accent.
        let folder = dir.path().join("Re\u{301}unions");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("weekly.md"), b"v1\n").unwrap();
        let path = note("R\u{e9}unions/weekly.md");
        let paths = std::slice::from_ref(&path);
        writer.adopt_external(paths, "me").unwrap();
        let v1 = RevHash::of(b"v1\n");
        assert_eq!(writer.heads().unwrap().get(path.as_str()), Some(&v1));

        fs::write(folder.join("weekly.md"), b"v2\n").unwrap();
        writer.adopt_external(paths, "me").unwrap();
        assert!(writer.bin().unwrap().is_empty());
        assert_eq!(kinds(&writer, &path), vec![ActorKind::Outside]);
    }

    #[test]
    fn an_unreadable_note_is_reported_and_the_rest_taken_in() {
        let (dir, mut writer) = setup();
        writer.write(&note("a.md"), b"a\n", None, &human()).unwrap();
        fs::write(dir.path().join("a.md"), b"changed\n").unwrap();
        // A folder where a note was expected cannot be read as one.
        fs::create_dir(dir.path().join("b.md")).unwrap();

        let failed = writer
            .adopt_external(&[note("b.md"), note("a.md")], "me")
            .unwrap();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0.as_str(), "b.md");
        assert_eq!(kinds(&writer, &note("a.md")), vec![ActorKind::Outside]);
    }
}
