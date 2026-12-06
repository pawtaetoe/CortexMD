use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fd_lock::RwLock;

use crate::actor::Actor;
use crate::atomic_fs::{clear_dir, stage, write_atomic};
use crate::error::{Result, VaultError};
use crate::hash::RevHash;
use crate::journal::Step;
use crate::path::{VaultPath, fold};
use crate::state_db::{Archived, BinChange, BinEntry, HistoryEntry, StateDb};

const CORTEX_DIR: &str = ".cortex";
const HISTORY_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

// One file mutation inside an all-or-nothing commit.
#[derive(Clone, Debug)]
pub enum Change {
    // `expected: None` creates; `Some(rev)` replaces only if the file still hashes to `rev`.
    Write {
        path: VaultPath,
        bytes: Vec<u8>,
        expected: Option<RevHash>,
    },
    Delete {
        path: VaultPath,
        expected: RevHash,
    },
}

impl Change {
    pub(crate) fn path(&self) -> &VaultPath {
        match self {
            Self::Write { path, .. } | Self::Delete { path, .. } => path,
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
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = fs::canonicalize(root)?;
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
            writer.store.recover()?;
            writer.store.prune_history()?;
        }
        Ok(writer)
    }

    // Lock-free: files are only ever replaced atomically.
    pub fn read(&self, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
        let target = resolve(&self.store.root, path)?;
        let bytes = read_existing(&target)?.ok_or_else(|| not_found(path))?;
        let hash = RevHash::of(&bytes);
        Ok((bytes, hash))
    }

    // Whether a create at `path` would pass: nothing there, nor a name differing only in case.
    pub fn is_free(&self, path: &VaultPath) -> Result<bool> {
        match reject_case_conflict(&self.store.root, path) {
            Err(VaultError::AlreadyExists(_)) => Ok(false),
            Err(error) => Err(error),
            Ok(()) => Ok(read_existing(&resolve(&self.store.root, path)?)?.is_none()),
        }
    }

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
        };
        self.commit(vec![change], actor)?
            .into_iter()
            .flatten()
            .next()
            .ok_or_else(|| not_found(path))
    }

    pub fn delete(&mut self, path: &VaultPath, expected: &RevHash, actor: &Actor) -> Result<()> {
        let change = Change::Delete {
            path: path.clone(),
            expected: expected.clone(),
        };
        self.commit(vec![change], actor).map(drop)
    }

    // Applies every change or none. Returns the new hash per change (`None` for deletes).
    pub fn commit(&mut self, changes: Vec<Change>, actor: &Actor) -> Result<Vec<Option<RevHash>>> {
        self.commit_with_bin(changes, &BinChange::None, actor)
    }

    // `commit`, also changing the Bin at its commit point; a batch it adds gets the op's id.
    pub fn commit_with_bin(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        let _guard = self.lock.write()?;
        let (results, prepared) = self.store.prepare(changes, bin, actor)?;
        if let Some(prepared) = prepared {
            self.store.apply(&prepared)?;
        }
        Ok(results)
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
        let (planned, results) = self.plan(changes)?;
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

    // Validation only: reads disk, never writes it.
    fn plan(&self, changes: Vec<Change>) -> Result<(Vec<Planned>, Vec<Option<RevHash>>)> {
        let mut planned = Vec::new();
        let mut results = Vec::new();
        let mut seen = HashSet::new();
        for change in changes {
            let path = change.path().clone();
            if !seen.insert(path.fold_key()) {
                return Err(VaultError::PathInvalid {
                    path: path.as_str().to_owned(),
                    reason: "the same path appears twice in one change",
                });
            }
            let target = resolve(&self.root, &path)?;
            let current = read_existing(&target)?;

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
                let replaced_by = change.new_bytes.as_deref().map(RevHash::of);
                let archived = self.archive(&change.path, replaced, replaced_by, staged)?;
                staged.archived.push(archived);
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
        let op_id = self
            .state
            .begin_op(&steps, &staged.archived, bin, now(), actor)?;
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
        let hash = RevHash::of(bytes);
        let blob = self.history_dir.join(hash.as_str());
        if !blob.exists() {
            write_atomic(&blob, bytes)?;
            staged.created_blobs.push(blob);
        }
        Ok(Archived {
            path: path.clone(),
            hash,
            replaced_by,
        })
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

    fn create(path: &str, bytes: &[u8]) -> Change {
        Change::Write {
            path: note(path),
            bytes: bytes.to_vec(),
            expected: None,
        }
    }

    // A move with a backlink rewrite: create the new path, rewrite a referrer, delete the old.
    fn move_changes(writer: &VaultWriter) -> Vec<Change> {
        let (_, old_rev) = writer.read(&note("a.md")).unwrap();
        let (_, ref_rev) = writer.read(&note("ref.md")).unwrap();
        vec![
            create("moved/a.md", b"A\n"),
            Change::Write {
                path: note("ref.md"),
                bytes: b"[[moved/a]]\n".to_vec(),
                expected: Some(ref_rev),
            },
            Change::Delete {
                path: note("a.md"),
                expected: old_rev,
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
        let v1 = writer.write(&path, b"v1\n", None, &human()).unwrap();
        let v2 = writer.write(&path, b"v2\n", Some(&v1), &agent).unwrap();
        writer.delete(&path, &v2, &human()).unwrap();

        let history = writer.history(&path).unwrap();
        let hashes: Vec<_> = history.iter().map(|entry| &entry.hash).collect();
        assert_eq!(hashes, vec![&v2, &v1]);
        assert_eq!(history[1].actor, ActorKind::Agent);
        assert_eq!(writer.history_version(&v1).unwrap(), b"v1\n");
        assert!(writer.read(&path).is_err());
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
        };
        let result = writer.commit(changes, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        assert!(writer.read(&note("moved/a.md")).is_err());
        assert_eq!(writer.read(&note("ref.md")).unwrap().0, b"[[a]]\n");
        assert!(staging_is_empty(dir.path()));
        assert!(history_is_empty(dir.path()));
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
        assert!(history_is_empty(dir.path()));
        assert!(writer.history(&path).unwrap().is_empty());
    }

    fn history_is_empty(dir: &Path) -> bool {
        fs::read_dir(dir.join(".cortex/history"))
            .unwrap()
            .next()
            .is_none()
    }

    #[test]
    fn same_path_twice_is_rejected() {
        let (_dir, mut writer) = setup();
        let changes = vec![create("a.md", b"1\n"), create("A.md", b"2\n")];
        let result = writer.commit(changes, &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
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
}
