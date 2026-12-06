use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fd_lock::RwLock;
use unicode_normalization::UnicodeNormalization;

use crate::actor::{Actor, ActorKind};
use crate::atomic_fs::{check_free, clear_dir, stage, write_atomic};
use crate::envelope::Envelope;
use crate::error::{Result, VaultError};
use crate::extract::NoteFacts;
use crate::hash::RevHash;
use crate::journal::Step;
use crate::path::{VaultPath, fold};
use crate::policy::{AgentOp, authorize_change};
use crate::schema::check_frontmatter;
use crate::state_db::{Archived, BinChange, BinEntry, Binned, Head, HistoryEntry, StateDb};

use crate::folder::CORTEX_DIR;
use crate::format::{is_newer, record_format};
const HISTORY_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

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

// The only code that mutates a vault root (docs/03 §2). `&mut self` serializes
// writes in-process; the advisory lock excludes other processes.
pub struct VaultWriter {
    lock: RwLock<File>,
    store: Store,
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
        let mut writer = Self {
            lock: RwLock::new(lock_file),
            store: Store {
                staging: cortex.join("staging"),
                state: StateDb::open(&cortex.join("state.db"))?,
                root,
                history_dir,
            },
        };
        {
            let _guard = writer.lock.write()?;
            record_format(&writer.store.root)?;
            writer.store.recover()?;
            writer.store.prune_history()?;
        }
        Ok(writer)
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
        debug_assert!(actor.kind != ActorKind::Outside);
        let _guard = self.lock.write()?;
        // What another app did to these notes first is history of its own, not the actor's.
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        if let Some((_, error)) = self.store.adopt(&paths, &actor.user)?.into_iter().next() {
            return Err(error);
        }
        let (results, prepared) = self.store.prepare(changes, bin, actor)?;
        if let Some(prepared) = prepared {
            self.store.apply(&prepared)?;
        }
        Ok(results)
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

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        self.store.state.history(path)
    }

    pub fn history_version(&self, hash: &RevHash) -> Result<Vec<u8>> {
        let blob = self.store.history_dir.join(hash.as_str());
        read_existing(&blob)?.ok_or_else(|| VaultError::NotFound(format!("history version {hash}")))
    }
}

// Vault files and state; every method assumes the caller holds the write lock.
struct Store {
    root: PathBuf,
    staging: PathBuf,
    history_dir: PathBuf,
    state: StateDb,
}

// A validated change; nothing has touched disk yet.
struct Planned {
    path: VaultPath,
    // `None` deletes.
    new_bytes: Option<Vec<u8>>,
    replaced: Option<Vec<u8>>,
}

// Disk effects of an op before its commit point, undone if the op fails.
#[derive(Default)]
struct Staged {
    steps: Vec<Step>,
    archived: Vec<Archived>,
    heads: Vec<Head>,
    created_blobs: Vec<PathBuf>,
}

// A journaled op whose steps are not yet applied.
struct Prepared {
    op_id: i64,
    steps: Vec<Step>,
}

