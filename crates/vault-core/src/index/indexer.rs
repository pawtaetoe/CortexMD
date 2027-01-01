use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::Result;
use crate::index::extract::NoteFacts;
use crate::index::index_db::{
    CalendarEvent, CalendarPage, CalendarTask, FileStamp, FolderNote, IndexDb, LinkingNote,
    ListedTask, NoteListing, NotePreview, SearchFilter, SearchHit, TaskQuery,
};
use crate::notes::gh_ref::{IssueRef, RepoName};
use crate::notes::path::{ATTACHMENTS_DIR, ATTACHMENTS_PREFIX, VaultPath, fold, is_miscased_note};
use crate::store::hash::RevHash;

use crate::notes::folder::{CORTEX_DIR, INDEX_FILE};

// Notes a scan found changed, by path.
// - `embeds`: attachments those notes embedded before the scan, whose titles may follow
//   an embed that is now gone.
// - `non_portable`: whether a page's name needs `Vault::rename_non_portable`.
// - `miscased`: files left out as they end in `.MD` or another case of `.md`, sorted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub indexed: Vec<String>,
    pub removed: Vec<String>,
    pub embeds: Vec<String>,
    pub non_portable: bool,
    pub miscased: Vec<String>,
}

// The notes and pages' views files under a folder, whether any page there has a name
// that isn't portable or differs from another page's or folder's only in case, and the
// files left out as they end in `.MD` or another case of `.md` (paths from the root).
pub(crate) struct NoteFiles {
    pub notes: Vec<(VaultPath, PathBuf)>,
    pub views: Vec<VaultPath>,
    pub non_portable: bool,
    pub miscased: Vec<String>,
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
        Self::open_at(&root, &cortex.join(INDEX_FILE))
    }

    // Indexes the notes under the canonical `root` into `index`, wherever it is.
    pub(crate) fn open_at(root: &Path, index: &Path) -> Result<Self> {
        let db = IndexDb::open(index)?;
        Ok(Self {
            root: root.to_path_buf(),
            db,
        })
    }

    // Startup scan: reindexes changed notes and drops vanished ones.
    pub fn scan(&mut self) -> Result<ScanReport> {
        let stamps = self.db.stamps()?;
        let mut seen = HashSet::new();
        let files = note_files(&self.root, &self.root)?;
        let mut report = ScanReport {
            non_portable: files.non_portable,
            miscased: files.miscased,
            ..ScanReport::default()
        };
        for (path, file) in files.notes {
            // A file deleted since the listing counts as vanished, like any other.
            let Some(meta) = existing(fs::metadata(&file))? else {
                continue;
            };
            let (mtime, size) = (mtime_nanos(&meta)?, meta.len() as i64);
            let unchanged = stamps
                .get(path.as_str())
                .is_some_and(|stamp| stamp.mtime == mtime && stamp.size == size);
            if unchanged {
                seen.insert(path.as_str().to_owned());
                continue;
            }
            let embedded = self.db.embeds_of(path.as_str())?;
            if self.index(&path, &file)? {
                report.embeds.extend(embedded);
                report.indexed.push(path.as_str().to_owned());
                seen.insert(path.as_str().to_owned());
            }
        }
        let vanished = stamps
            .keys()
            .filter(|path| !path.starts_with(ATTACHMENTS_PREFIX) && !seen.contains(*path));
        for path in vanished {
            report.embeds.extend(self.db.embeds_of(path)?);
            self.db.remove(path)?;
            report.removed.push(path.clone());
        }
        report.removed.sort();
        Ok(report)
    }

    // Attachments on disk, for the worker to check; vanished ones are unindexed.
    pub(crate) fn attachment_paths(&mut self) -> Result<Vec<VaultPath>> {
        let paths = attachment_files(&self.root)?;
        let seen: HashSet<&str> = paths.iter().map(VaultPath::as_str).collect();
        let vanished: Vec<String> = self
            .db
            .stamps()?
            .into_keys()
            .filter(|path| path.starts_with(ATTACHMENTS_PREFIX) && !seen.contains(path.as_str()))
            .collect();
        for path in vanished {
            self.db.remove(&path)?;
        }
        Ok(paths)
    }

    // Each indexed note's hash, by path; attachments excluded.
    pub(crate) fn note_revs(&self) -> Result<HashMap<String, RevHash>> {
        Ok(self
            .db
            .stamps()?
            .into_iter()
            .filter(|(path, _)| !path.starts_with(ATTACHMENTS_PREFIX))
            .map(|(path, stamp)| (path, stamp.rev_hash))
            .collect())
    }

    // Attachments the indexed note embeds.
    pub(crate) fn embedded_attachments(&self, note: &VaultPath) -> Result<Vec<VaultPath>> {
        let paths = self.db.embeds_of(note.as_str())?;
        Ok(paths
            .iter()
            .filter_map(|path| VaultPath::parse(path).ok())
            .collect())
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

    // Drops a note from the index without reading its file, for one renamed in case only:
    // a case-insensitive filesystem would still read the new file at the old path.
    pub(crate) fn forget(&mut self, path: &VaultPath) -> Result<()> {
        self.db.remove(path.as_str())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.db.search(query, limit)
    }

    pub fn search_filtered(
        &self,
        query: &str,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        self.db.search_filtered(query, filter, limit)
    }

    pub(crate) fn attachment_text(&self, path: &VaultPath) -> Result<Option<(String, RevHash)>> {
        self.db.attachment_text(path.as_str())
    }

    pub fn backlinks(&self, path: &VaultPath) -> Result<Vec<String>> {
        self.db.backlinks(path)
    }

    pub(crate) fn backlinks_under(&self, slug: &str) -> Result<Vec<String>> {
        self.db.backlinks_under(slug)
    }

    pub fn linking_notes(&self, path: &VaultPath) -> Result<Vec<LinkingNote>> {
        self.db.linking_notes(path)
    }

    pub fn notes(&self) -> Result<Vec<NoteListing>> {
        self.db.notes()
    }

    pub(crate) fn mention_candidates(
        &self,
        name: &str,
        exclude: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<(LinkingNote, RevHash)>> {
        self.db.mention_candidates(name, exclude, offset, limit)
    }

    pub(crate) fn shares_title(&self, path: &str, title: &str) -> Result<bool> {
        self.db.shares_title(path, title)
    }

    pub(crate) fn gh_refs_in(&self, path: &VaultPath) -> Result<Vec<IssueRef>> {
        self.db.gh_refs_in(path.as_str())
    }

    pub(crate) fn gh_repos(&self) -> Result<Vec<RepoName>> {
        self.db.gh_repos()
    }

    pub(crate) fn notes_referencing(&self, issue: &IssueRef) -> Result<Vec<String>> {
        self.db.notes_referencing(issue)
    }

    pub(crate) fn notes_linking_space(&self, space: &str) -> Result<Vec<String>> {
        self.db.notes_linking_space(space)
    }

    pub fn linked_notes(&self, path: &VaultPath) -> Result<Vec<NoteListing>> {
        self.db.linked_notes(path)
    }

    pub fn note_paths_under(&self, folder: &str) -> Result<Vec<String>> {
        self.db.note_paths_under(folder)
    }

    pub fn folder_notes(&self, folder: &str, limit: usize) -> Result<Vec<FolderNote>> {
        self.db.folder_notes(folder, limit)
    }

    pub(crate) fn folder_previews(&self, folder: &str) -> Result<HashMap<String, NotePreview>> {
        self.db.folder_previews(folder)
    }

    pub(crate) fn note_listing(&self, path: &str) -> Result<Option<NoteListing>> {
        self.db.note_listing(path)
    }

    pub fn events_between(&self, from: &str, to: &str) -> Result<Vec<CalendarEvent>> {
        self.db.events_between(from, to)
    }

    pub fn calendars(&self) -> Result<Vec<CalendarPage>> {
        self.db.calendars()
    }

    pub fn tasks_between(&self, from: &str, to: &str) -> Result<Vec<CalendarTask>> {
        self.db.tasks_between(from, to)
    }

    pub fn overdue_tasks(&self, day: &str) -> Result<Vec<CalendarTask>> {
        self.db.overdue_tasks(day)
    }

    pub fn tasks(&self, query: &TaskQuery) -> Result<Vec<ListedTask>> {
        self.db.tasks(query)
    }

    pub fn embedding_note(&self, attachment: &str) -> Result<Option<(String, String)>> {
        self.db.embedding_note(attachment)
    }

    pub(crate) fn pages_with_id(&self, id: &str) -> Result<Vec<String>> {
        self.db.pages_with_id(id)
    }

    pub(crate) fn notes_with_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        self.db.notes_with_prefix(prefix)
    }

    pub(crate) fn embeds_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        self.db.embeds_with_prefix(prefix)
    }

    // Returns false when the file no longer exists.
    fn index(&mut self, path: &VaultPath, file: &Path) -> Result<bool> {
        // Stat before reading: a write in between leaves a stamp that no longer matches,
        // so the next scan reads the file again instead of trusting stale text.
        let Some(meta) = existing(fs::metadata(file))? else {
            return Ok(false);
        };
        let Some(bytes) = existing(fs::read(file))? else {
            return Ok(false);
        };
        let stamp = FileStamp {
            rev_hash: RevHash::of(&bytes),
            mtime: mtime_nanos(&meta)?,
            size: meta.len() as i64,
        };
        let text = String::from_utf8_lossy(&bytes);
        self.db
            .upsert(path, &NoteFacts::extract(path, &text), &stamp)?;
        Ok(true)
    }
}

