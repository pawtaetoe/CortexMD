use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::Result;
use crate::extract::NoteFacts;
use crate::hash::RevHash;
use crate::index_db::{FileStamp, IndexDb, SearchHit};
use crate::path::VaultPath;

const CORTEX_DIR: &str = ".cortex";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub indexed: usize,
    pub removed: usize,
}

// Keeps `index.db` in step with the notes on disk for one vault root.
pub struct Indexer {
    root: PathBuf,
    db: IndexDb,
}

impl Indexer {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        let cortex = root.join(CORTEX_DIR);
        fs::create_dir_all(&cortex)?;
        let db = IndexDb::open(&cortex.join("index.db"))?;
        Ok(Self { root, db })
    }

    // Startup scan: reindexes changed notes and drops vanished ones.
    pub fn scan(&mut self) -> Result<ScanReport> {
        let stamps = self.db.stamps()?;
        let mut seen = HashSet::new();
        let mut report = ScanReport::default();
        for (path, file) in note_files(&self.root, &self.root)? {
            let meta = fs::metadata(&file)?;
            let (mtime, size) = (mtime_nanos(&meta)?, meta.len() as i64);
            let unchanged = stamps
                .get(path.as_str())
                .is_some_and(|stamp| stamp.mtime == mtime && stamp.size == size);
            if !unchanged && self.index(&path, &file)? {
                report.indexed += 1;
            }
            seen.insert(path.as_str().to_owned());
        }
        for path in stamps.keys().filter(|path| !seen.contains(*path)) {
            self.db.remove(path)?;
            report.removed += 1;
        }
        Ok(report)
    }

    // Brings one note up to date after a commit or a watcher event.
    pub fn refresh(&mut self, path: &VaultPath) -> Result<()> {
        if !path.is_note() {
            return Ok(());
        }
        let file = path.to_fs_path(&self.root);
        if !self.index(path, &file)? {
            self.db.remove(path.as_str())?;
        }
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.db.search(query, limit)
    }

    pub fn backlinks(&self, path: &VaultPath) -> Result<Vec<String>> {
        self.db.backlinks(path)
    }

    // Returns false when the file no longer exists.
    fn index(&mut self, path: &VaultPath, file: &Path) -> Result<bool> {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let meta = fs::metadata(file)?;
        let stamp = FileStamp {
            rev_hash: RevHash::of(&bytes),
            mtime: mtime_nanos(&meta)?,
            size: bytes.len() as i64,
        };
        let text = String::from_utf8_lossy(&bytes);
        self.db
            .upsert(path, &NoteFacts::extract(path, &text), &stamp)?;
        Ok(true)
    }
}

// Every `.md` note under `start` (inside `root`), skipping hidden folders, symlinks, and invalid names.
pub(crate) fn note_files(root: &Path, start: &Path) -> Result<Vec<(VaultPath, PathBuf)>> {
    let mut found = Vec::new();
    let mut pending = vec![start.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            let hidden = name.to_string_lossy().starts_with('.');
            if hidden || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                pending.push(entry.path());
            } else if let Some(path) = vault_path(root, &entry.path()) {
                found.push((path, entry.path()));
            }
        }
    }
    Ok(found)
}

fn vault_path(root: &Path, file: &Path) -> Option<VaultPath> {
    let relative = file.strip_prefix(root).ok()?;
    let segments: Option<Vec<&str>> = relative.iter().map(|part| part.to_str()).collect();
    let path = VaultPath::parse(&segments?.join("/")).ok()?;
    path.is_note().then_some(path)
}

fn mtime_nanos(meta: &fs::Metadata) -> Result<i64> {
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(modified.as_nanos() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, text: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn scan_indexes_changes_only_and_drops_deleted_notes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "projects/a.md", "Alpha [[projects/b]]\n");
        write(root, "projects/b.md", "Beta\n");
        write(root, ".hidden/c.md", "Hidden\n");
        write(root, "notes/readme.txt", "Not a note\n");
        let mut indexer = Indexer::open(root).unwrap();

        let first = indexer.scan().unwrap();
        assert_eq!(
            first,
            ScanReport {
                indexed: 2,
                removed: 0
            }
        );
        assert_eq!(indexer.scan().unwrap(), ScanReport::default());

        fs::remove_file(root.join("projects/a.md")).unwrap();
        assert_eq!(
            indexer.scan().unwrap(),
            ScanReport {
                indexed: 0,
                removed: 1
            }
        );
        assert!(indexer.search("alpha", 5).unwrap().is_empty());
        assert!(indexer.search("hidden", 5).unwrap().is_empty());
    }

    #[test]
    fn refresh_follows_writes_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut indexer = Indexer::open(root).unwrap();
        let path = VaultPath::parse("projects/a.md").unwrap();

        write(root, "projects/a.md", "See [[projects/b]]\n");
        indexer.refresh(&path).unwrap();
        let target = VaultPath::parse("projects/b.md").unwrap();
        assert_eq!(indexer.backlinks(&target).unwrap(), vec!["projects/a.md"]);

        fs::remove_file(root.join("projects/a.md")).unwrap();
        indexer.refresh(&path).unwrap();
        assert!(indexer.backlinks(&target).unwrap().is_empty());
    }
}