impl Store {
    // Validates everything, then stages and archives, then commits the journal.
    fn prepare(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        actor: &Actor,
    ) -> Result<(Vec<Option<RevHash>>, Option<Prepared>)> {
        let (planned, results) = self.plan(changes, actor)?;
        let mut staged = Staged::default();
        let begun = self
            .stage(planned, &mut staged)
            .and_then(|()| self.begin(&staged, bin, actor));
        match begun {
            Ok(op_id) => {
                let prepared = op_id.map(|op_id| Prepared {
                    op_id,
                    steps: staged.steps,
                });
                Ok((results, prepared))
            }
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
                    results.push(Some(RevHash::of(&bytes)));
                    if current.as_deref() != Some(bytes.as_slice()) {
                        planned.push(Planned {
                            path,
                            new_bytes: Some(bytes),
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
                        replaced: Some(current),
                    });
                }
            }
        }
        Ok((planned, results))
    }

    // Writes staged files and history blobs, recording each in `staged` for undo.
    fn stage(&self, planned: Vec<Planned>, staged: &mut Staged) -> Result<()> {
        for change in planned {
            if let Some(replaced) = &change.replaced {
                // Past the commit point a held file would leave the op half-applied.
                check_free(&change.path.to_fs_path(&self.root))?;
                let replaced_by = change.new_bytes.as_deref().map(RevHash::of);
                let archived = self.archive(&change.path, replaced, replaced_by, staged)?;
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
        }
        Ok(())
    }

    // Nothing to do on disk is no op, so a Bin change needs file changes to ride on.
    fn begin(&mut self, staged: &Staged, bin: &BinChange, actor: &Actor) -> Result<Option<i64>> {
        if staged.steps.is_empty() {
            return Ok(None);
        }
        let steps = serde_json::to_string(&staged.steps).map_err(io::Error::other)?;
        let op_id =
            self.state
                .begin_op(&steps, &staged.archived, &staged.heads, bin, now(), actor)?;
        Ok(Some(op_id))
    }

    fn apply(&mut self, prepared: &Prepared) -> Result<()> {
        for step in &prepared.steps {
            step.apply(&self.root)?;
        }
        self.state.finish_op(prepared.op_id)
    }

    // Finishes ops interrupted by a crash, then drops temp files of uncommitted ones.
    fn recover(&mut self) -> Result<()> {
        for (op_id, steps) in self.state.pending_ops()? {
            let steps: Vec<Step> = serde_json::from_str(&steps)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            self.apply(&Prepared { op_id, steps })?;
        }
        clear_dir(&self.staging)?;
        Ok(())
    }

    fn prune_history(&mut self) -> Result<()> {
        for hash in self.state.prune_history(now() - HISTORY_RETENTION_SECS)? {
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
            let Some((bytes, file)) = self.read_exact(path, &mut listings)? else {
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

    // The note's bytes and file, if a file by exactly that name is there: on a
    // case-insensitive filesystem a lookup of `Plan.md` would also find `plan.md`. Names
    // compare in NFC, as macOS may keep them decomposed. `listings` keeps each folder's
    // listing for the rest of one adopt.
    fn read_exact(
        &self,
        path: &VaultPath,
        listings: &mut Listings,
    ) -> Result<Option<(Vec<u8>, PathBuf)>> {
        let mut dir = self.root.clone();
        for segment in path.segments() {
            if !listings.contains_key(&dir) {
                let listed = list_nfc(&dir)?;
                listings.insert(dir.clone(), listed);
            }
            let Some((name, is_link)) =
                listings[&dir].as_ref().and_then(|names| names.get(segment))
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
        for step in &staged.steps {
            if let Step::Publish { temp, .. } = step {
                let _ = fs::remove_file(self.root.join(temp));
            }
        }
        for blob in &staged.created_blobs {
            let _ = fs::remove_file(blob);
        }
    }

    fn relative(&self, path: &Path) -> Result<String> {
        let relative = path.strip_prefix(&self.root).map_err(io::Error::other)?;
        Ok(relative.to_string_lossy().into_owned())
    }
}

// A vault file and its hash. Lock-free: files are only ever replaced atomically.
pub(crate) fn read_file(root: &Path, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
    let target = resolve(root, path)?;
    let bytes = read_existing(&target)?.ok_or_else(|| not_found(path))?;
    let hash = RevHash::of(&bytes);
    Ok((bytes, hash))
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
// symlink; `None` for a folder that is not there.
type Listings = HashMap<PathBuf, Option<HashMap<String, (std::ffi::OsString, bool)>>>;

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
        let is_link = entry.file_type()?.is_symlink();
        names.insert(name.to_string_lossy().nfc().collect(), (name, is_link));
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
    use crate::actor::ActorKind;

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
            .prepare(changes, &BinChange::None, &human())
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
            .prepare(changes, &BinChange::None, &human())
            .unwrap();
        let prepared = prepared.unwrap();
        prepared.steps[0].apply(&writer.store.root).unwrap();
        prepared.steps[1].apply(&writer.store.root).unwrap();
        drop(writer);

        let writer = VaultWriter::open(dir.path()).unwrap();
        assert_moved(&writer);
        assert!(writer.store.state.pending_ops().unwrap().is_empty());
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

    // A read-only note fails as a storage error, not in use, also before the commit point.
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
        assert!(
            matches!(result, Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::PermissionDenied)
        );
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
