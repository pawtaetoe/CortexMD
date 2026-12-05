use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fd_lock::RwLock;

use crate::actor::Actor;
use crate::atomic_fs::{remove_durable, write_atomic};
use crate::error::{Result, VaultError};
use crate::hash::RevHash;
use crate::path::{VaultPath, fold};
use crate::state_db::{HistoryEntry, StateDb};

const CORTEX_DIR: &str = ".cortex";
const HISTORY_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

// The only code that mutates a vault root (docs/03 §2). `&mut self` serializes
// writes in-process; the advisory lock excludes other processes.
pub struct VaultWriter {
    root: PathBuf,
    history_dir: PathBuf,
    lock: RwLock<File>,
    state: StateDb,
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
            root,
            history_dir,
            lock: RwLock::new(lock_file),
            state: StateDb::open(&cortex.join("state.db"))?,
        };
        writer.prune_history()?;
        Ok(writer)
    }

    // Lock-free: files are only ever replaced atomically.
    pub fn read(&self, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
        let target = resolve(&self.root, path)?;
        let bytes = read_existing(&target)?.ok_or_else(|| not_found(path))?;
        let hash = RevHash::of(&bytes);
        Ok((bytes, hash))
    }

    // `expected: None` creates; `Some(rev)` replaces only if the file still hashes to `rev`.
    pub fn write(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        expected: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<RevHash> {
        let bytes = if path.is_note() {
            normalize_text(bytes)
        } else {
            bytes.to_vec()
        };
        let _guard = self.lock.write()?;
        let target = resolve(&self.root, path)?;
        let current = read_existing(&target)?;

        match (expected, &current) {
            (None, Some(_)) => return Err(VaultError::AlreadyExists(path.as_str().to_owned())),
            (None, None) => reject_case_conflict(&self.root, path)?,
            (Some(_), None) => return Err(not_found(path)),
            (Some(expected), Some(current)) => check_rev(path, expected, current)?,
        }

        let new_hash = RevHash::of(&bytes);
        if let Some(current) = current {
            if current == bytes {
                return Ok(new_hash);
            }
            archive(&self.history_dir, &self.state, path, &current, actor)?;
        }
        write_atomic(&target, &bytes)?;
        Ok(new_hash)
    }

    pub fn delete(&mut self, path: &VaultPath, expected: &RevHash, actor: &Actor) -> Result<()> {
        let _guard = self.lock.write()?;
        let target = resolve(&self.root, path)?;
        let current = read_existing(&target)?.ok_or_else(|| not_found(path))?;
        check_rev(path, expected, &current)?;
        archive(&self.history_dir, &self.state, path, &current, actor)?;
        remove_durable(&target)?;
        Ok(())
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        self.state.history(path)
    }

    pub fn history_version(&self, hash: &RevHash) -> Result<Vec<u8>> {
        let blob = self.history_dir.join(hash.as_str());
        read_existing(&blob)?.ok_or_else(|| VaultError::NotFound(format!("history version {hash}")))
    }

    fn prune_history(&mut self) -> Result<()> {
        let _guard = self.lock.write()?;
        for hash in self.state.prune_history(now() - HISTORY_RETENTION_SECS)? {
            match fs::remove_file(self.history_dir.join(hash.as_str())) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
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
fn reject_case_conflict(root: &Path, path: &VaultPath) -> Result<()> {
    let mut dir = root.to_path_buf();
    for segment in path.segments() {
        let exact = dir.join(segment);
        if fs::symlink_metadata(&exact).is_ok() {
            dir = exact;
            continue;
        }
        let wanted = fold(segment);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            if fold(&entry?.file_name().to_string_lossy()) == wanted {
                return Err(VaultError::AlreadyExists(path.as_str().to_owned()));
            }
        }
        return Ok(());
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

// Keeps the replaced bytes restorable for the retention window.
fn archive(
    history_dir: &Path,
    state: &StateDb,
    path: &VaultPath,
    bytes: &[u8],
    actor: &Actor,
) -> Result<()> {
    let hash = RevHash::of(bytes);
    let blob = history_dir.join(hash.as_str());
    if !blob.exists() {
        write_atomic(&blob, bytes)?;
    }
    state.record_history(path, &hash, now(), actor)
}

fn read_existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

// Notes are stored as UTF-8 with LF line endings and no BOM.
fn normalize_text(bytes: &[u8]) -> Vec<u8> {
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
        assert!(matches!(
            writer.write(&path, b"x", Some(&rev), &human()),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            writer.delete(&path, &rev, &human()),
            Err(VaultError::NotFound(_))
        ));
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
}