// The value, or None for a file that is gone.
fn existing<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

// Every `.md` note and `.views.yaml` file under `start` (inside `root`), skipping hidden
// folders, symlinks, and invalid names.
pub(crate) fn note_files(root: &Path, start: &Path) -> Result<NoteFiles> {
    let mut found = Vec::new();
    let mut views = Vec::new();
    let mut non_portable = false;
    let mut miscased = Vec::new();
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
                continue;
            }
            match vault_path(root, &entry.path()) {
                Some((path, _)) if path.is_views() => views.push(path),
                Some((path, exact)) => {
                    non_portable |= !exact;
                    found.push((path, entry.path()));
                }
                None if is_miscased_note(&name.to_string_lossy()) => {
                    let file = entry.path();
                    let relative = file.strip_prefix(root).unwrap_or(&file);
                    let parts: Vec<_> = relative.iter().map(OsStr::to_string_lossy).collect();
                    miscased.push(parts.join("/"));
                }
                None => non_portable |= Path::new(&name).extension() == Some(OsStr::new("md")),
            }
        }
    }
    non_portable |= has_case_twins(&found);
    miscased.sort();
    Ok(NoteFiles {
        notes: found,
        views,
        non_portable,
        miscased,
    })
}

// Whether two pages, or a page and a folder, differ only in case (`Idea.md` and
// `idea.md`, `Notes.md` and `notes/x.md`).
fn has_case_twins(notes: &[(VaultPath, PathBuf)]) -> bool {
    let mut spelled: HashMap<String, &str> = HashMap::new();
    notes.iter().any(|(path, _)| {
        let slug = path.as_str().strip_suffix(".md").unwrap_or(path.as_str());
        let prefixes = slug.match_indices('/').map(|(at, _)| &slug[..at]);
        prefixes
            .chain([slug])
            .any(|prefix| *spelled.entry(fold(prefix)).or_insert(prefix) != prefix)
    })
}

// Every note, views file and attachment on disk, as sync sees the vault.
pub(crate) fn vault_files(root: &Path) -> Result<Vec<VaultPath>> {
    let found = note_files(root, root)?;
    let mut files: Vec<VaultPath> = found.notes.into_iter().map(|(path, _)| path).collect();
    files.extend(found.views);
    files.extend(attachment_files(root)?);
    Ok(files)
}

// Regular files directly inside `.attachments/` with valid names.
fn attachment_files(root: &Path) -> Result<Vec<VaultPath>> {
    let entries = match fs::read_dir(root.join(ATTACHMENTS_DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Ok(path) = VaultPath::parse(&format!("{ATTACHMENTS_PREFIX}{name}")) {
            found.push(path);
        }
    }
    Ok(found)
}

pub(crate) fn mtime_nanos(meta: &fs::Metadata) -> Result<i64> {
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(modified.as_nanos() as i64)
}

// The note's or views file's path, and whether it is spelled that way on disk (not only once
// in NFC).
fn vault_path(root: &Path, file: &Path) -> Option<(VaultPath, bool)> {
    let relative = file.strip_prefix(root).ok()?;
    let segments: Option<Vec<&str>> = relative.iter().map(|part| part.to_str()).collect();
    let raw = segments?.join("/");
    let path = VaultPath::parse(&raw).ok()?;
    let exact = path.as_str() == raw;
    (!path.is_attachment()).then_some((path, exact))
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

        let mut first = indexer.scan().unwrap();
        first.indexed.sort();
        assert_eq!(first.indexed, vec!["projects/a.md", "projects/b.md"]);
        assert!(first.removed.is_empty());
        assert_eq!(indexer.scan().unwrap(), ScanReport::default());

        fs::remove_file(root.join("projects/a.md")).unwrap();
        assert_eq!(
            indexer.scan().unwrap(),
            ScanReport {
                indexed: Vec::new(),
                removed: vec!["projects/a.md".to_owned()],
                embeds: Vec::new(),
                non_portable: false,
                miscased: Vec::new(),
            }
        );
        assert!(indexer.search("alpha", 5).unwrap().is_empty());
        assert!(indexer.search("hidden", 5).unwrap().is_empty());
    }

    #[test]
    fn scan_says_whether_a_page_needs_a_portable_name() {
        let non_portable = |files: &[&str]| {
            let dir = tempfile::tempdir().unwrap();
            for file in files {
                write(dir.path(), file, "Text\n");
            }
            note_files(dir.path(), dir.path()).unwrap().non_portable
        };
        assert!(!non_portable(&["Idea.md", "Idea/child.md", "Notes/x.md"]));
        // Windows can't hold these names; Linux alone holds names alike but for case.
        #[cfg(unix)]
        {
            assert!(!non_portable(&["a:b.txt", "Junk:/n.txt", ".hidden/a:b.md"]));
            assert!(non_portable(&["Plan: Q3.md"]));
            assert!(non_portable(&["Archive|old/x.md"]));
        }
        #[cfg(target_os = "linux")]
        {
            assert!(non_portable(&["cafe\u{301}.md"]));
            assert!(non_portable(&["Idea.md", "idea.md"]));
            assert!(non_portable(&["Notes.md", "notes/x.md"]));
            assert!(non_portable(&["Work/a.md", "work/b.md"]));
        }
    }

    #[test]
    fn attachment_paths_lists_attachment_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, ".attachments/aaaaaaaaaaaa.pdf", "%PDF-1.7\n");
        write(root, ".attachments/nested/bbbbbbbbbbbb.pdf", "%PDF-1.7\n");
        write(root, "projects/a.md", "Alpha\n");
        let mut indexer = Indexer::open(root).unwrap();
        indexer.scan().unwrap();

        let expected = VaultPath::parse(".attachments/aaaaaaaaaaaa.pdf").unwrap();
        assert_eq!(indexer.attachment_paths().unwrap(), vec![expected.clone()]);

        // An indexed attachment survives the note scan; once gone, its row goes too.
        let file = expected.to_fs_path(root);
        let meta = fs::metadata(&file).unwrap();
        let stamp = FileStamp {
            rev_hash: RevHash::of(&fs::read(&file).unwrap()),
            mtime: mtime_nanos(&meta).unwrap(),
            size: meta.len() as i64,
        };
        let facts = NoteFacts::extract(&expected, "");
        indexer.db.upsert(&expected, &facts, &stamp).unwrap();
        assert_eq!(indexer.scan().unwrap(), ScanReport::default());
        assert!(indexer.db.stamp(expected.as_str()).unwrap().is_some());

        fs::remove_file(&file).unwrap();
        assert!(indexer.attachment_paths().unwrap().is_empty());
        assert!(indexer.db.stamp(expected.as_str()).unwrap().is_none());
    }

    #[test]
    fn a_task_keeps_its_date_when_a_later_mark_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "todo.md",
            "- [ ] Pay rent 📅 2026-12-10 (see 📅 notes)\n",
        );
        let mut indexer = Indexer::open(root).unwrap();
        indexer.scan().unwrap();

        let tasks = indexer.tasks_between("2026-12-10", "2026-12-10").unwrap();
        let found: Vec<_> = tasks
            .iter()
            .map(|t| (t.path.as_str(), t.task.text.as_str(), t.task.date.as_str()))
            .collect();
        assert_eq!(
            found,
            vec![("todo.md", "Pay rent (see 📅 notes)", "2026-12-10")]
        );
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
