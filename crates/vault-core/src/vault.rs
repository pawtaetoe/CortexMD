use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_norway::{Mapping, Value};
use unicode_normalization::UnicodeNormalization;

use crate::attachments::attachment::{FileKind, ID_LEN, MAX_ATTACHMENT_BYTES, embed_line};
use crate::attachments::text_extractor::TextExtractor;
use crate::error::{Result, VaultError};
use crate::index::attachment_index::AttachmentIndexer;
use crate::index::code::code_free_lines;
use crate::index::index_db::{
    CalendarEvent, CalendarPage, CalendarTask, ListedTask, NoteListing, SearchFilter, SearchHit,
    TaskQuery,
};
use crate::index::indexer::{Indexer, note_files};
use crate::index::links::{link_snippet, rewrite_links};
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::calendar::is_date;
use crate::notes::diff::{DiffLine, line_diff};
use crate::notes::envelope::{
    Envelope, edit_frontmatter, keep_page_id, page_id, with_frontmatter, without_page_id,
};
use crate::notes::folder::{CORTEX_DIR, INDEX_FILE};
use crate::notes::format::is_newer;
use crate::notes::merge::{Merge, merge};
use crate::notes::path::{VIEWS_SUFFIX, VaultPath, fold};
use crate::notes::policy::{AgentOp, WritePolicy, authorize, authorize_change};
use crate::notes::portable::{self, Kept, KeptReason, Pass, Renames, SlugRename};
use crate::notes::review::block_last;
use crate::notes::schema::check_frontmatter;
use crate::notes::tasks::{set_task_done, task_line, with_task};
use crate::store::atomic_fs::check_folder_writable;
use crate::store::hash::RevHash;
use crate::store::journal::Move;
use crate::store::state_db::{BinChange, BinEntry, Binned, HistoryEntry, LinkReferrer, LinkRename};
use crate::store::writer::{
    Change, CommitListener, Listings, Locked, VaultWriter, is_free, normalize_text, read_exact,
    read_file,
};
use crate::sync::client_state;
use crate::sync::effects::SyncEffects;

mod across;
mod agent;
mod conflict_copy;
mod folder_view;
mod gh_refs;
mod guest;
mod mentions;
mod notion_import;
mod page_embed;
mod review;
mod shared;
mod space_links;
mod templates;

pub use agent::{LoggedSession, NoteSlice, Outline, OutlineLink};
pub(crate) use conflict_copy::{CONFLICT_MARK, conflict_copy_bytes, conflict_copy_path};
pub use conflict_copy::{ConflictOriginals, is_conflict_copy};
pub use folder_view::{
    DeletedProperty, FOLDER_VIEW_LIMIT, FolderListing, FolderViews, PagePreview, RelatedPage,
    ViewPage, ViewPages, ViewQuery,
};
pub use guest::ProjectedEdit;
pub use mentions::{LinkedPage, MENTIONS_PER_PAGE, Mention, MentioningPage, Mentions};
pub use page_embed::EmbeddedPage;
pub use shared::{CommentOp, Commented, SharedFile};

// Retries of a read-modify-write that lost a compare-and-swap race.
const MAX_WRITE_ATTEMPTS: usize = 3;
pub(crate) const MAX_SLUG_SUFFIX: usize = 100;
// Keeps generated slugs well under the 120-byte segment limit.
const MAX_SLUG_BYTES: usize = 80;
// Path-hash chars naming a read-only vault's index folder.
const READ_ONLY_INDEX_NAME_LEN: usize = 16;

#[derive(Clone, Debug)]
pub struct NoteDraft {
    pub title: String,
    // Optional `type` key; it never decides where the note lives (docs/01 §1).
    pub note_type: Option<String>,
    pub body: String,
    pub tags: Vec<String>,
    // More frontmatter keys, after the usual ones (a Calendar event's `date`, docs/01 §7).
    pub properties: Mapping,
}

// The caller's local date (`YYYY-MM-DD`) and time (`HH:MM`).
#[derive(Clone, Copy, Debug)]
pub struct LocalTime<'a> {
    pub date: &'a str,
    pub time: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: VaultPath,
    pub to: VaultPath,
}

// A page linking to another, with the trimmed line holding the link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

// Where `move_blocks` puts the blocks it takes out of a note (docs/03 §3).
#[derive(Clone, Copy, Debug)]
pub enum BlockTarget<'a> {
    // A new sub-page of the note at `path`, from `sub_page_path` (Turn into page).
    NewPage { path: &'a VaultPath, title: &'a str },
    // The end of another note (Move to…).
    Note(&'a VaultPath),
}

// An imported file and the note line that embeds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub path: VaultPath,
    pub embed: String,
    pub note_rev: RevHash,
}

// What an editor save did (docs/03 §2, "Editor Saves vs. Concurrent Writes").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorSave {
    // Note now holds `bytes`: editor text, or its merge with disk.
    Saved {
        rev: RevHash,
        bytes: Vec<u8>,
        merged: bool,
    },
    // Overlap: editor text went to `copy`; disk `bytes` stand.
    Conflict {
        copy: VaultPath,
        rev: RevHash,
        bytes: Vec<u8>,
    },
    // Note was deleted meanwhile: editor text went to `copy`.
    Deleted {
        copy: VaultPath,
    },
}

// Note operations over one vault root; every commit refreshes the index.
pub struct Vault {
    root: PathBuf,
    // None for a vault in a newer format, which opens read-only (docs/05 §3).
    writer: Option<VaultWriter>,
    indexer: Indexer,
    attachments: AttachmentIndexer,
    // Whether the opening scan saw a page `rename_non_portable` would rename.
    non_portable: bool,
    // What `rename_non_portable` renamed or found too long, until `take_renamed` hands it over.
    renamed: Renames,
    // The last checks of guests' texts that passed, by `LinkCheck::id`.
    checked: VecDeque<RevHash>,
}

impl Vault {
    // Extracts attachment text with the `cortex-extract` helper shipped beside the app.
    // `index_cache`: the app's folder for read-only vaults' indexes (see `open_with`).
    pub fn open(root: impl AsRef<Path>, index_cache: &Path) -> Result<Self> {
        Self::open_with(root, TextExtractor::beside_current_exe(), index_cache)
    }

    // A vault in a newer format opens read-only: nothing inside it is written, and its
    // index is kept in `index_cache` instead, so the next open only rescans it. Only the
    // open vault's index stays there; any other is stale and removed.
    pub fn open_with(
        root: impl AsRef<Path>,
        extractor: TextExtractor,
        index_cache: &Path,
    ) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        let (writer, index) = if is_newer(&root)? {
            (None, read_only_index(&root, index_cache)?)
        } else {
            clear_index_cache(index_cache, None);
            let writer = VaultWriter::open(&root)?;
            (Some(writer), root.join(CORTEX_DIR).join(INDEX_FILE))
        };
        let mut indexer = Indexer::open_at(&root, &index)?;
        let scanned = indexer.scan()?;
        let attachments = AttachmentIndexer::start(&root, &index, extractor)?;
        // Every attachment: titles may follow notes edited while the vault was closed.
        for path in indexer.attachment_paths()? {
            attachments.enqueue(path);
        }
        Ok(Self {
            root,
            writer,
            indexer,
            attachments,
            non_portable: scanned.non_portable,
            renamed: Renames {
                kept: miscased_kept(scanned.miscased),
                ..Renames::default()
            },
            checked: VecDeque::new(),
        })
    }

    // Runs `work`, returning with its result the paths its commits wrote, moved or deleted,
    // sorted, so a caller acting for someone else can tell the window what changed.
    // A read-only vault commits nothing, so reports nothing.
    pub fn tracking_commits<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> (T, Vec<String>) {
        if let Some(writer) = &mut self.writer {
            writer.track();
        }
        let result = work(self);
        let committed = self.writer.as_mut().map(VaultWriter::take_tracked);
        (result, committed.unwrap_or_default())
    }

    // Gives pages and folders whose names break the portable rules (made by other apps)
    // portable ones, sub-pages moving along, and points links at the new names
    // (docs/03 §2). Run once after opening: it renames only if the opening scan saw such a
    // page, and then points the links still pending from this or an earlier open; a
    // read-only vault is left as it is. Returns what was left undone, and why: a page that
    // kept its name or a note whose links weren't updated. `take_renamed` gives what was
    // renamed, and the pages too deep to rename.
    pub fn rename_non_portable(&mut self, actor: &Actor) -> Result<Vec<(String, VaultError)>> {
        let scan = std::mem::take(&mut self.non_portable);
        let Self {
            root,
            writer,
            indexer,
            attachments,
            renamed,
            ..
        } = self;
        let Some(writer) = writer.as_mut() else {
            return Ok(Vec::new());
        };
        let root: &Path = root;
        // One lock for the whole pass, so no other process writes between renames and links.
        writer.locked(|locked| {
            let mut pass = Pass::default();
            if scan {
                let rename = &mut |moves: &[Move], link: Option<&SlugRename>| {
                    locked.rename(moves, link, actor)?;
                    // A sub-page deleted here and not there yet has only its base to follow.
                    if let ([folder], None) = (moves, link) {
                        let conn = locked.state().conn();
                        client_state::respell_folder_bases(conn, &folder.from, &folder.to)?;
                    }
                    Ok(())
                };
                pass = portable::rename_non_portable(root, rename);
            }
            renamed.too_long.extend(pass.too_long);
            renamed.kept.extend(pass.kept);
            // Recorded first, so a failure below still shows the renames, links not updated.
            let renamed = &mut renamed.renamed;
            let first = renamed.len();
            renamed.extend(pass.renamed);
            let pending = locked.state().link_renames()?;
            let changed = pass.respelled || renamed.len() > first;
            if pending.is_empty() && !changed {
                return Ok(pass.skipped);
            }
            let mut links = LinkPass {
                root,
                index: IndexParts {
                    indexer,
                    attachments,
                },
                locked,
                actor,
            };
            // Only this open's renames changed the tree since the opening scan.
            if changed {
                links.index.rescan()?;
            }
            let held = links.point_links(&pending, &mut pass.skipped)?;
            for (renamed, slug) in renamed[first..].iter_mut().zip(&pass.slugs) {
                if let Some(slug) = slug {
                    renamed.links_updated = !held.contains(slug);
                }
            }
            Ok(pass.skipped)
        })
    }

    // Pages renamed or found too long since the last call, once each, for the window to list.
    pub fn take_renamed(&mut self) -> Renames {
        std::mem::take(&mut self.renamed)
    }

    // The vault's folder, as `fs::canonicalize` gave it on open.
    pub fn root(&self) -> &Path {
        &self.root
    }

    // Whether the vault is in a newer format, so every write is refused with ReadOnly.
    pub fn is_read_only(&self) -> bool {
        self.writer.is_none()
    }

    // `listener` hears every later commit (see `CommitListener`); a read-only vault has none.
    pub fn set_commit_listener(&mut self, listener: CommitListener) {
        if let Some(writer) = &mut self.writer {
            writer.set_commit_listener(listener);
        }
    }

    // Runs `work` on the vault folder holding the write lock; see `VaultWriter::hold_lock`.
    pub fn with_write_lock<T>(&mut self, work: impl FnOnce(&Path) -> T) -> Result<T> {
        let Self { root, writer, .. } = self;
        let writer = writer.as_mut().ok_or(VaultError::ReadOnly)?;
        writer.hold_lock(|| work(root))
    }

    pub fn read(&self, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
        read_file(&self.root, path)
    }

    // As `read`, but `None` unless the file has exactly this name: a case-insensitive
    // filesystem also finds one named in another case.
    pub(crate) fn read_exact(&self, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>> {
        let found = read_exact(&self.root, path, &mut Listings::default())?;
        Ok(found.map(|(bytes, _)| {
            let hash = RevHash::of(&bytes);
            (bytes, hash)
        }))
    }

    // Takes in edits made outside the app (docs/02 §2): reindexes the notes whose files
    // changed since the index last saw them and drops vanished ones. Returns their paths,
    // sorted. The app's own writes are indexed by their commit, so they never show here.
    pub fn rescan(&mut self) -> Result<Vec<String>> {
        self.index().rescan()
    }

    // Takes changes other apps made to the notes at `paths` into history (docs/02 §2);
    // see `VaultWriter::adopt_external`. `user` is whose vault it is. Returns the paths that
    // could not be read.
    pub fn adopt_external(
        &mut self,
        paths: &[String],
        user: &str,
    ) -> Result<Vec<(VaultPath, VaultError)>> {
        let paths: Vec<VaultPath> = paths
            .iter()
            .filter_map(|path| VaultPath::parse(path).ok())
            .collect();
        let writer = self.writer_mut()?;
        let failed = writer.adopt_external(&paths, user)?;
        // A sync server also logs them, so clients pull them (docs/02 §2).
        writer.log_outside(&paths)?;
        Ok(failed)
    }

    // Notes whose indexed version is not the one history knows, without reading a file:
    // changed or deleted while the app was closed, or never seen (first launch). Deleted
    // ones come last, so a page moved meanwhile is found at its new path first.
    // A read-only vault takes nothing into history, so it has none.
    pub fn unadopted(&self) -> Result<Vec<String>> {
        let Some(writer) = &self.writer else {
            return Ok(Vec::new());
        };
        let revs = self.indexer.note_revs()?;
        let heads = writer.heads()?;
        let mut present: Vec<String> = revs
            .iter()
            .filter(|(path, rev)| heads.get(*path) != Some(*rev))
            .map(|(path, _)| path.clone())
            .collect();
        let mut gone: Vec<String> = heads
            .keys()
            .filter(|path| !revs.contains_key(*path))
            .cloned()
            .collect();
        present.sort();
        gone.sort();
        present.extend(gone);
        Ok(present)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.indexer.search(query, limit)
    }

    // As `search`, keeping only hits whose frontmatter matches `filter`.
    pub fn search_filtered(
        &self,
        query: &str,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        self.indexer.search_filtered(query, filter, limit)
    }

    pub fn backlinks(&self, path: &VaultPath) -> Result<Vec<String>> {
        self.indexer.backlinks(path)
    }

    // Other pages linking to `path`, by title, each with the line of its first link
    // (docs/03 §4, Linked From). Read from the index alone: no file is opened.
    pub fn linked_from(&self, path: &VaultPath) -> Result<Vec<Backlink>> {
        let slug = path.as_str().strip_suffix(".md").unwrap_or(path.as_str());
        let mut linked = Vec::new();
        for note in self.indexer.linking_notes(path)? {
            if VaultPath::parse(&note.path)?.fold_key() == path.fold_key() {
                continue;
            }
            if let Some(snippet) = link_snippet(&note.body, slug) {
                linked.push(Backlink {
                    path: note.path,
                    title: note.title,
                    snippet,
                });
            }
        }
        linked.sort_by_cached_key(|link| (link.title.to_lowercase(), link.path.clone()));
        Ok(linked)
    }

    // Every note as (path, title), by path; attachments excluded.
    pub fn notes(&self) -> Result<Vec<NoteListing>> {
        self.indexer.notes()
    }

    // Events and dated tasks on the days from `from` to `to` (`YYYY-MM-DD`, inclusive), read
    // from the index alone (docs/01 §7).
    pub fn calendar(
        &self,
        from: &str,
        to: &str,
    ) -> Result<(Vec<CalendarEvent>, Vec<CalendarTask>)> {
        Ok((
            self.indexer.events_between(from, to)?,
            self.indexer.tasks_between(from, to)?,
        ))
    }

    // The calendar pages (`calendar: true`), by path, from the index alone.
    pub fn calendars(&self) -> Result<Vec<CalendarPage>> {
        self.indexer.calendars()
    }

    // Tasks not done and due before `today` (`YYYY-MM-DD`, the device's own), oldest first,
    // from the index alone.
    pub fn overdue_tasks(&self, today: &str) -> Result<Vec<CalendarTask>> {
        self.indexer.overdue_tasks(today)
    }

    // Task lines matching `query`, dated or not, from the index alone (docs/01 §7).
    pub fn tasks(&self, query: &TaskQuery) -> Result<Vec<ListedTask>> {
        self.indexer.tasks(query)
    }

    // Adds the open task `text`, due on `due` when given, at the end of `page`, or of today's
    // inbox note (made as Today makes it) when None; the page and its new rev. Tagged `#task`
    // when nothing in it marks it as a task.
    pub fn add_task(
        &mut self,
        page: Option<&VaultPath>,
        text: &str,
        due: Option<&str>,
        at: LocalTime,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let path = match page {
            Some(page) => page.clone(),
            None => templates::day_note_path(at)?,
        };
        let invalid = |reason| VaultError::PathInvalid {
            path: path.as_str().to_owned(),
            reason,
        };
        let text = single_line(text);
        if text.is_empty() {
            return Err(invalid("a task needs some text"));
        }
        if due.is_some_and(|due| !is_date(due)) {
            return Err(invalid("a due date must be a YYYY-MM-DD day"));
        }
        if page.is_none() {
            self.open_today(at, actor)?;
        }
        let line = task_line(&text, due);
        let rev = self
            .edit_retrying(&path, AgentOp::PatchReplace, actor, |note| {
                Ok(Some(with_task(note, &line)))
            })?
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))?;
        Ok((path, rev))
    }

    // Ticks or unticks the task on 1-based `line` of the note read as `expected`; STALE_REV if
    // the note changed since, NOT_FOUND if that line is no task.
    pub fn set_task_done(
        &mut self,
        path: &VaultPath,
        line: usize,
        expected: &RevHash,
        done: bool,
        actor: &Actor,
    ) -> Result<RevHash> {
        let text = self.read_for_edit(path, AgentOp::PatchReplace, expected, actor)?;
        let ticked = set_task_done(&text, line, done).ok_or_else(|| {
            VaultError::NotFound(format!("a task on line {line} of {}", path.as_str()))
        })?;
        self.save(path, ticked.as_bytes(), Some(expected), actor)
    }

    // Sets (`Some`) or removes (`None`) frontmatter keys of the note as it is now, retrying if
    // another write lands meanwhile; unlike an editor save, it never leaves a conflict copy.
    pub fn edit_properties(
        &mut self,
        path: &VaultPath,
        edits: &[(&str, Option<Value>)],
        actor: &Actor,
    ) -> Result<RevHash> {
        let edit = |text: &str| with_properties(path, text, edits).map(Some);
        self.edit_retrying(path, AgentOp::PatchReplace, actor, edit)?
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // Rewrites the note as it is now with `edit`, retrying if another write lands meanwhile.
    // `None` from `edit` leaves the note as it is, and returns `None`.
    fn edit_retrying(
        &mut self,
        path: &VaultPath,
        op: AgentOp,
        actor: &Actor,
        edit: impl Fn(&str) -> Result<Option<String>>,
    ) -> Result<Option<RevHash>> {
        let mut last_error = None;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let (text, rev) = self.read_text(path)?;
            let Some(edited) = edit(&text)? else {
                return Ok(None);
            };
            let change = Change::Write {
                path: path.clone(),
                bytes: edited.into_bytes(),
                expected: Some(rev),
                op: Some(op),
            };
            match self.commit(vec![change], actor) {
                Err(error @ VaultError::StaleRev { .. }) => last_error = Some(error),
                result => return Ok(result?.into_iter().flatten().next()),
            }
        }
        Err(last_error.unwrap_or_else(|| VaultError::NotFound(path.as_str().to_owned())))
    }

    // The note, by path, that embeds `attachment`, as `(path, title)`; search hits on an
    // attachment's text open it.
    pub fn embedding_note(&self, attachment: &str) -> Result<Option<(String, String)>> {
        self.indexer.embedding_note(attachment)
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        self.writer()?.history(path)
    }

    // The bytes of one of `path`'s past versions; `NotFound` for a version that is not in
    // its history or has been pruned.
    pub fn note_version(&self, path: &VaultPath, version: &RevHash) -> Result<Vec<u8>> {
        let known = self
            .history(path)?
            .iter()
            .any(|entry| entry.hash == *version);
        if !known {
            return Err(VaultError::NotFound(format!(
                "version {version} of {}",
                path.as_str()
            )));
        }
        self.writer()?.history_version(version)
    }

    // Saves a whole note; an agent may only rewrite notes whose policy allows it.
    pub fn save(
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
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // Saves editor text over its loaded `base`, merging newer disk writes.
    pub fn save_editor(
        &mut self,
        path: &VaultPath,
        base: (&[u8], &RevHash),
        edited: &[u8],
        device_id: &str,
        actor: &Actor,
    ) -> Result<EditorSave> {
        // Merge in the stored form so returned bytes hash to the returned rev.
        let (base_bytes, base_rev) = base;
        let (base, edited) = (normalize_text(base_bytes), normalize_text(edited));
        let (base_text, edited_text) = (block_last(utf8(&base)?), utf8(&edited)?);
        let mut expected = base_rev.clone();
        let mut bytes = edited.clone();
        let mut merged = false;
        let mut last_error = None;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            match self.save(path, &bytes, Some(&expected), actor) {
                Err(error @ VaultError::StaleRev { .. }) => last_error = Some(error),
                Err(VaultError::NotFound(_)) => {
                    return self.save_deleted(path, &edited, device_id, actor);
                }
                result => return result.map(|rev| EditorSave::Saved { rev, bytes, merged }),
            }
            let (disk, rev) = match read_file(&self.root, path) {
                Err(VaultError::NotFound(_)) => {
                    return self.save_deleted(path, &edited, device_id, actor);
                }
                result => result?,
            };
            // Text another app saved in another encoding cannot merge.
            let normalized = normalize_text(&disk);
            let disk_text = std::str::from_utf8(&normalized).ok().map(block_last);
            let outcome = disk_text
                .as_deref()
                .map_or(Merge::Conflict, |disk| merge(&base_text, disk, edited_text));
            match outcome {
                Merge::Clean(text) => {
                    // The editor's text has the comments last, wherever the file has them.
                    merged = disk_text.as_deref() != Some(&*base_text);
                    (bytes, expected) = (text.into_bytes(), rev);
                }
                Merge::Conflict => {
                    let copy = self.save_conflict_copy(path, &edited, device_id, actor)?;
                    return Ok(EditorSave::Conflict {
                        copy,
                        rev,
                        bytes: disk,
                    });
                }
            }
        }
        Err(last_error.unwrap_or_else(|| VaultError::NotFound(path.as_str().to_owned())))
    }

    fn save_deleted(
        &mut self,
        path: &VaultPath,
        edited: &[u8],
        device_id: &str,
        actor: &Actor,
    ) -> Result<EditorSave> {
        let copy = self.save_conflict_copy(path, edited, device_id, actor)?;
        Ok(EditorSave::Deleted { copy })
    }

    // Writes `<note>.conflict-<device_id>.md`, replacing this device's earlier copy.
    fn save_conflict_copy(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        device_id: &str,
        actor: &Actor,
    ) -> Result<VaultPath> {
        let copy = conflict_copy_path(path, device_id)?;
        let existing = match read_file(&self.root, &copy) {
            Ok((_, rev)) => Some(rev),
            Err(VaultError::NotFound(_)) => None,
            Err(error) => return Err(error),
        };
        self.flag_copy(path, &copy)?;
        let bytes = conflict_copy_bytes(&copy, bytes.to_vec());
        self.save(&copy, &bytes, existing.as_ref(), actor)?;
        Ok(copy)
    }

    // Agent-facing create: `slug_path` is `<kebab-slug>` or `<parent-path>/<kebab-slug>`.
    pub fn create_note(
        &mut self,
        slug_path: &str,
        draft: &NoteDraft,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        if !slug_path.split('/').all(is_kebab) {
            return Err(VaultError::PathInvalid {
                path: slug_path.to_owned(),
                reason: "slug must be lowercase kebab-case",
            });
        }
        let path = VaultPath::parse(&format!("{slug_path}.md"))?;
        let rev = self.create(&path, draft, actor)?;
        Ok((path, rev))
    }

    // UI create: slug from the title, with a numeric suffix if taken.
    pub fn create_titled_note(
        &mut self,
        folder: &str,
        draft: &NoteDraft,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        for path in titled_paths(folder, &draft.title) {
            let path = path?;
            match self.create(&path, draft, actor) {
                Err(VaultError::AlreadyExists(_)) => continue,
                result => return result.map(|rev| (path, rev)),
            }
        }
        Err(taken(folder, &draft.title))
    }

    // New child of `parent` from `draft`, in the sibling folder named after the parent's
    // slug (docs/01 §1, Sub-Pages).
    pub fn create_sub_page(
        &mut self,
        parent: &VaultPath,
        draft: &NoteDraft,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let folder = sub_page_folder(parent)?;
        self.create_titled_note(folder, draft, actor)
    }

    // The first free path for a child of `parent` titled `title`, as `create_sub_page`
    // names it; nothing is written.
    pub fn sub_page_path(&self, parent: &VaultPath, title: &str) -> Result<VaultPath> {
        let folder = sub_page_folder(parent)?;
        for path in titled_paths(folder, title) {
            let path = path?;
            if is_free(&self.root, &path)? {
                return Ok(path);
            }
        }
        Err(taken(folder, title))
    }

    // Takes blocks out of `note` and puts them in `target`, in one commit that checks
    // both files' revs (docs/03 §3):
    // - `text`: the whole note without the blocks, or with a link in their place.
    // - `blocks`: the blocks as Markdown; a note target gets them appended.
    // Returns the note's new rev.
    pub fn move_blocks(
        &mut self,
        note: &VaultPath,
        expected: &RevHash,
        text: &str,
        blocks: &str,
        target: BlockTarget,
        actor: &Actor,
    ) -> Result<RevHash> {
        let invalid = |path: &VaultPath, reason| VaultError::PathInvalid {
            path: path.as_str().to_owned(),
            reason,
        };
        if !note.is_note() {
            return Err(invalid(note, "only notes hold blocks"));
        }
        let blocks = blocks.trim_end_matches('\n');
        if blocks.trim().is_empty() {
            return Err(invalid(note, "there are no blocks to move"));
        }
        let rev = self.read(note)?.1;
        if &rev != expected {
            return Err(VaultError::StaleRev {
                path: note.as_str().to_owned(),
                current: rev,
            });
        }
        let moved = match target {
            BlockTarget::NewPage { path, title } => {
                let parent = slug_of(path).rsplit_once('/').map(|(parent, _)| parent);
                if !path.is_note() || parent != Some(slug_of(note)) {
                    return Err(invalid(path, "a new page must be a sub-page of the note"));
                }
                let draft = NoteDraft {
                    title: title.to_owned(),
                    note_type: None,
                    body: blocks.to_owned(),
                    tags: Vec::new(),
                    properties: Mapping::new(),
                };
                Change::Write {
                    path: path.clone(),
                    bytes: note_markdown(&draft, actor)?.into_bytes(),
                    expected: None,
                    op: Some(AgentOp::PatchReplace),
                }
            }
            BlockTarget::Note(path) => {
                if !path.is_note() || path.fold_key() == note.fold_key() {
                    return Err(invalid(path, "blocks can only move to another note"));
                }
                let (target_text, target_rev) = self.read_text(path)?;
                Change::Write {
                    path: path.clone(),
                    bytes: insert_block(&target_text, None, blocks).into_bytes(),
                    expected: Some(target_rev),
                    op: Some(AgentOp::PatchReplace),
                }
            }
        };
        let kept = Change::Write {
            path: note.clone(),
            bytes: text.as_bytes().to_vec(),
            expected: Some(rev),
            op: Some(AgentOp::PatchReplace),
        };
        self.commit(vec![moved, kept], actor)?
            .pop()
            .flatten()
            .ok_or_else(|| VaultError::NotFound(note.as_str().to_owned()))
    }

    // Appends `- HH:MM text` to today's inbox note, creating it if needed as Today does
    // (docs/02 §3, `open_today`).
    pub fn capture(
        &mut self,
        text: &str,
        source_url: Option<&str>,
        at: LocalTime,
        actor: &Actor,
    ) -> Result<VaultPath> {
        let path = templates::day_note_path(at)?;
        let text = single_line(text);
        if text.is_empty() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "a capture needs some text",
            });
        }
        let mut line = format!("- {} {}", at.time, text);
        if let Some(url) = source_url {
            line.push_str(&format!(" ([source](<{}>))", link_destination(url)));
        }
        line.push('\n');

        let mut last_error = None;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let (mut bytes, expected) = match read_file(&self.root, &path) {
                Ok((bytes, rev)) => (bytes, Some(rev)),
                Err(VaultError::NotFound(_)) => (self.new_day_note(at, actor)?.into_bytes(), None),
                Err(error) => return Err(error),
            };
            if !bytes.is_empty() && !bytes.ends_with(b"\n") {
                bytes.push(b'\n');
            }
            bytes.extend_from_slice(line.as_bytes());
            // Capture is the fallback on POLICY_DENIED, so no policy gates it.
            let change = Change::Write {
                path: path.clone(),
                bytes,
                expected,
                op: None,
            };
            match self.commit(vec![change], actor) {
                Err(error @ (VaultError::StaleRev { .. } | VaultError::AlreadyExists(_))) => {
                    last_error = Some(error);
                }
                result => return result.map(|_| path),
            }
        }
        Err(last_error.unwrap_or_else(|| VaultError::NotFound(path.as_str().to_owned())))
    }

    // Moves a note with its sub-pages and rewrites every link to them, all or nothing.
    pub fn move_note(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        let invalid = |reason| VaultError::PathInvalid {
            path: to.as_str().to_owned(),
            reason,
        };
        if !from.is_note() || !to.is_note() {
            return Err(invalid("only notes can be moved"));
        }
        if from == to {
            return self.unmoved(from, expected);
        }
        let (from_slug, to_slug) = (slug_of(from), slug_of(to));
        if fold(from_slug) == fold(to_slug) {
            return self.rename_case(from, to, expected, actor);
        }
        if fold(to_slug).starts_with(&format!("{}/", fold(from_slug))) {
            return Err(invalid("a page cannot move into its own sub-pages"));
        }
        let moved = self.moved_pages(from_slug, to_slug)?;
        let rename = |slug: &str| renamed_slug(slug, from_slug, to_slug);

        let mut changes = Vec::new();
        for page in &moved {
            let (text, rev) = self.read_text(&page.from)?;
            let copied_id = self.has_copied_id(&page.from, &page.to)?;
            if &page.from == from && &rev != expected {
                return Err(VaultError::StaleRev {
                    path: from.as_str().to_owned(),
                    current: rev,
                });
            }
            let mut text = rewrite_body(&text, rename).unwrap_or(text);
            if copied_id {
                self.flag_by_path(&page.from)?;
                text = without_page_id(&text);
            }
            changes.push(Change::Write {
                path: page.to.clone(),
                bytes: text.into_bytes(),
                expected: None,
                op: Some(AgentOp::MoveSubject),
            });
            changes.push(Change::Delete {
                path: page.from.clone(),
                expected: rev,
                op: Some(AgentOp::MoveSubject),
            });
        }
        changes.extend(self.moved_views(&moved)?);
        for referrer in self.referrers(&moved)? {
            let (text, rev) = self.read_text(&referrer)?;
            let Some(rewritten) = rewrite_body(&text, rename) else {
                continue;
            };
            changes.push(Change::Write {
                path: referrer,
                bytes: rewritten.into_bytes(),
                expected: Some(rev),
                op: Some(AgentOp::MoveReferrer),
            });
        }
        // Recorded as moves for sync: a server logs them, a client queues them (docs/02 §4).
        let effects = SyncEffects {
            moves: moved
                .iter()
                .map(|page| (page.from.clone(), page.to.clone()))
                .collect(),
            queue_moves: true,
            bases: Vec::new(),
        };
        self.commit_synced(changes, &effects, actor)?;
        Ok(moved)
    }

    // Whether moving note `from` to `to` gives a conflict copy a page's name while another page,
    // in the Bin or not, holds its page id. A page once named as a copy keeps its own.
    pub(crate) fn has_copied_id(&self, from: &VaultPath, to: &VaultPath) -> Result<bool> {
        if !is_conflict_copy(from) || is_conflict_copy(to) {
            return Ok(false);
        }
        let Some(id) = page_id(&String::from_utf8_lossy(&self.read(from)?.0)) else {
            return Ok(false);
        };
        if !self.indexer.pages_with_id(&id)?.is_empty() {
            return Ok(true);
        }
        let writer = self.writer()?;
        let binned = writer.bin()?.into_iter().flat_map(|entry| entry.pages);
        Ok(binned
            .filter(|page| page.path.is_note() && !is_conflict_copy(&page.path))
            .filter_map(|page| writer.history_version(&page.hash).ok())
            .any(|bytes| page_id(&String::from_utf8_lossy(&bytes)).as_ref() == Some(&id)))
    }

    // A move of a note to where it is: no moves, once its rev is checked.
    fn unmoved(&self, path: &VaultPath, expected: &RevHash) -> Result<Vec<Moved>> {
        let (_, rev) = self.read(path)?;
        if &rev != expected {
            return Err(VaultError::StaleRev {
                path: path.as_str().to_owned(),
                current: rev,
            });
        }
        Ok(Vec::new())
    }

    // A note renamed only in case (or normalization) with its sub-page folder and views file,
    // each moved whole by way of a stop-over name, so a case-insensitive filesystem takes the
    // new name. Links stay as written: they ignore case, so still reach it.
    pub(crate) fn rename_case(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        self.rename_in_case(from, to, expected, true, actor)
    }

    // As `rename_case`, leaving the sub-page folder as it is spelled.
    pub(crate) fn rename_case_alone(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        self.rename_in_case(from, to, expected, false, actor)
    }

    // `with_folder`: whether the sub-page folder takes the new name too.
    fn rename_in_case(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &RevHash,
        with_folder: bool,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        let (from_slug, to_slug) = (slug_of(from), slug_of(to));
        let folder = |slug: &str| slug.rsplit_once('/').map(|(folder, _)| folder.to_owned());
        if folder(from_slug) != folder(to_slug) {
            return Err(VaultError::PathInvalid {
                path: to.as_str().to_owned(),
                reason: "only a folder's capitalisation changed; a move renames only the page",
            });
        }
        let mut moved = self.moved_pages(from_slug, to_slug)?;
        let mut renames = vec![Move::new(from.as_str(), to.as_str())];
        if with_folder {
            match fs::symlink_metadata(self.root.join(from_slug)) {
                Ok(meta) if meta.is_symlink() => {
                    return Err(VaultError::PathInvalid {
                        path: from.as_str().to_owned(),
                        reason: "path goes through a symlink",
                    });
                }
                // A disk that ignores case also finds a folder spelled otherwise, which stays.
                Ok(meta) if meta.is_dir() => {
                    match self.folder_spelling(from_slug)?.as_deref() == Some(from_slug) {
                        true => renames.push(Move::new(from_slug, to_slug)),
                        false => moved.truncate(1),
                    }
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        } else {
            moved.truncate(1);
        }
        if let (Some(from_views), Some(to_views)) = (from.views_file(), to.views_file())
            && from_views.to_fs_path(&self.root).is_file()
        {
            renames.push(Move::new(from_views.as_str(), to_views.as_str()));
        }
        self.writer_mut()?.locked(|locked| {
            for page in &moved {
                let current = locked
                    .read(&page.from)?
                    .ok_or_else(|| VaultError::NotFound(page.from.as_str().to_owned()))?;
                let rev = RevHash::of(&current);
                if &page.from == from && &rev != expected {
                    return Err(VaultError::StaleRev {
                        path: from.as_str().to_owned(),
                        current: rev,
                    });
                }
                let op = Some(AgentOp::MoveSubject);
                authorize_change(actor, op, &page.from, Some(&current))?;
                authorize_change(actor, op, &page.to, None)?;
            }
            locked.rename(&renames, None, actor)
        })?;
        self.index().renamed(&moved)?;
        Ok(moved)
    }

    // Gives each folder on the way to `path` its page's spelling, where only the page was
    // renamed in case. Returns whether any changed.
    pub(crate) fn respell_folders(&mut self, path: &VaultPath, actor: &Actor) -> Result<bool> {
        let mut respelled = false;
        for (at, _) in path.as_str().match_indices('/') {
            let slug = &path.as_str()[..at];
            let Some(old) = self.folder_spelling(slug)?.filter(|old| old != slug) else {
                continue;
            };
            let moved = self.moved_pages(&old, slug)?;
            let Some((page, sub_pages)) = moved.split_first() else {
                break;
            };
            if self.read_exact(&page.to)?.is_none() || self.read_exact(&page.from)?.is_some() {
                break;
            }
            self.rename_folder(&old, slug, sub_pages, actor)?;
            respelled = true;
        }
        Ok(respelled)
    }

    // Gives the folder `slug`, spelled otherwise here, that very name, its page staying as it
    // is. Returns the name it had; `None` when a folder here has this one, or none is here.
    pub(crate) fn respell_folder(&mut self, slug: &str, actor: &Actor) -> Result<Option<String>> {
        let Some(old) = self.folder_spelling(slug)?.filter(|old| old != slug) else {
            return Ok(None);
        };
        let moved = self.moved_pages(&old, slug)?;
        self.rename_folder(&old, slug, &moved[1..], actor)?;
        Ok(Some(old))
    }

    // Moves the folder `old` whole to `slug`, its name in another case, never onto another
    // entry; `sub_pages`: the notes in it.
    fn rename_folder(
        &mut self,
        old: &str,
        slug: &str,
        sub_pages: &[Moved],
        actor: &Actor,
    ) -> Result<()> {
        let renames = [Move::new(old, slug)];
        self.writer_mut()?
            .locked(|locked| locked.rename(&renames, None, actor))?;
        self.index().renamed(sub_pages)
    }

    // Moves a page and its sub-pages inside `parent`, or to the top level with `None`
    // (docs/01 §1, Sub-Pages). The page keeps its file name, with `-2`, `-3`, … if taken.
    // Moving to where it already is changes nothing and returns no moves.
    pub fn move_page(
        &mut self,
        from: &VaultPath,
        parent: Option<&VaultPath>,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        let folder = match parent {
            Some(parent) => {
                let folder = sub_page_folder(parent)?;
                if is_free(&self.root, parent)? {
                    return Err(VaultError::NotFound(parent.as_str().to_owned()));
                }
                folder
            }
            None => "",
        };
        let from_slug = slug_of(from);
        let current = from_slug.rsplit_once('/').map_or("", |(folder, _)| folder);
        if fold(current) == fold(folder) {
            return Ok(Vec::new());
        }
        let name = from_slug.rsplit('/').next().unwrap_or(from_slug);
        for path in numbered_paths(folder, name.to_owned()) {
            let path = path?;
            // A leftover folder of that name, in any case, would collide with the sub-pages.
            if is_free(&self.root, &path)? && !self.has_folder(slug_of(&path))? {
                return self.move_note(from, &path, expected, actor);
            }
        }
        Err(VaultError::AlreadyExists(format!("{folder}/{name}")))
    }

    // Moves a page with its sub-pages to the Bin: their files go in one commit that also
    // records them as one Bin batch, restorable with `restore_binned` for as long as history
    // keeps them. Links to them stay as written, so a restore mends them.
    pub fn bin_page(&mut self, path: &VaultPath, expected: &RevHash, actor: &Actor) -> Result<()> {
        let (changes, pages) = self.bin_changes(path, expected)?;
        self.commit_with_bin(changes, &BinChange::Add(pages), actor)?;
        Ok(())
    }

    // Keeps a conflict copy's text as the note, in one commit that moves the copy to the Bin
    // as `bin_page` does. `expected` and `copy_expected` are the revs the caller compared.
    // The note keeps its page id, or stays without one, whatever the copy holds.
    pub fn keep_copy(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        copy: &VaultPath,
        copy_expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        let (bytes, rev) = self.read(copy)?;
        if &rev != copy_expected {
            return Err(VaultError::StaleRev {
                path: copy.as_str().to_owned(),
                current: rev,
            });
        }
        let (deletes, pages) = self.bin_changes(copy, copy_expected)?;
        if pages.iter().any(|page| page.path == *path) {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "a note cannot be replaced by itself or a page it is in",
            });
        }
        let id = page_id(&String::from_utf8_lossy(&self.read(path)?.0));
        let bytes = match utf8(&bytes) {
            Ok(text) => keep_page_id(text, id.as_deref()).into_bytes(),
            Err(_) => bytes,
        };
        let write = Change::Write {
            path: path.clone(),
            bytes,
            expected: Some(expected.clone()),
            op: Some(AgentOp::PatchReplace),
        };
        let changes = std::iter::once(write).chain(deletes).collect();
        self.commit_with_bin(changes, &BinChange::Add(pages), actor)?
            .into_iter()
            .next()
            .flatten()
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // Keeps the note as it is, moving the conflict copy to the Bin as `bin_page` does, only
    // while the note and copy are at the revs the caller compared.
    pub fn keep_theirs(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        copy: &VaultPath,
        copy_expected: &RevHash,
        actor: &Actor,
    ) -> Result<()> {
        let rev = self.read(path)?.1;
        if &rev != expected {
            return Err(VaultError::StaleRev {
                path: path.as_str().to_owned(),
                current: rev,
            });
        }
        self.bin_page(copy, copy_expected, actor)
    }

    // The deletes and Bin records that move `path` with its sub-pages to the Bin.
    fn bin_changes(
        &self,
        path: &VaultPath,
        expected: &RevHash,
    ) -> Result<(Vec<Change<'static>>, Vec<Binned>)> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only notes can be moved to the Bin",
            });
        }
        let slug = slug_of(path);
        let titles = self.titles()?;
        let mut changes = Vec::new();
        let mut pages = Vec::new();
        let binned = self.moved_pages(slug, slug)?;
        // Saved views go in the batch after the pages, so a restore brings them back.
        let mut views = Vec::new();
        for page in &binned {
            let Some(file) = page.from.views_file() else {
                continue;
            };
            if let Some((_, rev)) = self.read_if_there(&file)? {
                views.push((file, rev));
            }
        }
        for page in binned {
            let rev = self.read(&page.from)?.1;
            let top = page.from == *path;
            if top && &rev != expected {
                return Err(VaultError::StaleRev {
                    path: path.as_str().to_owned(),
                    current: rev,
                });
            }
            pages.push(Binned {
                title: titles
                    .get(page.from.as_str())
                    .cloned()
                    .unwrap_or_else(|| file_stem(&page.from).to_owned()),
                hash: rev.clone(),
                top,
                path: page.from.clone(),
            });
            changes.push(Change::Delete {
                path: page.from,
                expected: rev,
                op: Some(AgentOp::MoveSubject),
            });
        }
        for (file, rev) in views {
            pages.push(Binned {
                title: String::new(),
                hash: rev.clone(),
                top: false,
                path: file.clone(),
            });
            changes.push(Change::Delete {
                path: file,
                expected: rev,
                op: None,
            });
        }
        Ok((changes, pages))
    }

    // Pages in the Bin, most recently binned first.
    pub fn bin_entries(&self) -> Result<Vec<BinEntry>> {
        self.writer()?.bin()
    }

    // Puts a Bin batch back where it was, or beside it with `-2`, `-3`, … if that name has
    // been taken since, its sub-pages and their links following. Returns the page's path.
    pub fn restore_binned(&mut self, batch: i64, actor: &Actor) -> Result<VaultPath> {
        let entry = self
            .writer()?
            .bin()?
            .into_iter()
            .find(|entry| entry.batch == batch)
            .ok_or_else(|| VaultError::NotFound("that page is no longer in the Bin".to_owned()))?;
        let top = entry
            .pages
            .iter()
            .find(|page| page.top)
            .unwrap_or(&entry.pages[0]);
        let from_slug = slug_of(&top.path).to_owned();
        let (folder, name) = from_slug.rsplit_once('/').unwrap_or(("", &from_slug));
        // Where each page lands if the batch goes to `to_slug`.
        let landing = |to_slug: &str| -> Vec<String> {
            entry
                .pages
                .iter()
                .map(|page| {
                    let slug = binned_slug(&page.path);
                    renamed_slug(slug, &from_slug, to_slug).unwrap_or_else(|| slug.to_owned())
                })
                .collect()
        };
        let mut to = None;
        for path in numbered_paths(folder, name.to_owned()) {
            let path = path?;
            let slug = slug_of(&path);
            // A folder left at the old place holds this page's own files (a sub-page restored
            // first, an attachment); a numbered place must be empty.
            let folder_ok = slug == from_slug || !self.has_folder(slug)?;
            let mut free = folder_ok;
            // Only the pages need the place free; a views file replaces one left there.
            for (page, page_slug) in entry.pages.iter().zip(landing(slug)) {
                if !free {
                    break;
                }
                if page.path.is_note() {
                    free = is_free(&self.root, &VaultPath::parse(&format!("{page_slug}.md"))?)?;
                }
            }
            if free {
                to = Some(path);
                break;
            }
        }
        let to = to.ok_or_else(|| VaultError::AlreadyExists(top.path.as_str().to_owned()))?;
        let to_slug = slug_of(&to).to_owned();
        let rename = |slug: &str| renamed_slug(slug, &from_slug, &to_slug);
        let mut changes = Vec::new();
        let mut landed = Vec::new();
        for (page, page_slug) in entry.pages.iter().zip(landing(&to_slug)) {
            let bytes = self.writer()?.history_version(&page.hash)?;
            if page.path.is_views() {
                let path = VaultPath::parse(&format!("{page_slug}{VIEWS_SUFFIX}"))?;
                changes.push(Change::Write {
                    expected: self.read_if_there(&path)?.map(|(_, rev)| rev),
                    path,
                    bytes,
                    op: None,
                });
                continue;
            }
            let bytes = match (from_slug != to_slug, utf8(&bytes)) {
                (true, Ok(text)) => rewrite_body(text, rename)
                    .map(String::into_bytes)
                    .unwrap_or(bytes),
                _ => bytes,
            };
            let path = VaultPath::parse(&format!("{page_slug}.md"))?;
            landed.push((page.path.clone(), path.clone()));
            changes.push(Change::Write {
                path,
                bytes,
                expected: None,
                op: None,
            });
        }
        self.commit_with_bin(changes, &BinChange::Restore(batch, landed), actor)?;
        Ok(to)
    }

    // Takes a batch out of the Bin for good; its versions stay in history until pruned.
    pub fn forget_binned(&mut self, batch: i64) -> Result<()> {
        if self.writer_mut()?.forget_binned(batch)? {
            Ok(())
        } else {
            Err(VaultError::NotFound(
                "that page is no longer in the Bin".to_owned(),
            ))
        }
    }

    // Deletes Bin batches and history past 30 days, as opening does; read-only vaults keep none.
    pub fn purge_bin(&mut self) -> Result<()> {
        match self.writer.as_mut() {
            Some(writer) => writer.prune(),
            None => Ok(()),
        }
    }

    // Copies a page and its sub-pages beside it, named `<name>-copy` (then `-copy-2`, …) and
    // titled "<title> (copy)"; links among the copied pages point at the copies. Returns
    // the copy's path.
    pub fn duplicate_page(&mut self, path: &VaultPath, actor: &Actor) -> Result<VaultPath> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only notes can be duplicated",
            });
        }
        let from_slug = slug_of(path).to_owned();
        let (folder, name) = from_slug.rsplit_once('/').unwrap_or(("", &from_slug));
        let mut to = None;
        for candidate in numbered_paths(folder, format!("{name}-copy")) {
            let candidate = candidate?;
            if is_free(&self.root, &candidate)? && !self.has_folder(slug_of(&candidate))? {
                to = Some(candidate);
                break;
            }
        }
        let to = to.ok_or_else(|| VaultError::AlreadyExists(format!("{from_slug}-copy")))?;
        let to_slug = slug_of(&to).to_owned();
        let title = self
            .titles()?
            .remove(path.as_str())
            .unwrap_or_else(|| file_stem(path).to_owned());
        let rename = |slug: &str| renamed_slug(slug, &from_slug, &to_slug);
        let copied = self.moved_pages(&from_slug, &to_slug)?;
        // Each copy keeps its page's saved views.
        let mut changes = self.carried_views(&copied, false)?;
        for page in copied {
            let (text, _) = self.read_text(&page.from)?;
            let mut text = without_page_id(&rewrite_body(&text, rename).unwrap_or(text));
            if page.from == *path {
                text = retitled(&text, &format!("{title} (copy)"));
            }
            changes.push(Change::Write {
                path: page.to,
                bytes: text.into_bytes(),
                expected: None,
                op: None,
            });
        }
        self.commit(changes, actor)?;
        Ok(to)
    }

    // When the note's file last changed, in unix seconds, and how many words its body has.
    pub fn page_info(&self, path: &VaultPath) -> Result<(i64, usize)> {
        let (text, _) = self.read_text(path)?;
        let modified = fs::metadata(path.to_fs_path(&self.root))?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or_default();
        let words = Envelope::split(&text)
            .body
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphanumeric))
            .count();
        Ok((modified, words))
    }

    // Where a vault file is on disk, for showing it in the system's file manager.
    pub fn file_path(&self, path: &VaultPath) -> PathBuf {
        path.to_fs_path(&self.root)
    }

    // What restoring `version` would change: `Removed` lines are only in the note now, `Added`
    // lines only in the version. Both sides are normalized as writes are (no BOM, LF endings),
    // so a version differing only in those matches. A deleted note compares as empty.
    pub fn compare_version(
        &self,
        path: &VaultPath,
        version: &RevHash,
    ) -> Result<Vec<Vec<DiffLine>>> {
        let old = normalize_text(&self.note_version(path, version)?);
        let current = match self.read(path) {
            Ok((bytes, _)) => normalize_text(&bytes),
            Err(VaultError::NotFound(_)) => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(line_diff(
            &String::from_utf8_lossy(&current),
            &String::from_utf8_lossy(&old),
        ))
    }

    // What keeping `other`'s text as `path` would change, as `compare_version` shows a version:
    // `Removed` lines are only in `path`, `Added` lines only in `other`.
    pub fn compare_notes(&self, path: &VaultPath, other: &VaultPath) -> Result<Vec<Vec<DiffLine>>> {
        let current = normalize_text(&self.read(path)?.0);
        let other = normalize_text(&self.read(other)?.0);
        Ok(line_diff(
            &String::from_utf8_lossy(&current),
            &String::from_utf8_lossy(&other),
        ))
    }

    // Writes a past version back as a new version, so nothing is lost. `current: None`
    // brings back a deleted note. History marks the replaced version as restored over.
    pub fn restore(
        &mut self,
        path: &VaultPath,
        version: &RevHash,
        current: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<RevHash> {
        let bytes = self.note_version(path, version)?;
        self.save(path, &bytes, current, &actor.restoring())
    }

    // Stores a file and embeds it in `note` in one commit (docs/01 §3):
    // - `name`: original filename, shown as the embed alias; `None` for pasted images.
    // - `at`: body line to insert before; `None` or past the end appends.
    pub fn import_attachment(
        &mut self,
        note: &VaultPath,
        expected: &RevHash,
        (bytes, name): (&[u8], Option<&str>),
        at: Option<usize>,
        actor: &Actor,
    ) -> Result<Imported> {
        let text = self.attachment_note_text(note, expected, bytes)?;
        let (path, is_new) = self.attachment_slot(bytes, name)?;
        let embed = embed_line(attachment_name(&path), name);
        // `at` counts the lines of the page as opened, its comments last.
        let edited = insert_block(&block_last(&text), at, &embed);
        let files = new_file(&path, is_new, bytes);
        let note_rev = self.store_with_note(note, Some(expected), files, edited, actor)?;
        Ok(Imported {
            path,
            embed,
            note_rev,
        })
    }

    // Stores an image and makes it the note's `cover`, in one commit (docs/01 §2). The old
    // cover's file stays, as attachments are never deleted. Returns the stored path and the
    // note's new rev.
    pub fn set_cover(
        &mut self,
        note: &VaultPath,
        expected: &RevHash,
        (bytes, name): (&[u8], Option<&str>),
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let text = self.attachment_note_text(note, expected, bytes)?;
        if !FileKind::sniff(bytes).is_image() {
            return Err(VaultError::NotAnImage(
                name.unwrap_or("This file").to_owned(),
            ));
        }
        let (path, is_new) = self.attachment_slot(bytes, name)?;
        let cover = Value::String(attachment_name(&path).to_owned());
        let edited = with_properties(note, &text, &[("cover", Some(cover))])?;
        let files = new_file(&path, is_new, bytes);
        let note_rev = self.store_with_note(note, Some(expected), files, edited, actor)?;
        Ok((path, note_rev))
    }

    // The text of the note a file is being stored for, once the file and the note pass the
    // checks every attachment write needs.
    fn attachment_note_text(
        &self,
        note: &VaultPath,
        expected: &RevHash,
        bytes: &[u8],
    ) -> Result<String> {
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(VaultError::TooLarge {
                size: bytes.len(),
                limit: MAX_ATTACHMENT_BYTES,
            });
        }
        if !note.is_note() {
            return Err(VaultError::PathInvalid {
                path: note.as_str().to_owned(),
                reason: "attachments belong only to notes",
            });
        }
        // The edit must be built from the exact version the caller expects.
        let (text, current) = self.read_text(note)?;
        if &current != expected {
            return Err(VaultError::StaleRev {
                path: note.as_str().to_owned(),
                current,
            });
        }
        Ok(text)
    }

    // Writes the new `files` (slots from `attachment_slot` not yet holding them) and the
    // edited note in one commit; returns the note's new rev. `expected`: the note's rev, or
    // None for a note being created.
    fn store_with_note(
        &mut self,
        note: &VaultPath,
        expected: Option<&RevHash>,
        files: Vec<(VaultPath, &[u8])>,
        edited: String,
        actor: &Actor,
    ) -> Result<RevHash> {
        let mut changes: Vec<Change> = files
            .into_iter()
            .map(|(path, bytes)| Change::Write {
                path,
                bytes: bytes.to_vec(),
                expected: None,
                op: None,
            })
            .collect();
        changes.push(Change::Write {
            path: note.clone(),
            bytes: edited.into_bytes(),
            expected: expected.cloned(),
            op: Some(AgentOp::PatchReplace),
        });
        self.commit(changes, actor)?
            .pop()
            .flatten()
            .ok_or_else(|| VaultError::NotFound(note.as_str().to_owned()))
    }

    // `.attachments/<id>.<ext>`, reused while it holds these bytes, else `<id>-N`.
    fn attachment_slot(&self, bytes: &[u8], name: Option<&str>) -> Result<(VaultPath, bool)> {
        self.hashed_attachment_slot(&RevHash::of(bytes), bytes, name)
    }

    // As `attachment_slot`, for bytes already hashed as `hash`.
    fn hashed_attachment_slot(
        &self,
        hash: &RevHash,
        bytes: &[u8],
        name: Option<&str>,
    ) -> Result<(VaultPath, bool)> {
        let (id, ext) = attachment_id(hash, bytes, name);
        for attempt in 1..=MAX_SLUG_SUFFIX {
            let stem = match attempt {
                1 => id.to_owned(),
                n => format!("{id}-{n}"),
            };
            let path = VaultPath::parse(&format!(".attachments/{stem}.{ext}"))?;
            match read_file(&self.root, &path) {
                Ok((_, existing)) if existing == *hash => return Ok((path, false)),
                Ok(_) => continue,
                Err(VaultError::NotFound(_)) => return Ok((path, true)),
                Err(error) => return Err(error),
            }
        }
        Err(VaultError::AlreadyExists(format!(
            ".attachments/{id}.{ext}"
        )))
    }

    fn create(&mut self, path: &VaultPath, draft: &NoteDraft, actor: &Actor) -> Result<RevHash> {
        let markdown = note_markdown(draft, actor)?;
        // The draft's own properties may set a known key, so the result is checked too.
        check_frontmatter(path, &markdown, None)?;
        self.save(path, markdown.as_bytes(), None, actor)
    }

    // The writer and its history; a read-only vault has neither.
    pub(crate) fn writer(&self) -> Result<&VaultWriter> {
        self.writer.as_ref().ok_or(VaultError::ReadOnly)
    }

    // Every change to the vault goes through here, so a read-only vault refuses them all.
    pub(crate) fn writer_mut(&mut self) -> Result<&mut VaultWriter> {
        self.writer.as_mut().ok_or(VaultError::ReadOnly)
    }

    fn commit(&mut self, changes: Vec<Change>, actor: &Actor) -> Result<Vec<Option<RevHash>>> {
        self.commit_with_bin(changes, &BinChange::None, actor)
    }

    // A commit with sync effects at its commit point, then the index brought up to date.
    pub(crate) fn commit_synced(
        &mut self,
        changes: Vec<Change>,
        effects: &SyncEffects,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        let results = self.writer_mut()?.commit_synced(changes, effects, actor)?;
        self.index().refresh(paths)?;
        Ok(results)
    }

    // Brings the index up to date with files a sync server's push changed under its lock.
    pub(crate) fn refresh_index(&mut self, paths: Vec<VaultPath>) -> Result<()> {
        self.index().refresh(paths)
    }

    fn commit_with_bin(
        &mut self,
        changes: Vec<Change>,
        bin: &BinChange,
        actor: &Actor,
    ) -> Result<Vec<Option<RevHash>>> {
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        let results = self.writer_mut()?.commit_with_bin(changes, bin, actor)?;
        self.index().refresh(paths)?;
        Ok(results)
    }

    fn index(&mut self) -> IndexParts<'_> {
        IndexParts {
            indexer: &mut self.indexer,
            attachments: &self.attachments,
        }
    }

    #[cfg(test)]
    fn flush_attachment_index(&self) {
        self.attachments.flush();
    }

    fn read_text(&self, path: &VaultPath) -> Result<(String, RevHash)> {
        read_text(&self.root, path)
    }

    // The note's text once `actor` may make `op` to it and it is still as read at
    // `expected`, checked in the writer's order: POLICY_DENIED before STALE_REV (docs/01 §2).
    // The writer checks both again under its lock.
    fn read_for_edit(
        &self,
        path: &VaultPath,
        op: AgentOp,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<String> {
        let (text, rev) = self.read_text(path)?;
        authorize(actor, op, path, WritePolicy::of_note(path, &text))?;
        if rev != *expected {
            return Err(VaultError::StaleRev {
                path: path.as_str().to_owned(),
                current: rev,
            });
        }
        Ok(text)
    }

    // Every note's path to its shown title.
    fn titles(&self) -> Result<HashMap<String, String>> {
        Ok(self
            .notes()?
            .into_iter()
            .map(|note| (note.path, note.title))
            .collect())
    }

    // The page plus every note in its same-named sub-page folder (docs/01 §1).
    // Whether a folder at `slug` exists, comparing its name case-insensitively as the
    // writer does for files.
    fn has_folder(&self, slug: &str) -> Result<bool> {
        Ok(self.folder_spelling(slug)?.is_some())
    }

    // `path` with its folders as spelled here: a page's folder renamed only in case takes its
    // sub-pages along on one side of sync before the other.
    pub(crate) fn in_folders_here(&self, path: &VaultPath) -> Result<VaultPath> {
        let Some((folder, name)) = path.as_str().rsplit_once('/') else {
            return Ok(path.clone());
        };
        let mut here = String::new();
        for segment in folder.split('/') {
            let slug = format!("{here}{segment}");
            here = self.folder_spelling(&slug)?.unwrap_or(slug) + "/";
        }
        VaultPath::parse(&format!("{here}{name}"))
    }

    // `slug` as its folder on disk spells it, or as given where a folder has that very name.
    fn folder_spelling(&self, slug: &str) -> Result<Option<String>> {
        let (parent, name) = slug.rsplit_once('/').unwrap_or(("", slug));
        let entries = match fs::read_dir(self.root.join(parent)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut other = None;
        for entry in entries {
            let entry = entry?;
            let found = entry.file_name().to_string_lossy().into_owned();
            if fold(&found) != fold(name) || !entry.file_type()?.is_dir() {
                continue;
            }
            if found == name {
                return Ok(Some(slug.to_owned()));
            }
            other = Some(format!("{}{found}", &slug[..slug.len() - name.len()]));
        }
        Ok(other)
    }

    fn moved_pages(&self, from_slug: &str, to_slug: &str) -> Result<Vec<Moved>> {
        let mut pages = vec![Moved {
            from: VaultPath::parse(&format!("{from_slug}.md"))?,
            to: VaultPath::parse(&format!("{to_slug}.md"))?,
        }];
        let mut children = note_files(&self.root, &self.root.join(from_slug))?.notes;
        children.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        for (child, _) in children {
            let rest = &child.as_str()[from_slug.len()..];
            pages.push(Moved {
                to: VaultPath::parse(&format!("{to_slug}{rest}"))?,
                from: child,
            });
        }
        Ok(pages)
    }

    // Each moved page's views file going with it, over one a page left at the new place.
    fn moved_views(&self, moved: &[Moved]) -> Result<Vec<Change<'static>>> {
        self.carried_views(moved, true)
    }

    // Each page's views file written beside its copy, over one left there; `remove` deletes
    // the original, for a move.
    fn carried_views(&self, moved: &[Moved], remove: bool) -> Result<Vec<Change<'static>>> {
        let mut changes = Vec::new();
        for page in moved {
            let (Some(from), Some(to)) = (page.from.views_file(), page.to.views_file()) else {
                continue;
            };
            let Some((bytes, rev)) = self.read_if_there(&from)? else {
                continue;
            };
            changes.push(Change::Write {
                expected: self.read_if_there(&to)?.map(|(_, rev)| rev),
                path: to,
                bytes,
                op: None,
            });
            if remove {
                changes.push(Change::Delete {
                    path: from,
                    expected: rev,
                    op: None,
                });
            }
        }
        Ok(changes)
    }

    // The file at `path` and its rev, or None when there is none.
    pub fn read_if_there(&self, path: &VaultPath) -> Result<Option<(Vec<u8>, RevHash)>> {
        match self.read(path) {
            Ok(file) => Ok(Some(file)),
            Err(VaultError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    // Notes outside the moved set that link to any moved page.
    fn referrers(&self, moved: &[Moved]) -> Result<Vec<VaultPath>> {
        let moved_keys: HashSet<String> = moved.iter().map(|page| page.from.fold_key()).collect();
        let mut seen = HashSet::new();
        let mut referrers = Vec::new();
        for page in moved {
            for path in self.indexer.backlinks(&page.from)? {
                let path = VaultPath::parse(&path)?;
                if !moved_keys.contains(&path.fold_key()) && seen.insert(path.fold_key()) {
                    referrers.push(path);
                }
            }
        }
        Ok(referrers)
    }
}

// Files left out for ending in `.MD` or another case of `.md`, listed with the pages that
// kept their names so the window tells the user how to bring them in.
fn miscased_kept(paths: Vec<String>) -> Vec<Kept> {
    let reason = KeptReason::MiscasedExtension;
    paths
        .into_iter()
        .map(|path| Kept { path, reason })
        .collect()
}

// The index and the attachment queue, borrowed apart from the writer.
struct IndexParts<'a> {
    indexer: &'a mut Indexer,
    attachments: &'a AttachmentIndexer,
}

impl IndexParts<'_> {
    // See `Vault::rescan`.
    fn rescan(&mut self) -> Result<Vec<String>> {
        let report = self.indexer.scan()?;
        // An attachment's title follows the note that embeds it: embeds before the scan
        // cover dropped and deleted ones, embeds after it the added and renamed ones.
        let mut attachments: Vec<VaultPath> = report
            .embeds
            .iter()
            .filter_map(|path| VaultPath::parse(path).ok())
            .collect();
        for path in &report.indexed {
            if let Ok(path) = VaultPath::parse(path) {
                attachments.extend(self.indexer.embedded_attachments(&path)?);
            }
        }
        self.enqueue(attachments);
        let mut changed = [report.indexed, report.removed].concat();
        changed.sort();
        Ok(changed)
    }

    // Brings the files a commit touched up to date.
    fn refresh(&mut self, paths: Vec<VaultPath>) -> Result<()> {
        // Notes first, so an attachment's title can come from its embed. Views files have
        // nothing to index.
        let (notes, mut attachments): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .filter(|path| !path.is_views())
            .partition(VaultPath::is_note);
        for path in &notes {
            // Embeds before and after, so added, renamed and dropped aliases all retitle.
            attachments.extend(self.indexer.embedded_attachments(path)?);
            self.indexer.refresh(path)?;
            attachments.extend(self.indexer.embedded_attachments(path)?);
        }
        self.enqueue(attachments);
        Ok(())
    }

    // As `refresh` for notes renamed in case only, whose old paths are dropped unread.
    fn renamed(&mut self, moved: &[Moved]) -> Result<()> {
        let mut paths: Vec<VaultPath> = moved.iter().map(|page| page.to.clone()).collect();
        for page in moved {
            paths.extend(self.indexer.embedded_attachments(&page.from)?);
            self.indexer.forget(&page.from)?;
        }
        self.refresh(paths)
    }

    // Queues each attachment once for the worker to retitle.
    fn enqueue(&self, attachments: Vec<VaultPath>) {
        let mut queued = HashSet::new();
        for path in attachments {
            if queued.insert(path.clone()) {
                self.attachments.enqueue(path);
            }
        }
    }
}

// Points links at pages the startup pass renamed, under the writer lock it holds.
struct LinkPass<'a, 'b> {
    root: &'a Path,
    index: IndexParts<'a>,
    locked: &'a mut Locked<'b>,
    actor: &'a Actor,
}

impl LinkPass<'_, '_> {
    // Points links at `renames`, those pending in state from this open or an earlier one cut
    // short, over a fresh index: each linking note in its own commit, so one that can't be
    // written holds back no other and is tried again at the next open. Returns the renames
    // some note still links to by the old name; why goes in `skipped`.
    fn point_links(
        &mut self,
        renames: &[LinkRename],
        skipped: &mut Vec<(String, VaultError)>,
    ) -> Result<HashSet<SlugRename>> {
        self.list_referrers(renames)?;
        let mut held = HashSet::new();
        let referrers = self.locked.state().link_referrers()?;
        for rows in referrers.chunk_by(|a, b| a.path == b.path) {
            let path = &rows[0].path;
            let (ids, error) = match self.point_links_in(path, renames, rows) {
                Ok(None) => continue,
                Ok(Some((current, left))) => {
                    let path = path.clone();
                    (left, VaultError::StaleRev { path, current })
                }
                Err(error) => (rows.iter().map(|row| row.rename).collect(), error),
            };
            let slugs = renames.iter().filter(|link| ids.contains(&link.id));
            held.extend(slugs.map(|link| link.slug.clone()));
            skipped.push((path.clone(), error));
        }
        Ok(held)
    }

    // Lists the notes linking to renames not yet listed, at their indexed versions, in one
    // transaction, so a crash leaves each rename listed whole or not at all.
    fn list_referrers(&mut self, renames: &[LinkRename]) -> Result<()> {
        let unlisted: Vec<&LinkRename> = renames.iter().filter(|link| !link.listed).collect();
        if unlisted.is_empty() {
            return Ok(());
        }
        let revs = self.index.indexer.note_revs()?;
        let mut listed = Vec::new();
        for link in unlisted {
            let referrers = self.index.indexer.backlinks_under(&link.slug.from)?;
            let referrers = referrers
                .into_iter()
                .filter_map(|path| Some((path.clone(), revs.get(&path)?.clone())))
                .collect();
            listed.push((link.id, referrers));
        }
        self.locked.state().list_referrers(&listed)
    }

    // Points one note's links; done with it once they are, or it is gone or changed since it
    // was listed. A note changed since keeps those links as they are, as the user may have
    // changed them: only renames it was listed for at its current version apply. Returns its
    // version and the renames listed at an older one it still links to by the old name.
    fn point_links_in(
        &mut self,
        path: &str,
        renames: &[LinkRename],
        rows: &[LinkReferrer],
    ) -> Result<Option<(RevHash, Vec<i64>)>> {
        let read = VaultPath::parse(path).and_then(|note| Ok((read_text(self.root, &note)?, note)));
        let ((text, rev), note) = match read {
            Ok(read) => read,
            Err(VaultError::NotFound(_) | VaultError::PathInvalid { .. }) => {
                self.locked.state().drop_referrer(path)?;
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let listed_at = |link: &LinkRename| rows.iter().find(|row| row.rename == link.id);
        let stale: Vec<&LinkRename> = renames
            .iter()
            .filter(|link| listed_at(link).is_some_and(|row| row.hash != rev))
            .collect();
        // Renames it was listed for at this version, in pass order, and those of sub-pages
        // under one of them, listed under the page's new name, so its links get both.
        let mut applied: Vec<&SlugRename> = Vec::new();
        for link in renames {
            let follows = || {
                let under = |prev: &&SlugRename| {
                    renamed_slug(&link.slug.from, &prev.to, &prev.to).is_some()
                };
                applied.iter().any(under)
            };
            let applies = match listed_at(link) {
                Some(row) => row.hash == rev,
                None => follows(),
            };
            if applies {
                applied.push(&link.slug);
            }
        }
        let (text, rev, wrote) = match rewrite_body(&text, |slug| renamed_by(&applied, slug)) {
            Some(text) => {
                // A write failing after its journal entry fails again at every open, keeping
                // the vault shut; this pass was not asked for, so a note that looks
                // unwritable is left.
                check_writable(&note.to_fs_path(self.root))?;
                let change = Change::Write {
                    path: note.clone(),
                    bytes: text.clone().into_bytes(),
                    expected: Some(rev),
                    op: Some(AgentOp::MoveReferrer),
                };
                self.locked.commit(vec![change], self.actor)?;
                let rev = RevHash::of(text.as_bytes());
                (text, rev, true)
            }
            None => (text, rev, false),
        };
        // A crash before this leaves the note listed: its links, already pointed, end it.
        self.locked.state().drop_referrer(path)?;
        if wrote {
            self.index.refresh(vec![note])?;
        }
        // Said only while old names are left, not after this pass's own write.
        let left: Vec<i64> = stale
            .iter()
            .filter(|link| rewrite_body(&text, |slug| renamed_by(&[&link.slug], slug)).is_some())
            .map(|link| link.id)
            .collect();
        Ok((!left.is_empty()).then_some((rev, left)))
    }
}

// A link's slug after `renames`, each in turn, so a link into a renamed page's renamed
// sub-page gets both; `None` if none applies.
fn renamed_by(renames: &[&SlugRename], slug: &str) -> Option<String> {
    renames.iter().fold(None, |renamed: Option<String>, moved| {
        let slug = renamed.as_deref().unwrap_or(slug);
        let found = match moved.exact {
            true => renamed_exactly(slug, &moved.from, &moved.to),
            false => renamed_slug(slug, &moved.from, &moved.to),
        };
        found.or(renamed)
    })
}

fn read_text(root: &Path, path: &VaultPath) -> Result<(String, RevHash)> {
    let (bytes, rev) = read_file(root, path)?;
    Ok((utf8(&bytes)?.to_owned(), rev))
}

// A read-only vault's index file: in its own folder of `index_cache`, named by a hash of its
// path, so the same vault finds it again. Other vaults' folders there are removed.
fn read_only_index(root: &Path, index_cache: &Path) -> Result<PathBuf> {
    let hash = RevHash::of(root.as_os_str().as_encoded_bytes());
    let name = &hash.as_str()[..READ_ONLY_INDEX_NAME_LEN];
    clear_index_cache(index_cache, Some(name));
    let folder = index_cache.join(name);
    fs::create_dir_all(&folder)?;
    Ok(folder.join(INDEX_FILE))
}

// Removes the indexes in `index_cache`, but `keep`'s. A stale one costs only space, so a
// failure here never stops a vault opening.
fn clear_index_cache(index_cache: &Path, keep: Option<&str>) {
    let Ok(entries) = fs::read_dir(index_cache) else {
        return;
    };
    for entry in entries.flatten() {
        if keep.is_none_or(|keep| entry.file_name() != keep) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error).into())
}

fn rewrite_body(text: &str, rename: impl Fn(&str) -> Option<String>) -> Option<String> {
    with_body(text, |body| rewrite_links(body, rename))
}

// The note with its body as `rewrite` makes it, frontmatter and review block kept; `None`
// if `rewrite` changes nothing.
fn with_body(text: &str, rewrite: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    let envelope = Envelope::split(text);
    let body = rewrite(envelope.body)?;
    Some(
        Envelope {
            body: &body,
            ..envelope
        }
        .assemble(),
    )
}

// Maps a link slug at or under `from` to the same place under `to`.
fn renamed_slug(slug: &str, from: &str, to: &str) -> Option<String> {
    let (slug_key, from_key) = (fold(slug), fold(from));
    if slug_key == from_key {
        return Some(to.to_owned());
    }
    if slug_key.starts_with(&format!("{from_key}/")) {
        return slug.get(from.len()..).map(|rest| format!("{to}{rest}"));
    }
    None
}

// As `renamed_slug`, matching only `from`'s own spelling (in NFC), not other cases.
fn renamed_exactly(slug: &str, from: &str, to: &str) -> Option<String> {
    let (slug, from): (String, String) = (slug.nfc().collect(), from.nfc().collect());
    if slug == from {
        return Some(to.to_owned());
    }
    let rest = slug.strip_prefix(&from)?.strip_prefix('/')?;
    Some(format!("{to}/{rest}"))
}

// Whether `file` and its folder look writable, an error saying why not; only writing knows.
fn check_writable(file: &Path) -> Result<()> {
    fs::OpenOptions::new().write(true).open(file)?;
    Ok(check_folder_writable(file.parent().unwrap_or(file))?)
}

// `<id>.<ext>`: how an embed or a `cover` names a file in `.attachments`.
fn attachment_name(path: &VaultPath) -> &str {
    path.segments().last().unwrap_or_default()
}

// The `<id>` and `<ext>` of the first slot `attachment_slot` tries for bytes hashed as `hash`.
pub(crate) fn attachment_id<'h>(
    hash: &'h RevHash,
    bytes: &[u8],
    name: Option<&str>,
) -> (&'h str, String) {
    (
        &hash.as_str()[..ID_LEN],
        FileKind::sniff(bytes).extension(name),
    )
}

// The file `attachment_slot` gave, to write with its note unless the slot already holds it.
fn new_file<'b>(path: &VaultPath, is_new: bool, bytes: &'b [u8]) -> Vec<(VaultPath, &'b [u8])> {
    match is_new {
        true => vec![(path.clone(), bytes)],
        false => Vec::new(),
    }
}

pub(crate) fn slug_of(path: &VaultPath) -> &str {
    path.as_str().strip_suffix(".md").unwrap_or(path.as_str())
}

// The page a Bin batch's file belongs to: a page's own slug, or a views file's page.
fn binned_slug(path: &VaultPath) -> &str {
    path.as_str()
        .strip_suffix(VIEWS_SUFFIX)
        .unwrap_or_else(|| slug_of(path))
}

// The file name without `.md`.
fn file_stem(path: &VaultPath) -> &str {
    let slug = slug_of(path);
    slug.rsplit('/').next().unwrap_or(slug)
}

// The note with its frontmatter `title` set; a note whose frontmatter cannot be read keeps
// its text, so its title follows its heading or file name instead.
fn retitled(text: &str, title: &str) -> String {
    let envelope = Envelope::split(text);
    if envelope.has_unreadable_frontmatter() {
        return text.to_owned();
    }
    let block = envelope.frontmatter.unwrap_or_default();
    match edit_frontmatter(block, &[("title", Some(Value::String(title.to_owned())))]) {
        Ok(frontmatter) => Envelope {
            frontmatter: Some(&frontmatter),
            ..envelope
        }
        .assemble(),
        // Its file name still tells the copy apart.
        Err(_) => text.to_owned(),
    }
}

// The note at `path` with frontmatter keys set (`Some`) or removed (`None`):
// FRONTMATTER_INVALID when its frontmatter can't be changed safely, and rejected when an
// edit gives a known key the wrong shape (docs/01 §2).
fn with_properties(
    path: &VaultPath,
    text: &str,
    edits: &[(&str, Option<Value>)],
) -> Result<String> {
    let envelope = Envelope::split(text);
    if envelope.has_unreadable_frontmatter() {
        return Err(VaultError::FrontmatterInvalid);
    }
    let block = envelope.frontmatter.unwrap_or_default();
    let edited = with_frontmatter(&edit_frontmatter(block, edits)?, &text[block.len()..]);
    check_frontmatter(path, &edited, Some(text))?;
    Ok(edited)
}

// The folder holding `parent`'s sub-pages: its path without `.md` (docs/01 §1).
fn sub_page_folder(parent: &VaultPath) -> Result<&str> {
    if !parent.is_note() {
        return Err(VaultError::PathInvalid {
            path: parent.as_str().to_owned(),
            reason: "only a note can hold sub-pages",
        });
    }
    Ok(slug_of(parent))
}

// `<folder>/<slug>.md` for a title, then with `-2`, `-3`, … appended to the slug.
fn titled_paths<'a>(folder: &'a str, title: &str) -> impl Iterator<Item = Result<VaultPath>> + 'a {
    numbered_paths(folder, slugify(title))
}

// `<folder>/<base>.md`, then with `-2`, `-3`, … appended to `base`.
fn numbered_paths(folder: &str, base: String) -> impl Iterator<Item = Result<VaultPath>> + '_ {
    (1..=MAX_SLUG_SUFFIX).map(move |attempt| {
        let name = match attempt {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        };
        let joined = match folder {
            "" => name,
            folder => format!("{folder}/{name}"),
        };
        VaultPath::parse(&format!("{joined}.md"))
    })
}

// Every name `titled_paths` tries is taken.
fn taken(folder: &str, title: &str) -> VaultError {
    VaultError::AlreadyExists(format!("{folder}/{}", slugify(title)))
}

// Inserts `block` as its own blank-separated block:
// - At the first block boundary at or after body line `at`.
// - Never inside a code fence, list or paragraph.
fn insert_block(text: &str, at: Option<usize>, block: &str) -> String {
    let envelope = Envelope::split(text);
    let lines: Vec<&str> = envelope.body.split_inclusive('\n').collect();
    let blank_outside_code: HashSet<usize> = code_free_lines(envelope.body)
        .into_iter()
        .filter(|(_, line)| line.trim().is_empty())
        .map(|(offset, _)| offset)
        .collect();
    let starts: Vec<usize> = lines
        .iter()
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some(start)
        })
        .collect();
    let is_boundary =
        |i: usize| i == 0 || i == lines.len() || blank_outside_code.contains(&starts[i - 1]);
    let at = at.unwrap_or(lines.len()).min(lines.len());
    let at = (at..=lines.len())
        .find(|&i| is_boundary(i))
        .unwrap_or(lines.len());
    let (before, after) = lines.split_at(at);
    let is_text = |line: &&str| !line.trim().is_empty();

    // A closing fence without a newline would swallow the block.
    let frontmatter = envelope.frontmatter.map(|fence| {
        if fence.ends_with('\n') {
            fence.to_owned()
        } else {
            format!("{fence}\n")
        }
    });
    let mut body = before.concat();
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    if before.last().is_some_and(is_text) {
        body.push('\n');
    }
    body.push_str(block);
    body.push('\n');
    if after.first().is_some_and(is_text) {
        body.push('\n');
    }
    body.push_str(&after.concat());
    Envelope {
        frontmatter: frontmatter.as_deref(),
        body: &body,
        review: envelope.review,
    }
    .assemble()
}

fn is_kebab(slug: &str) -> bool {
    !slug.is_empty()
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// Lowercase words joined by hyphens; keeps non-Latin letters so CJK titles stay readable.
pub(crate) fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            if slug.len() + c.len_utf8() > MAX_SLUG_BYTES {
                break;
            }
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    match slug {
        "" => "untitled".to_owned(),
        slug => slug.to_owned(),
    }
}

pub(crate) fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Percent-encodes what cannot appear inside a `<...>` link destination (CommonMark).
fn link_destination(url: &str) -> String {
    let mut encoded = String::with_capacity(url.len());
    for c in url.trim().chars() {
        match c {
            '<' | '>' | '\\' => encoded.push_str(&format!("%{:02X}", c as u32)),
            c if c.is_whitespace() || c.is_control() => {
                let mut bytes = [0; 4];
                for byte in c.encode_utf8(&mut bytes).bytes() {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            c => encoded.push(c),
        }
    }
    encoded
}

fn note_markdown(draft: &NoteDraft, actor: &Actor) -> Result<String> {
    let author = match actor.kind {
        ActorKind::Agent => "agent",
        ActorKind::Human | ActorKind::Sync | ActorKind::Outside => "human",
    };
    let mut frontmatter = Mapping::new();
    let fields = [
        ("title", Some(draft.title.as_str())),
        ("type", draft.note_type.as_deref()),
        ("status", Some("active")),
        ("author", Some(author)),
        ("write_policy", Some("hybrid")),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            frontmatter.insert(Value::from(key), Value::from(value));
        }
    }
    if !draft.tags.is_empty() {
        let tags = draft
            .tags
            .iter()
            .map(|tag| Value::from(tag.as_str()))
            .collect();
        frontmatter.insert(Value::from("tags"), Value::Sequence(tags));
    }
    for (key, value) in &draft.properties {
        frontmatter.insert(key.clone(), value.clone());
    }
    // Written as a property edit would write them, so times are quoted (docs/01 §7).
    let edits: Vec<(&str, Option<Value>)> = frontmatter
        .iter()
        .filter_map(|(key, value)| Some((key.as_str()?, Some(value.clone()))))
        .collect();
    let block = edit_frontmatter("", &edits)?;
    let body = draft.body.trim_end_matches('\n');
    Ok(match body {
        "" => block,
        body => format!("{block}{body}\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::attachment_text::tests::pdf_with_pages;
    use crate::notes::diff::DiffKind;
    use crate::notes::portable::Renamed;

    fn open(root: &Path) -> Vault {
        Vault::open_with(root, TextExtractor::InProcess, &index_cache(root)).unwrap()
    }

    // Beside the vault, never inside it, and one per test.
    fn index_cache(root: &Path) -> PathBuf {
        let mut name = root.as_os_str().to_owned();
        name.push("-index");
        name.into()
    }

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let vault = open(dir.path());
        (dir, vault)
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn agent() -> Actor {
        Actor::new("me", ActorKind::Agent)
    }

    fn sync() -> Actor {
        Actor::new("server", ActorKind::Sync)
    }

    fn draft(title: &str, body: &str) -> NoteDraft {
        NoteDraft {
            title: title.to_owned(),
            note_type: None,
            body: body.to_owned(),
            tags: Vec::new(),
            properties: Mapping::new(),
        }
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&note(path)).unwrap().0).unwrap()
    }

    fn put(vault: &mut Vault, path: &str, body: &str, policy: &str) -> RevHash {
        let markdown = format!("---\ntitle: T\nwrite_policy: {policy}\n---\n{body}");
        vault
            .save(&note(path), markdown.as_bytes(), None, &human())
            .unwrap()
    }

    #[test]
    fn notes_history_has_not_seen_are_found_without_reading_them_and_taken_in() {
        let dir = tempfile::tempdir().unwrap();
        // Written before the app ever opened the vault.
        fs::write(dir.path().join("old.md"), "# Old\n").unwrap();
        let mut vault = open(dir.path());
        assert_eq!(vault.unadopted().unwrap(), vec!["old.md"]);
        vault
            .adopt_external(&vault.unadopted().unwrap(), "me")
            .unwrap();
        assert!(vault.unadopted().unwrap().is_empty());

        // Edited and deleted by other apps, here while the app was closed.
        let kept = put(&mut vault, "kept.md", "Mine\n", "hybrid");
        put(&mut vault, "gone.md", "Gone\n", "hybrid");
        drop(vault);
        fs::write(dir.path().join("kept.md"), "Theirs\n").unwrap();
        fs::remove_file(dir.path().join("gone.md")).unwrap();
        let mut vault = open(dir.path());
        let pending = vault.unadopted().unwrap();
        assert_eq!(pending, vec!["kept.md", "gone.md"]);
        assert!(vault.adopt_external(&pending, "me").unwrap().is_empty());
        assert!(vault.unadopted().unwrap().is_empty());

        let history = vault.history(&note("kept.md")).unwrap();
        assert_eq!(history[0].actor, ActorKind::Outside);
        let before = vault.note_version(&note("kept.md"), &kept).unwrap();
        assert!(String::from_utf8(before).unwrap().ends_with("Mine\n"));
        // The deleted page restores from the Bin.
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.restore_binned(batch, &human()).unwrap();
        assert!(text(&vault, "gone.md").ends_with("Gone\n"));
    }

    #[test]
    fn tracking_commits_lists_only_the_paths_its_work_wrote() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "a.md", "A\n", "hybrid");
        let (moved, committed) = vault.tracking_commits(|vault| {
            put(vault, "c.md", "C\n", "hybrid");
            vault.move_note(&note("a.md"), &note("b.md"), &rev, &agent())
        });
        assert_eq!(moved.unwrap().len(), 1);
        assert_eq!(committed, ["a.md", "b.md", "c.md"]);
        put(&mut vault, "d.md", "D\n", "hybrid");
        let ((), committed) = vault.tracking_commits(|_| ());
        assert!(committed.is_empty());
    }

    // Every file under `dir`, with its bytes, by path.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        files.sort();
        files
    }

    // Writes a file as another app would, folders and all.
    fn outside(root: &Path, path: &str, text: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    // Every file under `dir` outside `.cortex`, as sorted paths from `dir`.
    fn files(dir: &Path) -> Vec<String> {
        let mut files: Vec<String> = snapshot(dir)
            .into_iter()
            .map(|(path, _)| {
                let relative = path.strip_prefix(dir).unwrap();
                let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
                parts.join("/")
            })
            .filter(|path| !path.starts_with(".cortex/"))
            .collect();
        files.sort();
        files
    }

    // A rename whose links were all updated.
    fn renamed(from: &str, to: &str) -> Renamed {
        Renamed {
            from: from.to_owned(),
            to: to.to_owned(),
            links_updated: true,
        }
    }

    // Whether names in `dir` differ by case, as on Linux.
    fn case_sensitive(dir: &Path) -> bool {
        fs::write(dir.join("Probe"), "").unwrap();
        let sensitive = !dir.join("probe").exists();
        fs::remove_file(dir.join("Probe")).unwrap();
        sensitive
    }

    // Only a lowercase `.md` makes a note; others are listed, not renamed.
    #[test]
    fn files_ending_in_another_case_of_md_are_listed_as_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "README.MD", "Read me\n");
        outside(root, "notes/Plan.Md", "Plan\n");
        outside(root, "notes/ok.md", "Ok\n");
        outside(root, ".hidden/x.MD", "Hidden\n");
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        let miscased = |path: &str| Kept {
            path: path.to_owned(),
            reason: KeptReason::MiscasedExtension,
        };
        assert_eq!(
            vault.take_renamed(),
            Renames {
                kept: vec![miscased("README.MD"), miscased("notes/Plan.Md")],
                ..Renames::default()
            },
        );
        assert_eq!(
            files(root),
            vec![".hidden/x.MD", "README.MD", "notes/Plan.Md", "notes/ok.md"]
        );
        let listed: Vec<_> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        assert_eq!(listed, vec!["notes/ok.md"]);
    }

    // Characters Windows forbids can't be written there, so this runs on Unix.
    #[cfg(unix)]
    #[test]
    fn non_portable_pages_are_renamed_with_their_sub_pages_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let index = "See [[Plan: Q3]], [[plan: q3/ok|Ok]] and [[Plan: Q3/Tasks?#Part]].\n";
        outside(root, "index.md", index);
        outside(root, "Plan: Q3.md", "# Plan\n\n[[Plan: Q3/Tasks?]]\n");
        outside(root, "Plan: Q3/Tasks?.md", "Tasks\n");
        outside(root, "Plan: Q3/ok.md", "Ok\n");
        outside(root, "Plan- Q3.md", "Taken\n");
        outside(root, "CON.md", "Console\n");
        outside(root, "Archive|old/x.md", "X\n");
        outside(root, "Junk:/n.txt", "Not a page\n");
        outside(root, "a:b.txt", "Not a page\n");
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(
            files(root),
            vec![
                "Archive-old/x.md",
                "CON_.md",
                "Junk:/n.txt",
                "Plan- Q3-2.md",
                "Plan- Q3-2/Tasks-.md",
                "Plan- Q3-2/ok.md",
                "Plan- Q3.md",
                "a:b.txt",
                "index.md",
            ],
        );
        assert_eq!(
            text(&vault, "index.md"),
            "See [[Plan- Q3-2]], [[Plan- Q3-2/ok|Ok]] and [[Plan- Q3-2/Tasks-#Part]].\n",
        );
        assert_eq!(
            text(&vault, "Plan- Q3-2.md"),
            "# Plan\n\n[[Plan- Q3-2/Tasks-]]\n"
        );
        assert_eq!(text(&vault, "Plan- Q3-2/Tasks-.md"), "Tasks\n");
        assert_eq!(
            vault.take_renamed().renamed,
            vec![
                renamed("Archive|old", "Archive-old"),
                renamed("CON.md", "CON_.md"),
                renamed("Plan: Q3.md", "Plan- Q3-2.md"),
                renamed("Plan- Q3-2/Tasks?.md", "Plan- Q3-2/Tasks-.md"),
            ],
        );
        assert_eq!(vault.take_renamed(), Renames::default());
        let listed: Vec<String> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        assert!(listed.contains(&"Plan- Q3-2/Tasks-.md".to_owned()));
        // The link rewrite is a version like any other, so it can be undone.
        let before = RevHash::of(index.as_bytes());
        let kept = vault.note_version(&note("index.md"), &before).unwrap();
        assert_eq!(kept, index.as_bytes());

        // Nothing is left to rename the next time.
        drop(vault);
        let pages = || {
            let data = root.join(CORTEX_DIR);
            let mut files = snapshot(root);
            files.retain(|(path, _)| !path.starts_with(&data));
            files
        };
        let before = pages();
        let mut vault = open(root);
        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(vault.take_renamed(), Renames::default());
        assert_eq!(pages(), before);
    }

    // Linux names are bytes, so one that isn't UTF-8 can be made there (APFS refuses it).
    #[cfg(target_os = "linux")]
    #[test]
    fn names_that_arent_utf8_are_renamed_and_leave_links_to_others_alone() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let raw = |name: &[u8]| root.join(OsStr::from_bytes(name));
        fs::write(raw(b"caf\xe9.md"), "Page\n").unwrap();
        fs::create_dir(raw(b"caf\xe9")).unwrap();
        fs::write(raw(b"caf\xe9/child.md"), "Child\n").unwrap();
        fs::write(raw(b"caf\xe8.md"), "Twin\n").unwrap();
        // A page truly named with U+FFFD keeps its name and its links.
        outside(root, "caf\u{fffd}.md", "Kept\n");
        outside(root, "links.md", "[[caf\u{fffd}]]\n");
        let mut vault = open(root);
        // The launch history pass has already taken in every note it can name.
        let unadopted = vault.unadopted().unwrap();
        vault.adopt_external(&unadopted, "me").unwrap();

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(
            files(root),
            vec![
                "caf\u{fffd}-2.md",
                "caf\u{fffd}-3.md",
                "caf\u{fffd}-3/child.md",
                "caf\u{fffd}.md",
                "links.md",
            ],
        );
        assert_eq!(text(&vault, "caf\u{fffd}-2.md"), "Twin\n");
        assert_eq!(text(&vault, "caf\u{fffd}-3.md"), "Page\n");
        assert_eq!(text(&vault, "caf\u{fffd}-3/child.md"), "Child\n");
        assert_eq!(text(&vault, "caf\u{fffd}.md"), "Kept\n");
        assert_eq!(text(&vault, "links.md"), "[[caf\u{fffd}]]\n");
        assert_eq!(
            vault.take_renamed().renamed,
            vec![
                renamed("caf\\xE8.md", "caf\u{fffd}-2.md"),
                renamed("caf\\xE9.md", "caf\u{fffd}-3.md"),
            ],
        );
        let listed: Vec<String> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        assert!(listed.contains(&"caf\u{fffd}-3/child.md".to_owned()));
        // The new paths take the pages' versions, so history finds nothing changed.
        vault.rescan().unwrap();
        assert_eq!(vault.unadopted().unwrap(), Vec::<String>::new());
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    // A free lossy form is the new name, reached by way of the stop-over.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_isnt_utf8_takes_its_lossy_form_when_free() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(OsStr::from_bytes(b"caf\xe9.md")), "Page\n").unwrap();
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(files(root), vec!["caf\u{fffd}.md"]);
        assert_eq!(text(&vault, "caf\u{fffd}.md"), "Page\n");
        assert_eq!(
            vault.take_renamed().renamed,
            vec![renamed("caf\\xE9.md", "caf\u{fffd}.md")],
        );
    }

    #[test]
    fn a_long_name_is_cut_and_numbered_past_a_name_taken_in_another_case() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let long = "A".repeat(125);
        let cut = "A".repeat(113);
        outside(root, &format!("{long}.md"), "Long\n");
        outside(root, &format!("{long}/child.md"), "Child\n");
        outside(root, &format!("{}.md", "a".repeat(113)), "Taken\n");
        outside(root, "links.md", &format!("[[{long}/child]]\n"));
        outside(root, "cafe\u{301}.md", "Decomposed\n");
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(text(&vault, &format!("{cut}-2.md")), "Long\n");
        assert_eq!(text(&vault, &format!("{cut}-2/child.md")), "Child\n");
        assert_eq!(text(&vault, "links.md"), format!("[[{cut}-2/child]]\n"));
        assert_eq!(text(&vault, "caf\u{e9}.md"), "Decomposed\n");
        assert_eq!(files(root).len(), 5);
        let taken = format!("{}.md", "a".repeat(113));
        assert_eq!(fs::read_to_string(root.join(taken)).unwrap(), "Taken\n");
    }

    #[test]
    fn a_page_past_240_characters_is_cut_unless_its_folders_leave_no_room() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // 201 characters of folders leave 33 for the name beside `/d.md`, 31 beside `-2`.
        let folders = format!("{}/{}", "a".repeat(100), "b".repeat(100));
        let long = "c".repeat(60);
        outside(root, &format!("{folders}/{long}.md"), "Long\n");
        outside(root, &format!("{folders}/{long}/d.md"), "Child\n");
        outside(root, &format!("{folders}/{}.md", "c".repeat(33)), "Taken\n");
        outside(root, "links.md", &format!("[[{folders}/{long}/d]]\n"));
        // 237 characters of folders leave no room for one with `.md`.
        let deep = format!(
            "{}/{}/{}/zzz.md",
            "x".repeat(100),
            "y".repeat(100),
            "w".repeat(35)
        );
        outside(root, &deep, "Deep\n");
        let mut vault = open(root);

        let skipped = vault.rename_non_portable(&human()).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, deep);
        assert!(matches!(&skipped[0].1, VaultError::PathInvalid { .. }));
        let new = format!("{folders}/{}-2", "c".repeat(31));
        assert_eq!(text(&vault, &format!("{new}.md")), "Long\n");
        // Exactly 240 characters.
        assert_eq!(text(&vault, &format!("{new}/d.md")), "Child\n");
        assert_eq!(text(&vault, "links.md"), format!("[[{new}/d]]\n"));
        let taken = format!("{folders}/{}.md", "c".repeat(33));
        assert_eq!(text(&vault, &taken), "Taken\n");
        assert_eq!(fs::read_to_string(root.join(&deep)).unwrap(), "Deep\n");
        assert_eq!(
            vault.take_renamed(),
            Renames {
                renamed: vec![renamed(
                    &format!("{folders}/{long}.md"),
                    &format!("{new}.md")
                )],
                too_long: vec![deep.clone()],
                // Listed once, as too long.
                kept: Vec::new(),
            },
        );

        // Still left out, and said again, at the next open.
        drop(vault);
        let mut vault = open(root);
        assert_eq!(vault.rename_non_portable(&human()).unwrap().len(), 1);
        assert_eq!(vault.take_renamed().too_long, vec![deep]);
    }

    #[test]
    fn a_deep_page_is_cut_only_as_far_as_its_name_needs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // 232 characters of folders leave 4 for a name with `.md`.
        let folders = format!("{}/{}/{}", "a".repeat(100), "b".repeat(100), "c".repeat(30));
        // Decomposed, as every system can name a file; `?` is never valid on Windows.
        outside(root, &format!("{folders}/xe\u{301}.md"), "Fixed\n");
        let clash = case_sensitive(root);
        if clash {
            outside(root, &format!("{folders}/A.md"), "Upper\n");
            outside(root, &format!("{folders}/a.md"), "Lower\n");
        }
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        // 238 characters.
        assert_eq!(text(&vault, &format!("{folders}/x\u{e9}.md")), "Fixed\n");
        if clash {
            // 239 characters.
            assert_eq!(text(&vault, &format!("{folders}/A.md")), "Upper\n");
            assert_eq!(text(&vault, &format!("{folders}/a-2.md")), "Lower\n");
        }
        assert!(vault.take_renamed().too_long.is_empty());
    }

    #[test]
    fn a_folder_is_cut_to_leave_room_for_its_pages_or_its_pages_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // 201 characters of folders leave 29 for a folder name beside `/Notes.md`.
        let folders = format!("{}/{}", "a".repeat(100), "b".repeat(100));
        let long = "e".repeat(60);
        outside(root, &format!("{folders}/{long}/Notes.md"), "Notes\n");
        // 232 characters leave no room for a folder holding `page-one.md`.
        let deep = format!("{}/{}/{}", "x".repeat(100), "y".repeat(100), "w".repeat(30));
        outside(root, &format!("{deep}/Archive/page-one.md"), "One\n");
        outside(root, &format!("{deep}/Archive/sub/two.md"), "Two\n");
        let mut vault = open(root);

        let skipped = vault.rename_non_portable(&human()).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, format!("{deep}/Archive"));
        // Exactly 240 characters.
        let new = format!("{folders}/{}", "e".repeat(29));
        assert_eq!(text(&vault, &format!("{new}/Notes.md")), "Notes\n");
        assert_eq!(
            vault.take_renamed(),
            Renames {
                renamed: vec![renamed(&format!("{folders}/{long}"), &new)],
                too_long: vec![
                    format!("{deep}/Archive/page-one.md"),
                    format!("{deep}/Archive/sub/two.md"),
                ],
                kept: Vec::new(),
            },
        );
    }

    // Linux names are bytes, so a folder name that isn't UTF-8 can be made there.
    #[cfg(target_os = "linux")]
    #[test]
    fn pages_left_out_under_a_folder_that_isnt_utf8_are_listed_by_its_escaped_name() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // 232 characters leave no room for a folder holding `page-one.md`.
        let deep = format!("{}/{}/{}", "x".repeat(100), "y".repeat(100), "w".repeat(30));
        let folder = root.join(&deep).join(OsStr::from_bytes(b"caf\xe9"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("page-one.md"), "One\n").unwrap();
        // Names below it too.
        let below = folder.join(OsStr::from_bytes(b"na\xefve"));
        fs::create_dir(&below).unwrap();
        fs::write(below.join("page.md"), "Two\n").unwrap();
        fs::write(
            folder.join(OsStr::from_bytes(b"r\xe9sum\xe9.md")),
            "Three\n",
        )
        .unwrap();
        let mut vault = open(root);

        let skipped = vault.rename_non_portable(&human()).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, format!("{deep}/caf\\xE9"));
        let mut too_long = vault.take_renamed().too_long;
        too_long.sort();
        assert_eq!(
            too_long,
            vec![
                format!("{deep}/caf\\xE9/na\\xEFve/page.md"),
                format!("{deep}/caf\\xE9/page-one.md"),
                format!("{deep}/caf\\xE9/r\\xE9sum\\xE9.md"),
            ],
        );
    }

    #[test]
    fn pages_named_alike_but_for_case_keep_the_first_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // A case-insensitive filesystem can't hold both.
        if !case_sensitive(root) {
            return;
        }
        outside(root, "Idea.md", "Upper\n");
        outside(root, "idea.md", "Lower\n");
        outside(root, "idea/child.md", "Child\n");
        outside(root, "Notes.md", "Notes\n");
        outside(root, "notes/x.md", "X\n");
        let links = "[[Idea]], [[idea]], [[idea/child]], [[Notes]] and [[notes/x]]\n";
        outside(root, "links.md", links);
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(text(&vault, "Idea.md"), "Upper\n");
        assert_eq!(text(&vault, "idea-2.md"), "Lower\n");
        assert_eq!(text(&vault, "idea-2/child.md"), "Child\n");
        assert_eq!(text(&vault, "Notes/x.md"), "X\n");
        // Only links spelled as the renamed page follow it.
        assert_eq!(
            text(&vault, "links.md"),
            "[[Idea]], [[idea-2]], [[idea-2/child]], [[Notes]] and [[notes/x]]\n",
        );
        assert_eq!(
            vault.take_renamed().renamed,
            vec![renamed("idea.md", "idea-2.md")],
        );
    }

    #[test]
    fn a_folder_spelled_otherwise_than_its_page_takes_the_pages_name_on_opening() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "Step.md", "# Step\n");
        outside(root, "step/deep.md", "# Deep\n");
        outside(root, "step/Deep/last.md", "# Last\n");
        outside(root, "step/deep.views.yaml", "views:\n- name: A\n");
        // Holding no page, it is no part of the vault.
        outside(root, "Trip.md", "# Trip\n");
        outside(root, "trip/photo.png", "Photo\n");
        let mut vault = open(root);

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(
            files(root),
            vec![
                "Step.md",
                "Step/deep.md",
                "Step/deep.views.yaml",
                "Step/deep/last.md",
                "Trip.md",
                "trip/photo.png",
            ],
        );
        assert_eq!(vault.take_renamed(), Renames::default());
        let sub_pages = |vault: &Vault, page: &str| -> Vec<String> {
            let listed = vault.sub_pages(&note(page)).unwrap();
            listed.notes.into_iter().map(|note| note.path).collect()
        };
        assert_eq!(sub_pages(&vault, "Step.md"), ["Step/deep.md"]);
        assert_eq!(sub_pages(&vault, "Step/deep.md"), ["Step/deep/last.md"]);
        drop(vault);
        assert!(!open(root).non_portable);
    }

    // Parted from their page by a `-2`, its sub-pages would be out of its reach for good.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_take_its_pages_name_keeps_its_own() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "plan/Step.md", "# Step\n");
        outside(root, "plan/step/deep.md", "# Deep\n");
        let mut vault = open(root);
        let allow = |mode| {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(root.join("plan"), mode).unwrap();
        };
        allow(0o555);
        // Root ignores the mode bits, so there nothing is refused.
        let writable = fs::write(root.join("plan/probe"), "").is_ok();
        let skipped = (!writable).then(|| vault.rename_non_portable(&human()).unwrap());
        allow(0o755);
        let Some(skipped) = skipped else { return };

        let skipped: Vec<String> = skipped.into_iter().map(|(path, _)| path).collect();
        assert_eq!(skipped, ["plan/step"]);
        assert_eq!(files(root), vec!["plan/Step.md", "plan/step/deep.md"]);
        assert_eq!(vault.take_renamed(), Renames::default());
    }

    // Characters Windows forbids can't be written there, so this runs on Unix.
    #[cfg(unix)]
    #[test]
    fn startup_renames_are_recorded_as_the_humans_moves() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // A case-insensitive filesystem can't hold both.
        if !case_sensitive(root) {
            return;
        }
        outside(root, "Idea.md", "Upper\n");
        outside(root, "idea.md", "Lower\n");
        outside(root, "idea/child.md", "Child\n");
        outside(root, "a:b.md", "Colon\n");
        let mut vault = open(root);
        // The launch history pass has already taken in every note it can name.
        let unadopted = vault.unadopted().unwrap();
        vault.adopt_external(&unadopted, "me").unwrap();

        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        let moves = |path: &str| -> Vec<(ActorKind, Option<RevHash>)> {
            let history = vault.history(&note(path)).unwrap();
            history
                .into_iter()
                .map(|e| (e.actor, e.replaced_by))
                .collect()
        };
        assert_eq!(moves("idea.md"), vec![(ActorKind::Human, None)]);
        assert_eq!(moves("idea/child.md"), vec![(ActorKind::Human, None)]);
        for new in ["idea-2.md", "idea-2/child.md", "a-b.md", "Idea.md"] {
            assert!(moves(new).is_empty(), "{new}");
        }
        // Nothing is left for the history pass to take in as another app's doing.
        vault.rescan().unwrap();
        assert!(vault.unadopted().unwrap().is_empty());
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_note_whose_links_cannot_be_updated_holds_back_no_other_nor_the_next_open() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "a:b.md", "Page\n");
        outside(root, "top.md", "[[a:b]]\n");
        outside(root, "ro/ref.md", "[[a:b]]\n");
        outside(root, "c:d.md", "Unlinked\n");
        let locked = root.join("ro");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        // Root may write anyway, so there is nothing to test.
        let writable = fs::write(locked.join("probe"), "").is_ok();
        let mut vault = open(root);
        let skipped = (!writable).then(|| vault.rename_non_portable(&human()).unwrap());
        let Some(skipped) = skipped else {
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        };

        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "ro/ref.md");
        assert!(
            matches!(&skipped[0].1, VaultError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(text(&vault, "top.md"), "[[a-b]]\n");
        assert_eq!(text(&vault, "ro/ref.md"), "[[a:b]]\n");
        let mut held_back = renamed("a:b.md", "a-b.md");
        held_back.links_updated = false;
        assert_eq!(
            vault.take_renamed().renamed,
            vec![held_back, renamed("c:d.md", "c-d.md")],
        );
        drop(vault);
        let reopened = Vault::open_with(root, TextExtractor::InProcess, &index_cache(root));
        // Tried again at every open, skipped while it still looks unwritable.
        let mut vault = reopened.unwrap();
        let skipped = vault.rename_non_portable(&human()).unwrap();
        let paths: Vec<_> = skipped.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(paths, ["ro/ref.md"]);
        assert_eq!(text(&vault, "ro/ref.md"), "[[a:b]]\n");
        assert_eq!(vault.take_renamed(), Renames::default());
        drop(vault);

        // Writable again, its links follow at the next open, once.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        let mut vault = open(root);
        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(text(&vault, "ro/ref.md"), "[[a-b]]\n");
        assert_eq!(text(&vault, "top.md"), "[[a-b]]\n");
        assert_eq!(vault.take_renamed(), Renames::default());
        let backlinks = vault.backlinks(&note("a-b.md")).unwrap();
        assert_eq!(backlinks, ["ro/ref.md", "top.md"]);
        drop(vault);
        outside(root, "ro/ref.md", "[[a:b]] typed again\n");
        let mut vault = open(root);
        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(text(&vault, "ro/ref.md"), "[[a:b]] typed again\n");
    }

    // Opens the vault at `root` and renames its pages, as a launch does.
    fn launch(root: &Path) -> (Vault, Vec<(String, VaultError)>) {
        let mut vault = open(root);
        let skipped = vault.rename_non_portable(&human()).unwrap();
        (vault, skipped)
    }

    // Leaves `ro/ref.md`'s link to `a:b` pending, as a launch that found it unwritable does;
    // false if the folder can be written anyway (as root).
    #[cfg(unix)]
    fn held_back_link(root: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;

        outside(root, "a:b.md", "Page\n");
        outside(root, "ro/ref.md", "[[a:b]]\n");
        let locked = root.join("ro");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        let writable = fs::write(locked.join("probe"), "").is_ok();
        if !writable {
            launch(root);
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        !writable
    }

    #[cfg(unix)]
    #[test]
    fn a_held_back_link_the_user_changed_since_is_left_as_they_wrote_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        if !held_back_link(root) {
            return;
        }
        outside(root, "ro/ref.md", "[[a:b]] is still the one I mean\n");

        let (vault, skipped) = launch(root);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "ro/ref.md");
        assert!(matches!(&skipped[0].1, VaultError::StaleRev { .. }));
        assert_eq!(
            text(&vault, "ro/ref.md"),
            "[[a:b]] is still the one I mean\n"
        );
        // Said once: nothing is pending after that.
        drop(vault);
        assert!(launch(root).1.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_held_back_link_the_user_changed_since_is_named_even_as_a_newer_rename_follows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        if !held_back_link(root) {
            return;
        }
        outside(root, "ro/ref.md", "[[a:b]] and [[c:d]]\n");
        outside(root, "c:d.md", "Page\n");

        let (mut vault, skipped) = launch(root);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "ro/ref.md");
        assert!(matches!(&skipped[0].1, VaultError::StaleRev { .. }));
        assert_eq!(text(&vault, "ro/ref.md"), "[[a:b]] and [[c-d]]\n");
        assert_eq!(
            vault.take_renamed().renamed,
            vec![renamed("c:d.md", "c-d.md")],
        );
        drop(vault);
        assert!(launch(root).1.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_typed_after_a_held_back_rename_is_left_as_typed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        if !held_back_link(root) {
            return;
        }
        // Typed after the held-back rename, so not listed for it.
        outside(root, "top.md", "[[a:b]] and [[c:d]]\n");
        outside(root, "c:d.md", "Page\n");

        let (vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(text(&vault, "top.md"), "[[a:b]] and [[c-d]]\n");
        assert_eq!(text(&vault, "ro/ref.md"), "[[a-b]]\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_held_back_link_the_user_pointed_already_is_done_quietly() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        if !held_back_link(root) {
            return;
        }
        // As the user would, or this pass's own write before a crash.
        outside(root, "ro/ref.md", "[[a-b]]\n");

        let (vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(text(&vault, "ro/ref.md"), "[[a-b]]\n");
    }

    // Opens the vault at `root` and commits its startup renames, then stops before pointing
    // any link, as a crash would.
    fn rename_then_stop(root: &Path) {
        let mut vault = open(root);
        let base = vault.root().to_path_buf();
        let writer = vault.writer.as_mut().unwrap();
        writer
            .locked(|locked| {
                let rename = &mut |moves: &[Move], link: Option<&SlugRename>| {
                    locked.rename(moves, link, &human())
                };
                assert!(
                    portable::rename_non_portable(&base, rename)
                        .skipped
                        .is_empty()
                );
                Ok(())
            })
            .unwrap();
    }

    // A name past 120 bytes is renamed on every OS, so this runs on Windows too.
    #[test]
    fn links_left_at_an_over_long_names_old_name_by_a_crash_are_caught_up_at_the_next_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (long, cut) = ("p".repeat(125), "p".repeat(113));
        outside(
            root,
            "index.md",
            &format!("[[{long}]] and [[{long}/child#Part]]\n"),
        );
        outside(root, &format!("{long}.md"), "# Plan\n");
        outside(root, &format!("{long}/child.md"), "Child\n");
        rename_then_stop(root);
        assert_eq!(
            files(root),
            [
                "index.md".to_owned(),
                format!("{cut}.md"),
                format!("{cut}/child.md"),
            ]
        );

        let (mut vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "index.md"),
            format!("[[{cut}]] and [[{cut}/child#Part]]\n")
        );
        assert_eq!(vault.take_renamed(), Renames::default());
        drop(vault);
        // Caught up once: the next open changes nothing.
        let (vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "index.md"),
            format!("[[{cut}]] and [[{cut}/child#Part]]\n")
        );
    }

    // A note with Windows' read-only attribute holds back its links until it is cleared.
    #[cfg(windows)]
    #[test]
    fn a_read_only_referrer_holds_back_its_links_until_writable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (long, cut) = ("p".repeat(125), "p".repeat(113));
        outside(root, &format!("{long}.md"), "Page\n");
        outside(root, "ref.md", &format!("[[{long}]]\n"));
        outside(root, "top.md", &format!("[[{long}]]\n"));
        let set_read_only = |read_only: bool| {
            let file = root.join("ref.md");
            let mut permissions = fs::metadata(&file).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(read_only);
            fs::set_permissions(&file, permissions).unwrap();
        };
        set_read_only(true);

        let (mut vault, skipped) = launch(root);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "ref.md");
        assert!(
            matches!(&skipped[0].1, VaultError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(text(&vault, "ref.md"), format!("[[{long}]]\n"));
        assert_eq!(text(&vault, "top.md"), format!("[[{cut}]]\n"));
        let mut held_back = renamed(&format!("{long}.md"), &format!("{cut}.md"));
        held_back.links_updated = false;
        assert_eq!(vault.take_renamed().renamed, vec![held_back]);
        drop(vault);

        set_read_only(false);
        let (vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(text(&vault, "ref.md"), format!("[[{cut}]]\n"));
    }

    // Characters Windows forbids can't be written there, so this runs on Unix.
    #[cfg(unix)]
    #[test]
    fn links_left_at_old_names_by_a_crash_after_the_renames_are_caught_up_at_the_next_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(
            root,
            "index.md",
            "[[Plan: Q3]] and [[Plan: Q3/Tasks?#Part]]\n",
        );
        outside(root, "Plan: Q3.md", "# Plan\n");
        outside(root, "Plan: Q3/Tasks?.md", "Tasks\n");
        rename_then_stop(root);
        assert_eq!(
            files(root),
            ["Plan- Q3.md", "Plan- Q3/Tasks-.md", "index.md"]
        );

        let (mut vault, skipped) = launch(root);
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "index.md"),
            "[[Plan- Q3]] and [[Plan- Q3/Tasks-#Part]]\n"
        );
        // Those renames were the cut-short open's, so this one lists none.
        assert_eq!(vault.take_renamed(), Renames::default());
        // The rewrite is the human's, as at any startup rename.
        let history = vault.history(&note("index.md")).unwrap();
        assert_eq!(history[0].actor, ActorKind::Human);
        drop(vault);

        // Caught up once: the next open changes nothing.
        let before = snapshot(root);
        assert!(launch(root).1.is_empty());
        let unchanged = |(path, _): &(PathBuf, Vec<u8>)| !path.starts_with(root.join(CORTEX_DIR));
        let after: Vec<_> = snapshot(root).into_iter().filter(unchanged).collect();
        let before: Vec<_> = before.into_iter().filter(unchanged).collect();
        assert_eq!(after, before);
    }

    #[cfg(unix)]
    #[test]
    fn a_page_that_cannot_be_renamed_keeps_its_name_and_says_why() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "locked/a:b.md", "Kept\n");
        outside(root, "c:d.md", "Renamed\n");
        let locked = root.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        // Root may write anyway, so there is nothing to test.
        let writable = fs::write(locked.join("probe"), "").is_ok();
        let mut vault = open(root);
        let skipped = (!writable).then(|| vault.rename_non_portable(&human()).unwrap());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        let Some(skipped) = skipped else {
            return;
        };

        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "locked/a:b.md");
        assert!(
            matches!(&skipped[0].1, VaultError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(fs::read_to_string(locked.join("a:b.md")).unwrap(), "Kept\n");
        let renames = vault.take_renamed();
        assert_eq!(renames.renamed, vec![renamed("c:d.md", "c-d.md")]);
        assert_eq!(
            renames.kept,
            vec![Kept {
                path: "locked/a:b.md".to_owned(),
                reason: KeptReason::NoPermission,
            }],
        );
    }

    // Characters Windows forbids can't be written there, so this runs on Unix.
    #[cfg(unix)]
    #[test]
    fn a_page_with_every_portable_name_taken_is_listed_as_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        outside(root, "a:b.md", "Kept\n");
        outside(root, "a-b.md", "Taken\n");
        for n in 2..=MAX_SLUG_SUFFIX {
            outside(root, &format!("a-b-{n}.md"), "Taken\n");
        }
        let mut vault = open(root);

        let skipped = vault.rename_non_portable(&human()).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(text(&vault, "a-b.md"), "Taken\n");
        assert_eq!(
            vault.take_renamed(),
            Renames {
                kept: vec![Kept {
                    path: "a:b.md".to_owned(),
                    reason: KeptReason::NoFreeName,
                }],
                ..Renames::default()
            },
        );
        // Said again at the next open, while it still keeps the name.
        drop(vault);
        let (mut vault, _) = launch(root);
        assert_eq!(vault.take_renamed().kept.len(), 1);
    }

    // Only Windows refuses to move a file another app holds open.
    #[cfg(windows)]
    #[test]
    fn a_page_held_open_by_another_app_is_listed_as_kept() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let long = "p".repeat(125);
        outside(root, &format!("{long}.md"), "Held\n");
        // Shares reading only, so it can't be moved meanwhile.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(root.join(format!("{long}.md")))
            .unwrap();

        let (mut vault, skipped) = launch(root);
        assert_eq!(skipped.len(), 1);
        assert_eq!(
            vault.take_renamed().kept,
            vec![Kept {
                path: format!("{long}.md"),
                reason: KeptReason::InUse,
            }],
        );
        drop(held);
    }

    #[test]
    fn opening_records_the_format_once() {
        let (dir, vault) = setup();
        let marker = dir.path().join(".cortex/vault.json");
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            "{ \"format\": 1, \"storage\": \"local\" }\n",
        );
        assert!(!vault.is_read_only());
        drop(vault);
        fs::write(&marker, "{\"format\":1}").unwrap();
        drop(open(dir.path()));
        assert_eq!(fs::read_to_string(&marker).unwrap(), "{\"format\":1}");
    }

    #[test]
    fn a_newer_format_opens_read_only_and_changes_nothing() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "plan.md", "Ship the read-only mode\n", "hybrid");
        put(&mut vault, "other.md", "Other\n", "hybrid");
        let binned = put(&mut vault, "old.md", "Old\n", "hybrid");
        vault.bin_page(&note("old.md"), &binned, &human()).unwrap();
        let batch = vault.bin_entries().unwrap()[0].batch;
        drop(vault);
        fs::write(dir.path().join(".cortex/vault.json"), "{ \"format\": 2 }\n").unwrap();
        outside(dir.path(), &format!("{}.md", "a".repeat(125)), "Too long\n");
        let before = snapshot(dir.path());

        let mut vault = open(dir.path());
        assert!(vault.is_read_only());
        assert!(text(&vault, "plan.md").ends_with("Ship the read-only mode\n"));
        assert_eq!(
            hit_titles(&vault, "ship"),
            vec![("plan.md".to_owned(), "T".to_owned())]
        );
        assert_eq!(vault.notes().unwrap().len(), 2);
        assert!(vault.unadopted().unwrap().is_empty());

        let plan = note("plan.md");
        let read_only = |result: Result<_>| matches!(result, Err(VaultError::ReadOnly));
        assert!(read_only(
            vault.save(&plan, b"x", Some(&rev), &human()).map(drop)
        ));
        let base = vault.read(&plan).unwrap().0;
        let typed = vault.save_editor(&plan, (&base, &rev), b"x", "dev", &human());
        assert!(read_only(typed.map(drop)));
        let created = vault.create_note("new", &draft("New", ""), &human());
        assert!(read_only(created.map(drop)));
        assert!(read_only(
            vault
                .create_sub_page(&plan, &draft("Child", ""), &human())
                .map(drop)
        ));
        let moved = vault.move_page(&plan, Some(&note("other.md")), &rev, &human());
        assert!(read_only(moved.map(drop)));
        assert!(read_only(vault.bin_page(&plan, &rev, &human())));
        assert!(read_only(vault.duplicate_page(&plan, &human()).map(drop)));
        assert!(read_only(vault.restore_binned(batch, &human()).map(drop)));
        assert!(read_only(vault.forget_binned(batch)));
        assert!(read_only(vault.bin_entries().map(drop)));
        assert!(read_only(vault.history(&plan).map(drop)));
        assert!(read_only(
            cover_on(&mut vault, "plan.md", PNG, &human()).map(drop)
        ));
        let imported = vault.import_attachment(&plan, &rev, (b"x", None), None, &human());
        assert!(read_only(imported.map(drop)));
        assert!(read_only(
            vault
                .adopt_external(&["plan.md".to_owned()], "me")
                .map(drop)
        ));
        assert!(vault.rename_non_portable(&human()).unwrap().is_empty());
        assert_eq!(vault.take_renamed(), Renames::default());
        assert_eq!(snapshot(dir.path()), before);

        // Another app's edit still shows in search, and is not kept in history.
        fs::write(dir.path().join("plan.md"), "Edited elsewhere\n").unwrap();
        let edited = snapshot(dir.path());
        assert_eq!(vault.rescan().unwrap(), vec!["plan.md"]);
        assert_eq!(hit_titles(&vault, "elsewhere").len(), 1);
        drop(vault);
        assert_eq!(snapshot(dir.path()), edited);

        // The index stays for the next open, until a vault that can be written opens.
        let cache = index_cache(dir.path());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        let vault = open(dir.path());
        assert_eq!(hit_titles(&vault, "elsewhere").len(), 1);
        drop(vault);
        let other = tempfile::tempdir().unwrap();
        drop(Vault::open_with(other.path(), TextExtractor::InProcess, &cache).unwrap());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
        fs::remove_dir(cache).unwrap();
    }

    #[test]
    fn agent_create_takes_any_kebab_path() {
        let (_dir, mut vault) = setup();
        let spec = draft("CortexMD", "Spec");
        let (path, _) = vault.create_note("cortex-md", &spec, &agent()).unwrap();
        assert_eq!(path.as_str(), "cortex-md.md");
        assert_eq!(
            text(&vault, "cortex-md.md"),
            "---\ntitle: CortexMD\nstatus: active\nauthor: agent\nwrite_policy: hybrid\n---\nSpec\n",
        );
        assert_eq!(vault.search("cortexmd", 5).unwrap()[0].path, "cortex-md.md");
        let (nested, _) = vault
            .create_note("cortex-md/sync-design", &spec, &agent())
            .unwrap();
        assert_eq!(nested.as_str(), "cortex-md/sync-design.md");

        for bad in ["", "Bad_Slug", "cortex-md/-x", "cortex-md//x"] {
            let result = vault.create_note(bad, &spec, &agent());
            assert!(
                matches!(result, Err(VaultError::PathInvalid { .. })),
                "{bad}"
            );
        }
        let result = vault.create_note("cortex-md", &spec, &agent());
        assert!(matches!(result, Err(VaultError::AlreadyExists(_))));
    }

    #[test]
    fn a_given_type_is_written_to_frontmatter() {
        let (_dir, mut vault) = setup();
        let typed = NoteDraft {
            note_type: Some("meeting".to_owned()),
            ..draft("Standup", "")
        };
        vault.create_note("standup", &typed, &human()).unwrap();
        assert!(text(&vault, "standup.md").contains("title: Standup\ntype: meeting\n"));
    }

    #[test]
    fn titled_notes_get_unique_slugs() {
        let (_dir, mut vault) = setup();
        let sync = draft("Weekly Sync: Q3 / Plans!", "");
        let (first, _) = vault.create_titled_note("", &sync, &human()).unwrap();
        let (second, _) = vault.create_titled_note("", &sync, &human()).unwrap();
        assert_eq!(first.as_str(), "weekly-sync-q3-plans.md");
        assert_eq!(second.as_str(), "weekly-sync-q3-plans-2.md");

        let (cjk, _) = vault
            .create_titled_note("", &draft("會議 筆記", ""), &human())
            .unwrap();
        assert_eq!(cjk.as_str(), "會議-筆記.md");
    }

    #[test]
    fn sub_pages_go_in_the_parents_folder() {
        let (_dir, mut vault) = setup();
        let (parent, _) = vault
            .create_note("cortex-md", &draft("CortexMD", ""), &human())
            .unwrap();
        let sync = draft("Sync Design", "");
        let (child, _) = vault.create_sub_page(&parent, &sync, &human()).unwrap();
        assert_eq!(child.as_str(), "cortex-md/sync-design.md");
        assert!(!text(&vault, child.as_str()).contains("type:"));

        let (grandchild, _) = vault
            .create_sub_page(&child, &draft("Merge", ""), &human())
            .unwrap();
        assert_eq!(grandchild.as_str(), "cortex-md/sync-design/merge.md");

        let (again, _) = vault.create_sub_page(&parent, &sync, &human()).unwrap();
        assert_eq!(again.as_str(), "cortex-md/sync-design-2.md");
    }

    #[test]
    fn only_notes_hold_sub_pages() {
        let (_dir, mut vault) = setup();
        let attachment = note(".attachments/0123456789ab.png");
        let result = vault.create_sub_page(&attachment, &draft("Child", ""), &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        let result = vault.sub_page_path(&attachment, "Child");
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
    }

    const HEAD: &str = "---\ntitle: T\nwrite_policy: hybrid\n---\n";

    #[test]
    fn sub_page_path_names_the_next_free_child_without_writing() {
        let (dir, mut vault) = setup();
        let parent = note("plan.md");
        put(&mut vault, "plan.md", "Body\n", "hybrid");
        let first = vault.sub_page_path(&parent, "Next Steps").unwrap();
        assert_eq!(first.as_str(), "plan/next-steps.md");
        assert!(!dir.path().join("plan").exists());

        vault
            .create_sub_page(&parent, &draft("Next Steps", ""), &human())
            .unwrap();
        let second = vault.sub_page_path(&parent, "Next Steps").unwrap();
        assert_eq!(second.as_str(), "plan/next-steps-2.md");

        // Another app's file differing only in case takes the name too.
        fs::write(dir.path().join("plan/Step-One.md"), b"Other\n").unwrap();
        let cased = vault.sub_page_path(&parent, "Step one").unwrap();
        assert_eq!(cased.as_str(), "plan/step-one-2.md");
    }

    #[test]
    fn turn_into_page_writes_the_page_and_the_link_in_one_commit() {
        let (_dir, mut vault) = setup();
        let parent = note("plan.md");
        let rev = put(
            &mut vault,
            "plan.md",
            "Intro\n\nStep one\n\nStep two\n\nEnd\n",
            "hybrid",
        );
        let page = vault.sub_page_path(&parent, "Step one").unwrap();
        let kept = format!("{HEAD}Intro\n\n[[plan/step-one]]\n\nEnd\n");

        let new_rev = vault
            .move_blocks(
                &parent,
                &rev,
                &kept,
                "Step one\n\nStep two\n",
                BlockTarget::NewPage {
                    path: &page,
                    title: "Step one",
                },
                &human(),
            )
            .unwrap();
        assert_eq!(new_rev, RevHash::of(kept.as_bytes()));
        assert_eq!(text(&vault, "plan.md"), kept);
        assert_eq!(
            text(&vault, "plan/step-one.md"),
            "---\ntitle: Step one\nstatus: active\nauthor: human\nwrite_policy: hybrid\n---\n\
             Step one\n\nStep two\n",
        );
        assert_eq!(vault.backlinks(&page).unwrap(), vec!["plan.md"]);
    }

    #[test]
    fn linked_from_lists_other_pages_by_title_with_their_line() {
        let (dir, mut vault) = setup();
        let mut write = |path: &str, title: &str, body: &str| {
            let markdown = format!("---\ntitle: {title}\nwrite_policy: hybrid\n---\n{body}");
            vault
                .save(&note(path), markdown.as_bytes(), None, &human())
                .unwrap();
        };
        write("plan.md", "Plan", "Back to [[plan#Top]] itself.\n");
        write(
            "zeta.md",
            "zeta",
            "Intro\n\n  See [[Plan|the plan]] here.\n",
        );
        write(
            "notes/alpha.md",
            "Alpha",
            "First [[plan#Goals]], then [[plan]].\n",
        );
        write(
            "other.md",
            "Other",
            "Only `[[plan]]` in code and [[planning]].\n",
        );

        let linked = vault.linked_from(&note("plan.md")).unwrap();
        let backlink = |path: &str, title: &str, snippet: &str| Backlink {
            path: path.to_owned(),
            title: title.to_owned(),
            snippet: snippet.to_owned(),
        };
        assert_eq!(
            linked,
            vec![
                backlink(
                    "notes/alpha.md",
                    "Alpha",
                    "First [[plan#Goals]], then [[plan]]."
                ),
                backlink("zeta.md", "zeta", "See [[Plan|the plan]] here."),
            ],
        );

        assert!(vault.linked_from(&note("other.md")).unwrap().is_empty());

        // Another app saved a page in Latin-1 and removed a linking page's file.
        fs::write(dir.path().join("cafe.md"), b"Caf\xe9, see [[plan]]\n").unwrap();
        fs::remove_file(dir.path().join("zeta.md")).unwrap();
        vault.rescan().unwrap();
        let linked = vault.linked_from(&note("plan.md")).unwrap();
        assert_eq!(
            linked
                .iter()
                .map(|link| (link.path.as_str(), link.snippet.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("notes/alpha.md", "First [[plan#Goals]], then [[plan]]."),
                ("cafe.md", "Caf\u{fffd}, see [[plan]]"),
            ],
        );
    }

    #[test]
    fn move_to_appends_the_blocks_after_the_other_notes_body() {
        let (_dir, mut vault) = setup();
        let source = note("a.md");
        let rev = put(&mut vault, "a.md", "Keep\n\nGo\n", "hybrid");
        put(&mut vault, "b.md", "Existing", "hybrid");
        let kept = format!("{HEAD}Keep\n");

        vault
            .move_blocks(
                &source,
                &rev,
                &kept,
                "Go\n",
                BlockTarget::Note(&note("b.md")),
                &human(),
            )
            .unwrap();
        assert_eq!(text(&vault, "a.md"), kept);
        assert_eq!(text(&vault, "b.md"), format!("{HEAD}Existing\n\nGo\n"));
    }

    #[test]
    fn a_failed_block_move_changes_neither_note() {
        let (_dir, mut vault) = setup();
        let source = note("a.md");
        let rev = put(&mut vault, "a.md", "Keep\n\nGo\n", "hybrid");
        put(&mut vault, "b.md", "B\n", "review_only");
        put(&mut vault, "a/taken.md", "Taken\n", "hybrid");
        let kept = format!("{HEAD}Keep\n");
        let stale = RevHash::of(b"older");
        let (outside, grandchild, taken) = (note("c/x.md"), note("a/b/x.md"), note("a/taken.md"));
        let new_page = |path| BlockTarget::NewPage { path, title: "X" };

        let attempts = [
            (&stale, "Go\n", BlockTarget::Note(&note("b.md")), &human()),
            (&rev, "\n", BlockTarget::Note(&note("b.md")), &human()),
            (&rev, "Go\n", BlockTarget::Note(&note("A.md")), &human()),
            (
                &rev,
                "Go\n",
                BlockTarget::Note(&note("missing.md")),
                &human(),
            ),
            (&rev, "Go\n", new_page(&outside), &human()),
            (&rev, "Go\n", new_page(&grandchild), &human()),
            (&rev, "Go\n", new_page(&taken), &human()),
            (&rev, "Go\n", BlockTarget::Note(&note("b.md")), &agent()),
        ];
        for (expected, blocks, target, actor) in attempts {
            let result = vault.move_blocks(&source, expected, &kept, blocks, target, actor);
            assert!(result.is_err(), "{target:?} by {:?}", actor.kind);
            assert_eq!(text(&vault, "a.md"), format!("{HEAD}Keep\n\nGo\n"));
            assert!(text(&vault, "b.md").ends_with("---\nB\n"));
        }
        assert!(vault.read(&outside).is_err());
        assert!(vault.read(&grandchild).is_err());
    }

    #[test]
    fn capture_creates_then_appends_to_the_inbox_day() {
        let (_dir, mut vault) = setup();
        let morning = LocalTime {
            date: "2026-12-05",
            time: "09:15",
        };
        let path = vault
            .capture(
                "Read the\nFLP paper",
                Some("https://example.com/flp"),
                morning,
                &agent(),
            )
            .unwrap();
        let noon = LocalTime {
            date: "2026-12-05",
            time: "12:00",
        };
        vault.capture("Lunch idea", None, noon, &human()).unwrap();

        assert_eq!(path.as_str(), "inbox/2026-12-05.md");
        let inbox = text(&vault, "inbox/2026-12-05.md");
        assert!(inbox.starts_with("---\ntitle: 2026-12-05\ntype: inbox\n"));
        assert!(inbox.ends_with(
            "---\n- 09:15 Read the FLP paper ([source](<https://example.com/flp>))\n- 12:00 Lunch idea\n",
        ));
    }

    #[test]
    fn an_empty_capture_is_refused_and_writes_nothing() {
        let (_dir, mut vault) = setup();
        let day = LocalTime {
            date: "2026-12-05",
            time: "09:15",
        };
        let refused = vault.capture(" \n\t ", None, day, &agent());
        assert!(matches!(refused, Err(VaultError::PathInvalid { .. })));
        assert!(vault.read(&note("inbox/2026-12-05.md")).is_err());
    }

    #[test]
    fn agents_capture_into_an_inbox_day_that_starts_with_a_rule() {
        let (_dir, mut vault) = setup();
        let path = note("inbox/2026-12-06.md");
        let ruled = b"---\n- 08:00 by hand\n";
        vault.save(&path, ruled, None, &human()).unwrap();
        let day = LocalTime {
            date: "2026-12-06",
            time: "09:00",
        };
        vault.capture("Agent note", None, day, &agent()).unwrap();
        assert_eq!(
            text(&vault, "inbox/2026-12-06.md"),
            "---\n- 08:00 by hand\n- 09:00 Agent note\n",
        );
    }

    #[test]
    fn capture_encodes_characters_that_would_break_the_link() {
        assert_eq!(
            link_destination(" https://x.test/a>b<c d\\e\n "),
            "https://x.test/a%3Eb%3Cc%20d%5Ce",
        );
        assert_eq!(
            link_destination("https://x.test/會議"),
            "https://x.test/會議"
        );
    }

    #[test]
    fn move_carries_sub_pages_and_rewrites_links() {
        let (dir, mut vault) = setup();
        let rev = put(
            &mut vault,
            "projects/x.md",
            "Child: [[projects/x/child]]\n",
            "hybrid",
        );
        put(
            &mut vault,
            "projects/x/child.md",
            "Up: [[projects/x#Intro|parent]]\n",
            "hybrid",
        );
        put(
            &mut vault,
            "notes/ref.md",
            "See [[Projects/X]], [[projects/x/child|kid]], and `[[projects/x]]`.\n",
            "append_only",
        );

        let moved = vault
            .move_note(
                &note("projects/x.md"),
                &note("archive/x.md"),
                &rev,
                &agent(),
            )
            .unwrap();
        let destinations: Vec<&str> = moved.iter().map(|page| page.to.as_str()).collect();
        assert_eq!(destinations, vec!["archive/x.md", "archive/x/child.md"]);

        assert!(text(&vault, "archive/x.md").contains("[[archive/x/child]]"));
        assert!(text(&vault, "archive/x/child.md").contains("[[archive/x#Intro|parent]]"));
        assert!(
            text(&vault, "notes/ref.md")
                .ends_with("See [[archive/x]], [[archive/x/child|kid]], and `[[projects/x]]`.\n",)
        );
        assert!(vault.read(&note("projects/x.md")).is_err());
        assert!(!dir.path().join("projects").exists());
        assert_eq!(
            vault.backlinks(&note("archive/x.md")).unwrap(),
            vec!["archive/x/child.md", "notes/ref.md"]
        );
        assert!(vault.backlinks(&note("projects/x.md")).unwrap().is_empty());
    }

    #[test]
    fn agent_move_is_refused_by_a_locked_referrer_and_changes_nothing() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "projects/x.md", "Body\n", "hybrid");
        put(
            &mut vault,
            "essays/draft.md",
            "Cites [[projects/x]]\n",
            "review_only",
        );

        let result = vault.move_note(
            &note("projects/x.md"),
            &note("archive/x.md"),
            &rev,
            &agent(),
        );
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));
        assert!(vault.read(&note("projects/x.md")).is_ok());

        vault
            .move_note(
                &note("projects/x.md"),
                &note("archive/x.md"),
                &rev,
                &human(),
            )
            .unwrap();
        assert!(text(&vault, "essays/draft.md").contains("[[archive/x]]"));
    }

    #[test]
    fn move_into_own_sub_pages_is_refused() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "projects/x.md", "Body\n", "hybrid");
        let result = vault.move_note(
            &note("projects/x.md"),
            &note("projects/x/y.md"),
            &rev,
            &human(),
        );
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
    }

    #[test]
    fn rescan_reports_outside_edits_but_not_the_apps_own_writes() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "a.md", "Mine\n", "hybrid");
        put(&mut vault, "b.md", "Kept\n", "hybrid");
        assert!(vault.rescan().unwrap().is_empty());

        vault
            .save(&note("a.md"), b"Saved by the app\n", Some(&rev), &human())
            .unwrap();
        assert!(vault.rescan().unwrap().is_empty());

        fs::write(dir.path().join("a.md"), "Edited in vim, unmistakably\n").unwrap();
        fs::write(dir.path().join("new.md"), "Written by an agent\n").unwrap();
        fs::remove_file(dir.path().join("b.md")).unwrap();
        assert_eq!(vault.rescan().unwrap(), vec!["a.md", "b.md", "new.md"]);
        assert_eq!(vault.search("unmistakably", 5).unwrap()[0].path, "a.md");
        assert!(vault.search("kept", 5).unwrap().is_empty());
        assert!(vault.rescan().unwrap().is_empty());
    }

    #[test]
    fn move_page_goes_inside_a_page_with_its_sub_pages_and_back_out() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "Plan.md", "Kid: [[Plan/kid]]\n", "human_locked");
        put(&mut vault, "Plan/kid.md", "Body\n", "hybrid");
        put(&mut vault, "work.md", "Body\n", "hybrid");
        put(&mut vault, "notes.md", "See [[Plan]]\n", "hybrid");

        let moved = vault
            .move_page(&note("Plan.md"), Some(&note("work.md")), &rev, &human())
            .unwrap();
        let destinations: Vec<&str> = moved.iter().map(|page| page.to.as_str()).collect();
        // The file name is kept as it was, not re-slugged.
        assert_eq!(destinations, vec!["work/Plan.md", "work/Plan/kid.md"]);
        assert!(text(&vault, "work/Plan.md").contains("[[work/Plan/kid]]"));
        assert!(text(&vault, "notes.md").contains("[[work/Plan]]"));

        let rev = vault.read(&note("work/Plan.md")).unwrap().1;
        let moved = vault
            .move_page(&note("work/Plan.md"), None, &rev, &human())
            .unwrap();
        assert_eq!(moved[0].to.as_str(), "Plan.md");
        assert!(text(&vault, "notes.md").contains("[[Plan]]"));
    }

    #[test]
    fn a_binned_page_and_its_sub_pages_restore_where_they_were() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "Plan.md", "Kid: [[Plan/kid]]\n", "hybrid");
        put(&mut vault, "Plan/kid.md", "Body\n", "hybrid");
        put(&mut vault, "notes.md", "See [[Plan]]\n", "hybrid");

        vault.bin_page(&note("Plan.md"), &rev, &human()).unwrap();
        assert!(vault.read(&note("Plan.md")).is_err());
        assert!(!dir.path().join("Plan").exists());
        let listed: Vec<String> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        assert_eq!(listed, vec!["notes.md"]);
        let bin = vault.bin_entries().unwrap();
        assert_eq!(bin.len(), 1);
        let pages: Vec<(&str, bool)> = bin[0]
            .pages
            .iter()
            .map(|page| (page.path.as_str(), page.top))
            .collect();
        assert_eq!(pages, vec![("Plan.md", true), ("Plan/kid.md", false)]);
        assert_eq!(bin[0].pages[0].title, "T");
        // Links are left as written.
        assert_eq!(
            text(&vault, "notes.md").lines().last(),
            Some("See [[Plan]]")
        );

        let restored = vault.restore_binned(bin[0].batch, &human()).unwrap();
        assert_eq!(restored.as_str(), "Plan.md");
        assert!(text(&vault, "Plan.md").contains("[[Plan/kid]]"));
        assert_eq!(text(&vault, "Plan/kid.md").lines().last(), Some("Body"));
        assert!(vault.bin_entries().unwrap().is_empty());
        assert_eq!(vault.notes().unwrap().len(), 3);
    }

    #[test]
    fn a_restore_beside_a_page_that_took_the_name_renames_its_links() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "Plan.md", "Kid: [[Plan/kid]]\n", "hybrid");
        put(&mut vault, "Plan/kid.md", "Body\n", "hybrid");
        vault.bin_page(&note("Plan.md"), &rev, &human()).unwrap();
        put(&mut vault, "Plan.md", "New\n", "hybrid");

        let batch = vault.bin_entries().unwrap()[0].batch;
        let restored = vault.restore_binned(batch, &human()).unwrap();
        assert_eq!(restored.as_str(), "Plan-2.md");
        assert!(text(&vault, "Plan-2.md").contains("[[Plan-2/kid]]"));
        assert!(vault.read(&note("Plan-2/kid.md")).is_ok());
        assert_eq!(text(&vault, "Plan.md").lines().last(), Some("New"));
    }

    #[test]
    fn pages_binned_one_after_another_restore_and_leave_on_their_own() {
        let (_dir, mut vault) = setup();
        let a = put(&mut vault, "a.md", "A\n", "hybrid");
        let b = put(&mut vault, "b.md", "B\n", "hybrid");
        let c = put(&mut vault, "c.md", "C\n", "hybrid");
        vault.bin_page(&note("a.md"), &a, &human()).unwrap();
        vault.bin_page(&note("b.md"), &b, &human()).unwrap();
        vault.bin_page(&note("c.md"), &c, &human()).unwrap();
        let batch_of = |vault: &Vault, path: &str| {
            vault
                .bin_entries()
                .unwrap()
                .into_iter()
                .find(|entry| entry.pages[0].path.as_str() == path)
                .unwrap()
                .batch
        };

        let restored = vault
            .restore_binned(batch_of(&vault, "a.md"), &human())
            .unwrap();
        assert_eq!(restored.as_str(), "a.md");
        vault.forget_binned(batch_of(&vault, "b.md")).unwrap();
        let left: Vec<String> = vault
            .bin_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.pages[0].path.as_str().to_owned())
            .collect();
        assert_eq!(left, vec!["c.md"]);
        assert!(vault.read(&note("b.md")).is_err());
    }

    #[test]
    fn a_parent_restored_after_its_sub_page_goes_back_in_its_own_place() {
        let (dir, mut vault) = setup();
        let kid = put(&mut vault, "A/B.md", "Kid\n", "hybrid");
        let parent = put(&mut vault, "A.md", "Parent\n", "hybrid");
        vault.bin_page(&note("A/B.md"), &kid, &human()).unwrap();
        vault.bin_page(&note("A.md"), &parent, &human()).unwrap();
        // A file of the page's own keeps its folder after the bin.
        std::fs::create_dir_all(dir.path().join("A")).unwrap();
        std::fs::write(dir.path().join("A/diagram.png"), b"png").unwrap();

        let bin = vault.bin_entries().unwrap();
        let batch = |path: &str| {
            bin.iter()
                .find(|entry| entry.pages[0].path.as_str() == path)
                .unwrap()
                .batch
        };
        vault.restore_binned(batch("A/B.md"), &human()).unwrap();
        let restored = vault.restore_binned(batch("A.md"), &human()).unwrap();
        assert_eq!(restored.as_str(), "A.md");
        assert!(vault.read(&note("A/B.md")).is_ok());
        assert!(vault.read(&note("A-2.md")).is_err());
    }

    #[test]
    fn binning_checks_the_rev_and_the_agent_policy() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "locked.md", "Body\n", "human_locked");
        let stale = RevHash::of(b"stale");
        let result = vault.bin_page(&note("locked.md"), &stale, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        let result = vault.bin_page(&note("locked.md"), &rev, &agent());
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));
        assert!(vault.read(&note("locked.md")).is_ok());
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    #[test]
    fn a_forgotten_batch_leaves_the_bin_for_good() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "a.md", "Body\n", "hybrid");
        vault.bin_page(&note("a.md"), &rev, &human()).unwrap();
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.forget_binned(batch).unwrap();
        assert!(vault.bin_entries().unwrap().is_empty());
        assert!(matches!(
            vault.forget_binned(batch),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.restore_binned(batch, &human()),
            Err(VaultError::NotFound(_))
        ));
        assert!(vault.read(&note("a.md")).is_err());
    }

    const DAY: i64 = 24 * 60 * 60;

    // Bins `path`; returns its batch, when it was binned and its bytes' hash.
    fn bin(vault: &mut Vault, path: &str, body: &str) -> (i64, i64, RevHash) {
        let rev = put(vault, path, body, "hybrid");
        vault.bin_page(&note(path), &rev, &human()).unwrap();
        let entry = vault
            .bin_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.pages[0].path.as_str() == path)
            .unwrap();
        (entry.batch, entry.binned_at, entry.pages[0].hash.clone())
    }

    fn purge_at(vault: &mut Vault, now: i64) {
        vault.writer_mut().unwrap().prune_at(now).unwrap();
    }

    #[test]
    fn a_binned_page_stays_through_its_30th_day() {
        let (_dir, mut vault) = setup();
        let (batch, at, hash) = bin(&mut vault, "a.md", "Body\n");

        purge_at(&mut vault, at + 30 * DAY - 3600);
        assert_eq!(vault.bin_entries().unwrap()[0].batch, batch);
        purge_at(&mut vault, at + 30 * DAY);
        assert_eq!(vault.bin_entries().unwrap()[0].batch, batch);
        assert!(vault.writer().unwrap().history_version(&hash).is_ok());
    }

    #[test]
    fn a_binned_page_is_deleted_for_good_once_30_days_have_passed() {
        let (_dir, mut vault) = setup();
        let (batch, at, hash) = bin(&mut vault, "a.md", "Body\n");

        purge_at(&mut vault, at + 30 * DAY + 1);
        assert!(vault.bin_entries().unwrap().is_empty());
        assert!(matches!(
            vault.writer().unwrap().history_version(&hash),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.restore_binned(batch, &human()),
            Err(VaultError::NotFound(_))
        ));
        assert!(vault.read(&note("a.md")).is_err());
    }

    #[test]
    fn a_page_restored_before_its_30_days_outlives_the_purge() {
        let (_dir, mut vault) = setup();
        let (batch, at, _) = bin(&mut vault, "a.md", "Body\n");
        vault.restore_binned(batch, &human()).unwrap();

        purge_at(&mut vault, at + 31 * DAY);
        assert!(vault.bin_entries().unwrap().is_empty());
        assert!(text(&vault, "a.md").ends_with("Body\n"));
    }

    #[test]
    fn purging_the_bin_of_a_sync_server_logs_no_change() {
        let (_dir, mut vault) = setup();
        vault.serve_sync().unwrap();
        let (_, at, _) = bin(&mut vault, "gone.md", "Gone\n");
        let (kept, _, _) = bin(&mut vault, "kept.md", "Kept\n");
        vault.restore_binned(kept, &human()).unwrap();
        fn conn(vault: &Vault) -> &rusqlite::Connection {
            vault.writer().unwrap().state().conn()
        }
        let seq = crate::sync::log::max_seq(conn(&vault)).unwrap();

        purge_at(&mut vault, at + 31 * DAY);
        // Clients see the same log: the delete stays a tombstone, the restore stays live.
        assert_eq!(crate::sync::log::max_seq(conn(&vault)).unwrap(), seq);
        let latest = |path: &str| {
            crate::sync::log::latest(conn(&vault), path)
                .unwrap()
                .unwrap()
                .0
        };
        assert_eq!(latest("gone.md"), None);
        assert_eq!(
            latest("kept.md"),
            Some(vault.read(&note("kept.md")).unwrap().1)
        );
    }

    #[test]
    fn a_duplicate_copies_sub_pages_and_points_its_links_at_the_copies() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "Plan.md", "Kid: [[Plan/kid]]\n", "hybrid");
        put(&mut vault, "Plan/kid.md", "Up: [[Plan]]\n", "hybrid");

        let copy = vault.duplicate_page(&note("Plan.md"), &human()).unwrap();
        assert_eq!(copy.as_str(), "Plan-copy.md");
        let copied = text(&vault, "Plan-copy.md");
        assert!(copied.contains("title: T (copy)"), "{copied}");
        assert!(copied.contains("[[Plan-copy/kid]]"));
        assert!(text(&vault, "Plan-copy/kid.md").contains("[[Plan-copy]]"));
        // The original is untouched.
        assert!(text(&vault, "Plan.md").contains("title: T\n"));

        let again = vault.duplicate_page(&note("Plan.md"), &human()).unwrap();
        assert_eq!(again.as_str(), "Plan-copy-2.md");
    }

    // A guest's save can leave the frontmatter so.
    #[test]
    fn a_page_with_frontmatter_that_is_no_yaml_can_be_duplicated() {
        let (dir, mut vault) = setup();
        let page = "---\ntags: [a\n---\nText.\n";
        fs::write(dir.path().join("odd.md"), page).unwrap();
        let copy = vault.duplicate_page(&note("odd.md"), &human()).unwrap();
        assert_eq!(copy.as_str(), "odd-copy.md");
        assert_eq!(text(&vault, "odd-copy.md"), page);
    }

    #[test]
    fn page_info_counts_body_words_only() {
        let (_dir, mut vault) = setup();
        put(
            &mut vault,
            "a.md",
            "# Two words\n\n- one, and — three\n",
            "hybrid",
        );
        let (modified, words) = vault.page_info(&note("a.md")).unwrap();
        assert_eq!(words, 5);
        assert!(modified > 0);
    }

    #[test]
    fn move_page_numbers_a_taken_name_and_skips_a_leftover_folder() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "a/x.md", "Mine\n", "hybrid");
        put(&mut vault, "b.md", "Body\n", "hybrid");
        put(&mut vault, "a/x/kid.md", "Kid\n", "hybrid");
        put(&mut vault, "b/X.md", "Taken, in another case\n", "hybrid");
        // A folder with no page of its own, named in another case.
        put(&mut vault, "b/X-2/old.md", "Leftover\n", "hybrid");
        fs::create_dir_all(dir.path().join("b/x-3")).unwrap();

        let moved = vault
            .move_page(&note("a/x.md"), Some(&note("b.md")), &rev, &human())
            .unwrap();
        assert_eq!(moved[0].to.as_str(), "b/x-4.md");
        assert_eq!(moved[1].to.as_str(), "b/x-4/kid.md");
        assert_eq!(
            text(&vault, "b/X.md").lines().last(),
            Some("Taken, in another case")
        );
    }

    // Visible entry names in `folder` on disk, sorted.
    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    fn listed(vault: &Vault) -> Vec<String> {
        vault
            .notes()
            .unwrap()
            .into_iter()
            .map(|listing| listing.path)
            .collect()
    }

    #[test]
    fn move_to_where_a_note_is_changes_nothing() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Body\n", "hybrid");
        let moved = vault
            .move_note(&note("notes/a.md"), &note("notes/a.md"), &rev, &human())
            .unwrap();
        assert!(moved.is_empty());
        assert_eq!(vault.read(&note("notes/a.md")).unwrap().1, rev);
    }

    #[test]
    fn move_to_where_a_note_is_with_a_stale_rev_is_refused() {
        let (_dir, mut vault) = setup();
        let old = put(&mut vault, "notes/a.md", "Body\n", "hybrid");
        vault
            .save(&note("notes/a.md"), b"Changed\n", Some(&old), &human())
            .unwrap();
        let result = vault.move_note(&note("notes/a.md"), &note("notes/a.md"), &old, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
    }

    #[test]
    fn move_of_an_unnormalized_name_to_its_nfc_form_changes_nothing() {
        let (dir, mut vault) = setup();
        // "Café" spelt with a combining accent, parsed to the composed form.
        let rev = put(&mut vault, "Cafe\u{301}.md", "Body\n", "hybrid");
        let moved = vault
            .move_note(
                &note("Cafe\u{301}.md"),
                &note("Caf\u{e9}.md"),
                &rev,
                &human(),
            )
            .unwrap();
        assert!(moved.is_empty());
        assert_eq!(names_in(dir.path()), vec!["Caf\u{e9}.md"]);
    }

    #[test]
    fn move_changing_only_case_renames_the_page_its_sub_pages_and_views() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Body\n", "hybrid");
        put(&mut vault, "notes/a/child.md", "Kid\n", "hybrid");
        put(&mut vault, "ref.md", "See [[notes/a]]\n", "hybrid");
        vault
            .save(&note("notes/a.views.yaml"), b"views: []\n", None, &human())
            .unwrap();

        let moved = vault
            .move_note(&note("notes/a.md"), &note("notes/A.md"), &rev, &agent())
            .unwrap();
        let destinations: Vec<&str> = moved.iter().map(|page| page.to.as_str()).collect();
        assert_eq!(destinations, vec!["notes/A.md", "notes/A/child.md"]);

        assert_eq!(
            names_in(&dir.path().join("notes")),
            vec!["A", "A.md", "A.views.yaml"],
        );
        assert_eq!(names_in(&dir.path().join("notes/A")), vec!["child.md"]);
        assert!(text(&vault, "notes/A.md").ends_with("Body\n"));
        assert!(text(&vault, "notes/A/child.md").ends_with("Kid\n"));
        // Links ignore case, so the referrer is left as written and still reaches it.
        assert!(text(&vault, "ref.md").ends_with("See [[notes/a]]\n"));
        assert_eq!(
            vault.backlinks(&note("notes/A.md")).unwrap(),
            vec!["ref.md"]
        );
        assert_eq!(
            listed(&vault),
            vec!["notes/A.md", "notes/A/child.md", "ref.md"],
        );
    }

    #[test]
    fn move_changing_only_a_folders_case_is_refused() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Body\n", "hybrid");
        let result = vault.move_note(&note("notes/a.md"), &note("Notes/a.md"), &rev, &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        assert_eq!(names_in(&dir.path().join("notes")), vec!["a.md"]);
    }

    #[test]
    fn move_changing_only_case_keeps_to_the_write_policy() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Body\n", "review_only");
        let result = vault.move_note(&note("notes/a.md"), &note("notes/A.md"), &rev, &agent());
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));
        assert_eq!(names_in(&dir.path().join("notes")), vec!["a.md"]);
    }

    #[test]
    fn move_of_an_emoji_title_keeps_its_content_and_backlinks() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "\u{1f680} Launch.md", "Countdown\n", "hybrid");
        put(&mut vault, "ref.md", "Go [[\u{1f680} Launch]]\n", "hybrid");

        vault
            .move_note(
                &note("\u{1f680} Launch.md"),
                &note("\u{1f680} Launched.md"),
                &rev,
                &human(),
            )
            .unwrap();
        assert!(text(&vault, "\u{1f680} Launched.md").ends_with("Countdown\n"));
        assert!(text(&vault, "ref.md").ends_with("Go [[\u{1f680} Launched]]\n"));
        assert_eq!(
            vault.backlinks(&note("\u{1f680} Launched.md")).unwrap(),
            vec!["ref.md"],
        );
        assert!(vault.read(&note("\u{1f680} Launch.md")).is_err());
    }

    #[test]
    fn a_name_with_a_leading_space_round_trips_through_the_index_and_a_move() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, " lead.md", "Body\n", "hybrid");
        assert_eq!(listed(&vault), vec![" lead.md"]);

        let rev = vault
            .move_note(&note(" lead.md"), &note(" led.md"), &rev, &human())
            .map(|_| vault.read(&note(" led.md")).unwrap().1)
            .unwrap();
        assert_eq!(listed(&vault), vec![" led.md"]);

        vault
            .move_note(&note(" led.md"), &note(" lead.md"), &rev, &human())
            .unwrap();
        assert_eq!(listed(&vault), vec![" lead.md"]);
        assert!(text(&vault, " lead.md").ends_with("Body\n"));
    }

    #[test]
    fn move_page_where_it_is_already_changes_nothing() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "a/x.md", "Mine\n", "hybrid");
        put(&mut vault, "a.md", "Body\n", "hybrid");
        let moved = vault
            .move_page(&note("a/x.md"), Some(&note("A.md")), &rev, &human())
            .unwrap();
        assert!(moved.is_empty());
        assert!(vault.read(&note("a/x.md")).is_ok());
    }

    #[test]
    fn move_page_refuses_a_missing_parent_its_own_subtree_and_a_stale_rev() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "x.md", "Mine\n", "hybrid");
        put(&mut vault, "x/y.md", "Kid\n", "hybrid");

        let missing = vault.move_page(&note("x.md"), Some(&note("gone.md")), &rev, &human());
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
        let into_self = vault.move_page(&note("x.md"), Some(&note("x.md")), &rev, &human());
        assert!(matches!(into_self, Err(VaultError::PathInvalid { .. })));
        let into_child = vault.move_page(&note("x.md"), Some(&note("x/y.md")), &rev, &human());
        assert!(matches!(into_child, Err(VaultError::PathInvalid { .. })));

        put(&mut vault, "z.md", "Body\n", "hybrid");
        let stale = RevHash::of(b"old");
        let result = vault.move_page(&note("x.md"), Some(&note("z.md")), &stale, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        assert!(vault.read(&note("x.md")).is_ok());
        assert!(vault.read(&note("x/y.md")).is_ok());
    }

    #[test]
    fn agents_cannot_overwrite_locked_notes() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "essays/draft.md", "Mine\n", "review_only");
        let result = vault.save(
            &note("essays/draft.md"),
            b"Rewritten\n",
            Some(&rev),
            &agent(),
        );
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));
    }

    #[test]
    fn restore_brings_back_a_version_without_losing_the_current_one() {
        let (_dir, mut vault) = setup();
        let path = note("projects/x.md");
        let v1 = vault.save(&path, b"v1\n", None, &human()).unwrap();
        let v2 = vault.save(&path, b"v2\n", Some(&v1), &human()).unwrap();

        let v3 = vault.restore(&path, &v1, Some(&v2), &human()).unwrap();
        assert_eq!(v3, v1);
        assert_eq!(text(&vault, "projects/x.md"), "v1\n");
        let versions: Vec<RevHash> = vault
            .history(&path)
            .unwrap()
            .into_iter()
            .map(|entry| entry.hash)
            .collect();
        assert_eq!(versions, vec![v2, v1]);
    }

    #[test]
    fn compare_version_ignores_line_endings_and_a_bom() {
        let (dir, mut vault) = setup();
        let path = note("projects/x.md");
        // Another app wrote CRLF with a BOM; the app's next save normalizes it.
        fs::create_dir_all(dir.path().join("projects")).unwrap();
        fs::write(dir.path().join("projects/x.md"), b"\xef\xbb\xbfa\r\nb\r\n").unwrap();
        let raw = RevHash::of(b"\xef\xbb\xbfa\r\nb\r\n");
        let lf = vault.save(&path, b"a\nb\n", Some(&raw), &human()).unwrap();
        assert!(vault.compare_version(&path, &raw).unwrap().is_empty());

        vault.save(&path, b"a\nc\n", Some(&lf), &human()).unwrap();
        let changed: Vec<(DiffKind, String)> = vault
            .compare_version(&path, &raw)
            .unwrap()
            .concat()
            .into_iter()
            .map(|line| (line.kind, line.text))
            .collect();
        assert_eq!(
            changed,
            vec![
                (DiffKind::Same, "a".to_owned()),
                (DiffKind::Removed, "c".to_owned()),
                (DiffKind::Added, "b".to_owned()),
            ],
        );
    }

    #[test]
    fn history_marks_versions_a_restore_replaced() {
        let (_dir, mut vault) = setup();
        let path = note("projects/x.md");
        let v1 = vault.save(&path, b"v1\n", None, &human()).unwrap();
        let v2 = vault.save(&path, b"v2\n", Some(&v1), &human()).unwrap();
        let v3 = vault.restore(&path, &v1, Some(&v2), &human()).unwrap();
        vault.save(&path, b"v4\n", Some(&v3), &human()).unwrap();

        let marks: Vec<(RevHash, bool)> = vault
            .history(&path)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.hash, entry.restore))
            .collect();
        assert_eq!(marks, vec![(v1.clone(), false), (v2, true), (v1, false)]);
        // Each row names what replaced it, so the newest shows who wrote the note as it is.
        let newest = vault.history(&path).unwrap().remove(0);
        assert_eq!(newest.replaced_by, Some(RevHash::of(b"v4\n")));
    }

    #[test]
    fn a_deleted_note_compares_as_empty_and_can_be_restored() {
        let (dir, mut vault) = setup();
        let path = note("projects/x.md");
        let v1 = vault.save(&path, b"kept\n", None, &human()).unwrap();
        vault.save(&path, b"later\n", Some(&v1), &human()).unwrap();
        // Deleted by another app.
        fs::remove_file(dir.path().join("projects/x.md")).unwrap();

        let added: Vec<DiffKind> = vault
            .compare_version(&path, &v1)
            .unwrap()
            .concat()
            .into_iter()
            .map(|line| line.kind)
            .collect();
        assert_eq!(added, vec![DiffKind::Added]);
        vault.restore(&path, &v1, None, &human()).unwrap();
        assert_eq!(text(&vault, "projects/x.md"), "kept\n");
    }

    #[test]
    fn only_a_notes_own_versions_can_be_read_or_restored() {
        let (_dir, mut vault) = setup();
        let (a, b) = (note("projects/a.md"), note("projects/b.md"));
        let a1 = vault.save(&a, b"a1\n", None, &human()).unwrap();
        vault.save(&a, b"a2\n", Some(&a1), &human()).unwrap();
        let b1 = vault.save(&b, b"b1\n", None, &human()).unwrap();

        assert_eq!(vault.note_version(&a, &a1).unwrap(), b"a1\n");
        assert!(matches!(
            vault.note_version(&b, &a1),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.restore(&b, &a1, Some(&b1), &human()),
            Err(VaultError::NotFound(_))
        ));
        assert_eq!(text(&vault, "projects/b.md"), "b1\n");
    }

    #[test]
    fn editor_save_without_concurrent_writes_saves_as_typed() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\n", None, &human()).unwrap();

        let saved = vault
            .save_editor(&path, (b"a\nb\n", &base), b"a\nB\n", "me-laptop", &human())
            .unwrap();
        assert!(matches!(saved, EditorSave::Saved { merged: false, .. }));
        assert_eq!(text(&vault, "notes/a.md"), "a\nB\n");
    }

    #[test]
    fn editor_save_merges_with_a_concurrent_sync_write() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\nc\n", None, &human()).unwrap();
        vault
            .save(&path, b"a\nb\nc\n- agent\n", Some(&base), &sync())
            .unwrap();

        let saved = vault
            .save_editor(
                &path,
                (b"a\nb\nc\n", &base),
                b"A\nb\nc\n",
                "me-laptop",
                &human(),
            )
            .unwrap();
        let EditorSave::Saved { rev, bytes, merged } = saved else {
            panic!("expected a merged save");
        };
        assert!(merged);
        assert_eq!(bytes, b"A\nb\nc\n- agent\n");
        assert_eq!(vault.read(&path).unwrap(), (bytes, rev));
    }

    #[test]
    fn editor_save_keeps_a_first_comment_below_appended_text() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();
        let start = CommentOp::Start {
            quote: String::new(),
            place: None,
            text: "Hi".to_owned(),
        };
        vault.comment(&path, &start, "bob", None, &sync()).unwrap();
        let commented = text(&vault, "notes/a.md");
        let saved = vault
            .save_editor(&path, (b"a\n", &base), b"a\n\nb\n", "me", &human())
            .unwrap();
        assert!(matches!(saved, EditorSave::Saved { merged: true, .. }));
        let block = commented.strip_prefix("a\n\n").unwrap();
        assert_eq!(text(&vault, "notes/a.md"), format!("a\n\nb\n\n{block}"));
    }

    #[test]
    fn editor_save_overlap_keeps_disk_and_writes_a_conflict_copy() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\n", None, &human()).unwrap();
        let theirs = vault.save(&path, b"a\nX\n", Some(&base), &sync()).unwrap();

        for typed in ["a\nY\n", "a\nZ\n"] {
            let saved = vault
                .save_editor(
                    &path,
                    (b"a\nb\n", &base),
                    typed.as_bytes(),
                    "me-laptop",
                    &human(),
                )
                .unwrap();
            assert_eq!(
                saved,
                EditorSave::Conflict {
                    copy: note("notes/a.conflict-me-laptop.md"),
                    rev: theirs.clone(),
                    bytes: b"a\nX\n".to_vec(),
                },
            );
            assert_eq!(text(&vault, "notes/a.conflict-me-laptop.md"), typed);
        }
        assert_eq!(text(&vault, "notes/a.md"), "a\nX\n");
    }

    // A note changed by sync while `typed` went to this device's conflict copy.
    fn conflicted(vault: &mut Vault, typed: &str) -> (VaultPath, RevHash, VaultPath, RevHash) {
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\n", None, &human()).unwrap();
        let theirs = vault.save(&path, b"a\nX\n", Some(&base), &sync()).unwrap();
        let saved = vault
            .save_editor(&path, (b"a\nb\n", &base), typed.as_bytes(), "me", &human())
            .unwrap();
        let EditorSave::Conflict { copy, .. } = saved else {
            panic!("expected a conflict");
        };
        let copy_rev = vault.read(&copy).unwrap().1;
        (path, theirs, copy, copy_rev)
    }

    #[test]
    fn compare_notes_shows_the_note_as_removed_and_the_copy_as_added() {
        let (_dir, mut vault) = setup();
        let (path, _, copy, _) = conflicted(&mut vault, "a\nY\n");
        let lines: Vec<(DiffKind, String)> = vault
            .compare_notes(&path, &copy)
            .unwrap()
            .concat()
            .into_iter()
            .map(|line| (line.kind, line.text))
            .collect();
        assert_eq!(
            lines,
            vec![
                (DiffKind::Same, "a".to_owned()),
                (DiffKind::Removed, "X".to_owned()),
                (DiffKind::Added, "Y".to_owned()),
            ],
        );
        assert!(vault.compare_notes(&path, &path).unwrap().is_empty());
        assert!(matches!(
            vault.compare_notes(&path, &note("notes/gone.md")),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn keep_copy_writes_its_text_and_bins_it_in_one_restorable_commit() {
        let (_dir, mut vault) = setup();
        let (path, theirs, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");

        let rev = vault
            .keep_copy(&path, &theirs, &copy, &copy_rev, &human())
            .unwrap();
        assert_eq!(vault.read(&path).unwrap(), (b"a\nY\n".to_vec(), rev));
        assert!(vault.read(&copy).is_err());
        // Their text stays in the note's history.
        assert_eq!(vault.history(&path).unwrap()[0].hash, theirs);
        let bin = vault.bin_entries().unwrap();
        assert_eq!(bin.len(), 1);
        assert_eq!(bin[0].pages[0].path, copy);
        vault.restore_binned(bin[0].batch, &human()).unwrap();
        assert_eq!(text(&vault, copy.as_str()), "a\nY\n");
    }

    #[test]
    fn keep_copy_keeps_the_notes_page_id() {
        let (_dir, mut vault) = setup();
        let (path, _, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");
        let id = vault.assign_page_id(&path, &human()).unwrap();
        let rev = vault.read(&path).unwrap().1;
        vault
            .keep_copy(&path, &rev, &copy, &copy_rev, &human())
            .unwrap();
        // The id is quoted when it reads as a number.
        let kept = text(&vault, "notes/a.md");
        assert_eq!(page_id(&kept).as_deref(), Some(id.as_str()));
        assert_eq!(without_page_id(&kept), "a\nY\n");
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![path]);
    }

    #[test]
    fn keep_copy_takes_no_id_from_the_copy() {
        let (_dir, mut vault) = setup();
        let (path, theirs, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");
        // As older versions kept it.
        let held = b"---\nid: bbbbbbbbbbbb\n---\na\nY\n";
        let copy_rev = vault.save(&copy, held, Some(&copy_rev), &human()).unwrap();
        vault
            .keep_copy(&path, &theirs, &copy, &copy_rev, &human())
            .unwrap();
        assert_eq!(text(&vault, "notes/a.md"), "a\nY\n");
    }

    #[test]
    fn keep_copy_changes_nothing_when_either_side_moved_on() {
        let (_dir, mut vault) = setup();
        let (path, theirs, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");
        let stale = RevHash::of(b"stale");

        for (expected, copy_expected) in [(&stale, &copy_rev), (&theirs, &stale)] {
            let result = vault.keep_copy(&path, expected, &copy, copy_expected, &human());
            assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        }
        assert_eq!(text(&vault, "notes/a.md"), "a\nX\n");
        assert_eq!(text(&vault, copy.as_str()), "a\nY\n");
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    #[test]
    fn keep_theirs_bins_only_the_copy() {
        let (_dir, mut vault) = setup();
        let (path, theirs, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");

        vault
            .keep_theirs(&path, &theirs, &copy, &copy_rev, &human())
            .unwrap();
        assert_eq!(text(&vault, "notes/a.md"), "a\nX\n");
        assert!(vault.read(&copy).is_err());
        assert_eq!(vault.bin_entries().unwrap()[0].pages[0].path, copy);
    }

    #[test]
    fn keep_theirs_changes_nothing_when_either_side_moved_on() {
        let (_dir, mut vault) = setup();
        let (path, theirs, copy, copy_rev) = conflicted(&mut vault, "a\nY\n");
        let stale = RevHash::of(b"stale");

        for (expected, copy_expected) in [(&stale, &copy_rev), (&theirs, &stale)] {
            let result = vault.keep_theirs(&path, expected, &copy, copy_expected, &human());
            assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        }
        assert_eq!(text(&vault, copy.as_str()), "a\nY\n");
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    #[test]
    fn keep_copy_refuses_a_note_inside_the_copy() {
        let (_dir, mut vault) = setup();
        let copy = put(&mut vault, "Plan.md", "Copy\n", "hybrid");
        let kid = put(&mut vault, "Plan/kid.md", "Kid\n", "hybrid");
        for (path, expected) in [("Plan.md", &copy), ("Plan/kid.md", &kid)] {
            let result = vault.keep_copy(&note(path), expected, &note("Plan.md"), &copy, &human());
            assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        }
        assert!(vault.bin_entries().unwrap().is_empty());
    }

    #[test]
    fn editor_save_rejects_a_device_id_with_a_slash() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();
        vault.save(&path, b"X\n", Some(&base), &sync()).unwrap();

        let result = vault.save_editor(&path, (b"a\n", &base), b"Y\n", "../x", &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        assert_eq!(text(&vault, "notes/a.md"), "X\n");
    }

    #[test]
    fn editor_save_rejects_text_that_is_not_utf8() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();

        let result = vault.save_editor(&path, (b"a\n", &base), b"\xff\n", "me-laptop", &human());
        assert!(matches!(result, Err(VaultError::Io(_))));
        assert_eq!(text(&vault, "notes/a.md"), "a\n");
    }

    #[test]
    fn editor_save_returns_the_stored_bytes_for_crlf_input() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\n", None, &human()).unwrap();

        let saved = vault
            .save_editor(
                &path,
                (b"a\nb\n", &base),
                b"a\r\nB\r\n",
                "me-laptop",
                &human(),
            )
            .unwrap();
        let EditorSave::Saved { rev, bytes, .. } = saved else {
            panic!("expected a save");
        };
        assert_eq!(bytes, b"a\nB\n");
        assert_eq!(RevHash::of(&bytes), rev);
    }

    #[test]
    fn editor_save_merges_with_a_crlf_external_edit() {
        let (dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\nb\nc\n", None, &human()).unwrap();
        fs::write(dir.path().join("notes/a.md"), b"a\r\nb\r\nc\r\nd\r\n").unwrap();

        let saved = vault
            .save_editor(
                &path,
                (b"a\nb\nc\n", &base),
                b"A\nb\nc\n",
                "me-laptop",
                &human(),
            )
            .unwrap();
        assert!(matches!(saved, EditorSave::Saved { merged: true, .. }));
        assert_eq!(text(&vault, "notes/a.md"), "A\nb\nc\nd\n");
    }

    #[test]
    fn editor_save_over_non_utf8_disk_text_writes_a_conflict_copy() {
        let (dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();
        fs::write(dir.path().join("notes/a.md"), b"caf\xe9\n").unwrap();

        let saved = vault
            .save_editor(&path, (b"a\n", &base), b"typed\n", "me-laptop", &human())
            .unwrap();
        assert!(matches!(saved, EditorSave::Conflict { ref bytes, .. } if bytes == b"caf\xe9\n"));
        assert_eq!(text(&vault, "notes/a.conflict-me-laptop.md"), "typed\n");
    }

    #[test]
    fn editor_save_after_a_delete_writes_a_conflict_copy() {
        let (_dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();
        vault
            .writer_mut()
            .unwrap()
            .delete(&path, &base, &sync())
            .unwrap();

        let saved = vault
            .save_editor(&path, (b"a\n", &base), b"typed\n", "me-laptop", &human())
            .unwrap();
        assert_eq!(
            saved,
            EditorSave::Deleted {
                copy: note("notes/a.conflict-me-laptop.md"),
            },
        );
        assert_eq!(text(&vault, "notes/a.conflict-me-laptop.md"), "typed\n");
        assert!(vault.read(&path).is_err());
    }

    #[test]
    fn a_replaced_conflict_copy_keeps_what_was_written_in_it_in_history() {
        let (dir, mut vault) = setup();
        let path = note("notes/a.md");
        let base = vault.save(&path, b"a\n", None, &human()).unwrap();
        vault
            .writer_mut()
            .unwrap()
            .delete(&path, &base, &sync())
            .unwrap();
        let save = |vault: &mut Vault, typed: &[u8]| match vault
            .save_editor(&path, (b"a\n", &base), typed, "me", &human())
            .unwrap()
        {
            EditorSave::Deleted { copy } => copy,
            other => panic!("{other:?}"),
        };
        let copy = save(&mut vault, b"typed\n");
        let (_, rev) = vault.read(&copy).unwrap();
        vault
            .save(&copy, b"typed, then an hour more\n", Some(&rev), &human())
            .unwrap();
        save(&mut vault, b"a and a word\n");
        std::fs::write(dir.path().join(copy.as_str()), "by another program\n").unwrap();
        save(&mut vault, b"a and two words\n");

        assert_eq!(text(&vault, copy.as_str()), "a and two words\n");
        let versions: Vec<_> = vault
            .history(&copy)
            .unwrap()
            .iter()
            .map(|entry| vault.note_version(&copy, &entry.hash).unwrap())
            .collect();
        for written in [
            "typed\n",
            "typed, then an hour more\n",
            "a and a word\n",
            "by another program\n",
        ] {
            assert!(
                versions.iter().any(|version| version == written.as_bytes()),
                "{written:?} isn't in history",
            );
        }
    }

    #[test]
    fn conflict_copies_are_told_by_name() {
        assert!(is_conflict_copy(&note("notes/a.conflict-me-laptop.md")));
        assert!(is_conflict_copy(&note("a.conflict-d.conflict-d.md")));
        assert!(is_conflict_copy(&note("a.Conflict-d.md")));
        assert!(!is_conflict_copy(&note("notes/a.md")));
        assert!(!is_conflict_copy(&note("notes/a.conflict-.md")));
        assert!(!is_conflict_copy(&note("notes/a.conflict-d/b.md")));
    }

    #[test]
    fn conflict_original_is_the_note_beside_whose_copy_it_is() {
        let long = format!("notes/{}.md", "x".repeat(110));
        let notes: Vec<VaultPath> = [
            "notes/a.md",
            "other/b.md",
            "notes/a.conflict-d.md",
            "notes/Plan.md",
            long.as_str(),
        ]
        .into_iter()
        .map(note)
        .collect();
        let originals = ConflictOriginals::new(&notes);
        let original = |copy: &str| originals.of(&note(copy)).map(VaultPath::as_str);

        assert_eq!(original("notes/a.conflict-alice.md"), Some("notes/a.md"));
        // A copy of a copy.
        assert_eq!(
            original("notes/a.conflict-d.conflict-d.md"),
            Some("notes/a.conflict-d.md"),
        );
        let shortened = conflict_copy_path(&note(&long), "d").unwrap();
        assert_eq!(original(shortened.as_str()), Some(long.as_str()));
        // Named only in another case, as NTFS and APFS match it.
        assert_eq!(original("notes/plan.conflict-d.md"), Some("notes/Plan.md"));
        assert_eq!(original("notes/a.Conflict-D.md"), Some("notes/a.md"));
        // The note is in another folder, or gone.
        assert_eq!(original("notes/b.conflict-d.md"), None);
        assert_eq!(original("notes/c.conflict-d.md"), None);
        assert_eq!(original("notes/a.md"), None);
    }

    #[test]
    fn conflict_original_prefers_the_exact_name() {
        let notes: Vec<VaultPath> = ["A.md", "a.md"].into_iter().map(note).collect();
        assert_eq!(
            ConflictOriginals::new(&notes).of(&note("a.conflict-d.md")),
            Some(&note("a.md")),
        );
    }

    const PDF: &[u8] = b"%PDF-1.7\nreport";

    fn pdf_file() -> String {
        format!("{}.pdf", &RevHash::of(PDF).as_str()[..ID_LEN])
    }

    fn import(vault: &mut Vault, at: Option<usize>, actor: &Actor) -> Result<Imported> {
        let path = note("notes/a.md");
        let (_, rev) = vault.read(&path).unwrap();
        vault.import_attachment(&path, &rev, (PDF, Some("Q3 Report.pdf")), at, actor)
    }

    #[test]
    fn import_stores_the_file_and_appends_its_embed() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "hybrid");

        let imported = import(&mut vault, None, &human()).unwrap();
        let file = pdf_file();
        assert_eq!(imported.path, note(&format!(".attachments/{file}")));
        assert_eq!(imported.embed, format!("![[{file}|Q3 Report.pdf]]"));
        assert_eq!(vault.read(&imported.path).unwrap().0, PDF);
        let (bytes, rev) = vault.read(&note("notes/a.md")).unwrap();
        assert_eq!(rev, imported.note_rev);
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            format!(
                "---\ntitle: T\nwrite_policy: hybrid\n---\nText\n\n{}\n",
                imported.embed
            ),
        );
    }

    #[test]
    fn import_inserts_the_embed_as_its_own_block() {
        let cases = [
            ("a\n\nb\n", Some(2), "a\n\nE\n\nb\n"),
            ("a\nb\n", Some(0), "E\n\na\nb\n"),
            ("a", None, "a\n\nE\n"),
            ("", None, "E\n"),
            ("a\n", Some(9), "a\n\nE\n"),
        ];
        for (body, at, expected) in cases {
            assert_eq!(insert_block(body, at, "E"), expected, "{body:?} at {at:?}");
        }
    }

    #[test]
    fn import_moves_the_embed_past_the_block_it_would_split() {
        let fenced = "```\ncode\n\nmore\n```\n\nafter\n";
        let cases = [
            ("a\nb\n", Some(1), "a\nb\n\nE\n"),
            ("- a\n- b\n", Some(1), "- a\n- b\n\nE\n"),
            (fenced, Some(1), "```\ncode\n\nmore\n```\n\nE\n\nafter\n"),
            (fenced, Some(3), "```\ncode\n\nmore\n```\n\nE\n\nafter\n"),
        ];
        for (body, at, expected) in cases {
            assert_eq!(insert_block(body, at, "E"), expected, "{body:?} at {at:?}");
        }
    }

    #[test]
    fn import_keeps_frontmatter_and_review_block_in_place() {
        let text = "---\ntitle: T\n---\nBody\n<!-- cortex-review:start -->\nR\n<!-- cortex-review:end -->\n";
        assert_eq!(
            insert_block(text, None, "E"),
            "---\ntitle: T\n---\nBody\n\nE\n<!-- cortex-review:start -->\nR\n<!-- cortex-review:end -->\n",
        );
        assert_eq!(
            insert_block("---\ntitle: T\n---", None, "E"),
            "---\ntitle: T\n---\nE\n",
        );
    }

    #[test]
    fn import_reuses_identical_bytes_but_not_an_edited_file() {
        let (dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let first = import(&mut vault, None, &human()).unwrap();
        let again = import(&mut vault, None, &human()).unwrap();
        assert_eq!(again.path, first.path);

        fs::write(dir.path().join(first.path.as_str()), b"%PDF-1.7\nedited").unwrap();
        let third = import(&mut vault, None, &human()).unwrap();
        let stem = pdf_file().replace(".pdf", "-2.pdf");
        assert_eq!(third.path, note(&format!(".attachments/{stem}")));
        assert_eq!(vault.read(&first.path).unwrap().0, b"%PDF-1.7\nedited");
    }

    #[test]
    fn import_enforces_the_size_limit() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let path = note("notes/a.md");
        let (before, rev) = vault.read(&path).unwrap();

        let over = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        let result = vault.import_attachment(&path, &rev, (&over, None), None, &human());
        assert!(matches!(result, Err(VaultError::TooLarge { .. })));
        assert_eq!(vault.read(&path).unwrap().0, before);

        let at_limit = vec![0u8; MAX_ATTACHMENT_BYTES];
        let imported = vault
            .import_attachment(&path, &rev, (&at_limit, Some("blob.dat")), None, &human())
            .unwrap();
        assert!(imported.path.as_str().ends_with(".dat"));
    }

    #[test]
    fn import_with_a_stale_rev_writes_nothing() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        vault
            .save(&note("notes/a.md"), b"Changed\n", Some(&rev), &human())
            .unwrap();

        let result =
            vault.import_attachment(&note("notes/a.md"), &rev, (PDF, None), None, &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        assert!(!dir.path().join(".attachments").join(pdf_file()).exists());
    }

    #[test]
    fn agent_import_follows_the_note_policy() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "human_locked");
        let result = import(&mut vault, None, &agent());
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));
    }

    #[test]
    fn import_into_an_attachment_is_refused() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let imported = import(&mut vault, None, &human()).unwrap();
        let (_, rev) = vault.read(&imported.path).unwrap();

        let result = vault.import_attachment(&imported.path, &rev, (PDF, None), None, &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    fn png_file() -> String {
        format!("{}.png", &RevHash::of(PNG).as_str()[..ID_LEN])
    }

    fn cover(vault: &mut Vault, bytes: &[u8], actor: &Actor) -> Result<(VaultPath, RevHash)> {
        cover_on(vault, "notes/a.md", bytes, actor)
    }

    fn cover_on(
        vault: &mut Vault,
        path: &str,
        bytes: &[u8],
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let path = note(path);
        let (_, rev) = vault.read(&path).unwrap();
        vault.set_cover(&path, &rev, (bytes, Some("Beach.png")), actor)
    }

    #[test]
    fn set_cover_stores_the_image_and_sets_the_key_in_one_commit() {
        let (_dir, mut vault) = setup();
        let text_before = "---\n# keep me\ntitle: T\nwrite_policy: hybrid\n---\nBody\n<!-- cortex-review:start -->\nR\n<!-- cortex-review:end -->\n";
        vault
            .save(&note("notes/a.md"), text_before.as_bytes(), None, &human())
            .unwrap();
        let versions = vault.history(&note("notes/a.md")).unwrap().len();

        let (stored, rev) = cover(&mut vault, PNG, &human()).unwrap();
        let file = png_file();
        assert_eq!(stored, note(&format!(".attachments/{file}")));
        assert_eq!(vault.read(&stored).unwrap().0, PNG);
        let (_, current) = vault.read(&note("notes/a.md")).unwrap();
        assert_eq!(current, rev);
        assert_eq!(
            text(&vault, "notes/a.md"),
            format!(
                "---\n# keep me\ntitle: T\nwrite_policy: hybrid\ncover: {file}\n---\nBody\n<!-- cortex-review:start -->\nR\n<!-- cortex-review:end -->\n"
            ),
        );
        // One write of the note: one more version in its history.
        assert_eq!(
            vault.history(&note("notes/a.md")).unwrap().len(),
            versions + 1
        );
    }

    #[test]
    fn set_cover_replaces_the_cover_and_keeps_the_old_file() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let (first, _) = cover(&mut vault, PNG, &human()).unwrap();
        let gif = b"GIF89a-other";
        let (second, _) = cover(&mut vault, gif, &human()).unwrap();

        assert!(second.as_str().ends_with(".gif"));
        assert_eq!(vault.read(&first).unwrap().0, PNG);
        let name = attachment_name(&second);
        assert_eq!(
            text(&vault, "notes/a.md"),
            format!("---\ntitle: T\nwrite_policy: hybrid\ncover: {name}\n---\nText\n"),
        );

        // The same image again reuses its file.
        let (again, _) = cover(&mut vault, PNG, &human()).unwrap();
        assert_eq!(again, first);
    }

    #[test]
    fn set_cover_adds_frontmatter_to_a_note_without_any() {
        let (_dir, mut vault) = setup();
        vault
            .save(&note("notes/a.md"), b"Just text\n", None, &human())
            .unwrap();
        cover(&mut vault, PNG, &human()).unwrap();
        assert_eq!(
            text(&vault, "notes/a.md"),
            format!("---\ncover: {}\n---\nJust text\n", png_file()),
        );
    }

    #[test]
    fn set_cover_refuses_what_it_cannot_do_and_writes_nothing() {
        let (dir, mut vault) = setup();
        let unreadable = [
            "---\ntitle: [unclosed\n---\nBody\n",
            "---\ntitle: never closed\n",
        ];
        for (index, text_before) in unreadable.into_iter().enumerate() {
            let path = format!("notes/broken-{index}.md");
            vault
                .save(&note(&path), text_before.as_bytes(), None, &human())
                .unwrap();
            let result = cover_on(&mut vault, &path, PNG, &human());
            assert!(
                matches!(result, Err(VaultError::FrontmatterInvalid)),
                "{text_before:?}: {result:?}",
            );
            assert_eq!(text(&vault, &path), text_before);
        }

        put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        for not_image in [PDF, b"plain text".as_slice()] {
            let result = cover(&mut vault, not_image, &human());
            assert!(matches!(result, Err(VaultError::NotAnImage(_))));
        }
        let over = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        let result = cover(&mut vault, &over, &human());
        assert!(matches!(result, Err(VaultError::TooLarge { .. })));
        assert!(!dir.path().join(".attachments").exists());
        assert_eq!(
            text(&vault, "notes/a.md"),
            "---\ntitle: T\nwrite_policy: hybrid\n---\nText\n"
        );
    }

    #[test]
    fn set_cover_with_a_stale_rev_writes_nothing() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        vault
            .save(&note("notes/a.md"), b"Changed\n", Some(&rev), &human())
            .unwrap();
        let result = vault.set_cover(&note("notes/a.md"), &rev, (PNG, None), &human());
        assert!(matches!(result, Err(VaultError::StaleRev { .. })));
        assert!(!dir.path().join(".attachments").join(png_file()).exists());
    }

    #[test]
    fn agent_cover_follows_the_note_policy() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "notes/locked.md", "Text\n", "human_locked");
        let result = cover_on(&mut vault, "notes/locked.md", PNG, &agent());
        assert!(matches!(result, Err(VaultError::PolicyDenied { .. })));

        put(&mut vault, "notes/open.md", "Text\n", "hybrid");
        assert!(cover_on(&mut vault, "notes/open.md", PNG, &agent()).is_ok());
    }

    fn hit_titles(vault: &Vault, query: &str) -> Vec<(String, String)> {
        vault
            .search(query, 10)
            .unwrap()
            .into_iter()
            .map(|hit| (hit.path, hit.title))
            .collect()
    }

    #[test]
    fn imported_pdf_text_is_searchable_under_its_display_name() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let pdf = pdf_with_pages(&["Quarterly revenue grew"]);
        let imported = vault
            .import_attachment(
                &note("notes/a.md"),
                &rev,
                (&pdf, Some("Q3.pdf")),
                None,
                &human(),
            )
            .unwrap();
        vault.flush_attachment_index();

        let expected = (imported.path.as_str().to_owned(), "Q3.pdf".to_owned());
        assert_eq!(hit_titles(&vault, "quarterly"), vec![expected]);

        let (_, rev) = vault.read(&imported.path).unwrap();
        vault
            .writer_mut()
            .unwrap()
            .delete(&imported.path, &rev, &human())
            .unwrap();
        vault.attachments.enqueue(imported.path.clone());
        vault.flush_attachment_index();
        assert!(hit_titles(&vault, "quarterly").is_empty());
    }

    #[test]
    fn reopening_indexes_attachments_added_by_other_apps() {
        let (dir, vault) = setup();
        drop(vault);
        let folder = dir.path().join(".attachments");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("0123456789ab.pdf"),
            pdf_with_pages(&["Dropped in"]),
        )
        .unwrap();

        let vault = open(dir.path());
        vault.flush_attachment_index();
        let expected = (
            ".attachments/0123456789ab.pdf".to_owned(),
            "0123456789ab.pdf".to_owned(),
        );
        assert_eq!(hit_titles(&vault, "dropped"), vec![expected]);
        drop(vault);

        fs::remove_file(folder.join("0123456789ab.pdf")).unwrap();
        let vault = open(dir.path());
        assert!(hit_titles(&vault, "dropped").is_empty());
    }

    #[test]
    fn notes_lists_titles_and_icons_by_path_without_attachments() {
        let (_dir, mut vault) = setup();
        assert!(vault.notes().unwrap().is_empty());

        let rev = put(&mut vault, "projects/b.md", "Text\n", "hybrid");
        let with_icon = "---\ntitle: A\nicon: \" 🧠 \"\n---\nText\n";
        vault
            .save(&note("inbox/a.md"), with_icon.as_bytes(), None, &human())
            .unwrap();
        vault
            .import_attachment(&note("projects/b.md"), &rev, (PDF, None), None, &human())
            .unwrap();
        vault.flush_attachment_index();

        let listing = |path: &str, title: &str, icon: Option<&str>| NoteListing {
            path: path.to_owned(),
            title: title.to_owned(),
            icon: icon.map(str::to_owned),
            agent_threads: 0,
        };
        let notes = vec![
            listing("inbox/a.md", "A", Some("🧠")),
            listing("projects/b.md", "T", None),
        ];
        assert_eq!(vault.notes().unwrap(), notes);
    }

    #[test]
    fn embedding_note_is_the_first_note_embedding_the_attachment() {
        let (_dir, mut vault) = setup();
        let rev_b = put(&mut vault, "projects/b.md", "Text\n", "hybrid");
        let rev_a = put(&mut vault, "inbox/a.md", "Text\n", "hybrid");
        let imported = vault
            .import_attachment(&note("projects/b.md"), &rev_b, (PDF, None), None, &human())
            .unwrap();
        let attachment = imported.path.as_str();
        assert_eq!(
            vault.embedding_note(attachment).unwrap(),
            Some(("projects/b.md".to_owned(), "T".to_owned())),
        );

        vault
            .import_attachment(&note("inbox/a.md"), &rev_a, (PDF, None), None, &human())
            .unwrap();
        assert_eq!(
            vault
                .embedding_note(attachment)
                .unwrap()
                .map(|(path, _)| path),
            Some("inbox/a.md".to_owned()),
        );
        assert_eq!(vault.embedding_note(".attachments/none.pdf").unwrap(), None);
    }

    fn title_of(vault: &Vault, query: &str) -> String {
        vault.flush_attachment_index();
        let hits = hit_titles(vault, query);
        assert_eq!(hits.len(), 1, "{hits:?}");
        hits[0].1.clone()
    }

    #[test]
    fn attachment_title_follows_the_embedding_notes() {
        let (dir, mut vault) = setup();
        let folder = dir.path().join(".attachments");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("0123456789ab.pdf"), pdf_with_pages(&["Budget"])).unwrap();
        drop(vault);
        vault = open(dir.path());
        assert_eq!(title_of(&vault, "budget"), "0123456789ab.pdf");

        let embed = |alias: &str| format!("Text\n\n![[0123456789ab.pdf|{alias}]]\n");
        let rev = put(&mut vault, "notes/a.md", &embed("Plan.pdf"), "hybrid");
        assert_eq!(title_of(&vault, "budget"), "Plan.pdf");

        let path = note("notes/a.md");
        let rev = vault
            .save(&path, embed("Final.pdf").as_bytes(), Some(&rev), &human())
            .unwrap();
        assert_eq!(title_of(&vault, "budget"), "Final.pdf");

        vault.save(&path, b"Text\n", Some(&rev), &human()).unwrap();
        assert_eq!(title_of(&vault, "budget"), "0123456789ab.pdf");
    }

    #[test]
    fn rescan_retitles_after_outside_edits_drop_or_delete_an_embed() {
        let (dir, mut vault) = setup();
        let folder = dir.path().join(".attachments");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("0123456789ab.pdf"), pdf_with_pages(&["Budget"])).unwrap();
        let embed = |alias: &str| format!("Text\n\n![[0123456789ab.pdf|{alias}]]\n");
        put(&mut vault, "notes/a.md", &embed("Plan.pdf"), "hybrid");
        put(&mut vault, "notes/b.md", &embed("Other.pdf"), "hybrid");
        assert_eq!(title_of(&vault, "budget"), "Plan.pdf");

        // The embed is edited out in another app: the title falls to the other note.
        fs::write(dir.path().join("notes/a.md"), "Text, no embed now\n").unwrap();
        vault.rescan().unwrap();
        assert_eq!(title_of(&vault, "budget"), "Other.pdf");

        // The last embedding note is deleted: the file name comes back.
        fs::remove_file(dir.path().join("notes/b.md")).unwrap();
        vault.rescan().unwrap();
        assert_eq!(title_of(&vault, "budget"), "0123456789ab.pdf");
    }

    #[test]
    fn reopening_retitles_after_notes_edited_elsewhere() {
        let (dir, mut vault) = setup();
        let rev = put(&mut vault, "notes/a.md", "Text\n", "hybrid");
        let pdf = pdf_with_pages(&["Roadmap"]);
        vault
            .import_attachment(
                &note("notes/a.md"),
                &rev,
                (&pdf, Some("Old.pdf")),
                None,
                &human(),
            )
            .unwrap();
        assert_eq!(title_of(&vault, "roadmap"), "Old.pdf");
        drop(vault);

        let file = dir.path().join("notes/a.md");
        let text = fs::read_to_string(&file)
            .unwrap()
            .replace("|Old.pdf]]", "|New.pdf]]");
        fs::write(&file, text).unwrap();
        let vault = open(dir.path());
        assert_eq!(title_of(&vault, "roadmap"), "New.pdf");
    }

    #[test]
    fn an_attachment_without_text_is_stamped_and_found_by_title() {
        let (dir, vault) = setup();
        let folder = dir.path().join(".attachments");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("0123456789ab.pdf"), b"%PDF-1.7\ndamaged").unwrap();
        drop(vault);

        // An indexed row carries its stamp, so the file is not retried until it changes.
        let vault = open(dir.path());
        assert_eq!(title_of(&vault, "0123456789ab"), "0123456789ab.pdf");
    }

    #[test]
    fn ticks_a_dated_task_from_the_calendar_through_the_writer() {
        let (_dir, mut vault) = setup();
        put(
            &mut vault,
            "todo.md",
            "- [ ] Pay 📅 2026-12-10\n",
            "human_locked",
        );
        let (_, tasks) = vault.calendar("2026-12-10", "2026-12-10").unwrap();
        let task = &tasks[0];
        assert_eq!((task.task.line, task.task.done), (5, false));
        assert_eq!(vault.overdue_tasks("2026-12-11").unwrap(), tasks);

        let rev = vault
            .set_task_done(&note("todo.md"), 5, &task.rev_hash, true, &human())
            .unwrap();
        assert!(text(&vault, "todo.md").ends_with("- [x] Pay 📅 2026-12-10\n"));
        let (_, tasks) = vault.calendar("2026-12-10", "2026-12-10").unwrap();
        assert!(tasks[0].task.done);
        assert_eq!(tasks[0].rev_hash, rev);
        assert_eq!(vault.overdue_tasks("2026-12-11").unwrap(), vec![]);
        assert_eq!(vault.history(&note("todo.md")).unwrap().len(), 1);

        // A stale rev or a line that is no task writes nothing.
        let stale = vault.set_task_done(&note("todo.md"), 5, &task.rev_hash, false, &human());
        assert!(matches!(stale, Err(VaultError::StaleRev { .. })));
        let not_task = vault.set_task_done(&note("todo.md"), 2, &rev, false, &human());
        assert!(matches!(not_task, Err(VaultError::NotFound(_))));
        assert!(text(&vault, "todo.md").ends_with("- [x] Pay 📅 2026-12-10\n"));
    }

    #[test]
    fn a_new_task_goes_to_today_or_a_chosen_page_and_lists_at_once() {
        let (_dir, mut vault) = setup();
        let today = LocalTime {
            date: "2026-12-09",
            time: "08:00",
        };
        let (inbox, _) = vault
            .add_task(None, "Call the\nbank", None, today, &human())
            .unwrap();
        assert_eq!(inbox.as_str(), "inbox/2026-12-09.md");
        assert!(text(&vault, "inbox/2026-12-09.md").ends_with("---\n- [ ] Call the bank #task\n"));

        put(&mut vault, "plan.md", "Ideas\n", "human_locked");
        let (page, rev) = vault
            .add_task(
                Some(&note("plan.md")),
                "Ship",
                Some("2026-12-12"),
                today,
                &human(),
            )
            .unwrap();
        assert!(text(&vault, "plan.md").ends_with("Ideas\n\n- [ ] Ship 📅 2026-12-12\n"));
        let query = TaskQuery {
            status: crate::TaskStatus::Open,
            due: crate::DueFilter::Any,
            page: Some(page.as_str()),
            tag: None,
            marked_only: true,
            limit: 10,
        };
        let listed = vault.tasks(&query).unwrap();
        assert_eq!(listed[0].task.due.as_deref(), Some("2026-12-12"));
        assert_eq!(listed[0].rev_hash, rev);

        // Blank text, a date that isn't one, or a missing page write nothing.
        let refused = [
            vault.add_task(None, " \n", None, today, &human()),
            vault.add_task(None, "Pay", Some("2026-02-30"), today, &human()),
        ];
        for result in refused {
            assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        }
        let missing = vault.add_task(Some(&note("gone.md")), "Pay", None, today, &human());
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
        assert!(text(&vault, "inbox/2026-12-09.md").ends_with("- [ ] Call the bank #task\n"));
    }

    #[test]
    fn an_event_page_is_made_with_its_date_in_one_write() {
        let (_dir, mut vault) = setup();
        let mut event = draft("Standup", "");
        event
            .properties
            .insert(Value::from("date"), Value::from("2026-12-10"));
        let (path, _) = vault.create_titled_note("", &event, &human()).unwrap();
        assert!(text(&vault, path.as_str()).contains("write_policy: hybrid\ndate: 2026-12-10\n"));
        let (events, _) = vault.calendar("2026-12-10", "2026-12-10").unwrap();
        assert_eq!(events[0].path, "standup.md");
    }

    #[test]
    fn edits_properties_as_the_note_is_now_without_a_conflict_copy() {
        let (dir, mut vault) = setup();
        put(&mut vault, "trip.md", "Body\n", "hybrid");
        let path = note("trip.md");
        let set = |value: &str| Some(Value::from(value));
        vault
            .edit_properties(
                &path,
                &[("date", set("2026-12-10")), ("end", set("2026-12-10"))],
                &human(),
            )
            .unwrap();
        // Another app's write since is kept; `None` removes a key.
        let edited = text(&vault, "trip.md").replace("Body", "Body, edited elsewhere");
        fs::write(dir.path().join("trip.md"), &edited).unwrap();
        vault
            .edit_properties(
                &path,
                &[("date", set("2026-12-08")), ("end", None)],
                &human(),
            )
            .unwrap();
        let now = text(&vault, "trip.md");
        assert!(now.contains("date: 2026-12-08\n"));
        assert!(!now.contains("end:"));
        assert!(now.ends_with("Body, edited elsewhere\n"));
        let (events, _) = vault.calendar("2026-12-08", "2026-12-10").unwrap();
        assert_eq!(events[0].dates.end, "2026-12-08");
        let names = fs::read_dir(dir.path()).unwrap();
        let names: Vec<_> = names.map(|entry| entry.unwrap().file_name()).collect();
        assert!(
            !names
                .iter()
                .any(|name| name.to_string_lossy().contains("conflict"))
        );
    }

    #[test]
    fn edits_properties_of_a_crlf_note_with_one_line_ending() {
        let (dir, mut vault) = setup();
        let crlf = "---\r\ntags: [a]\r\n---\r\nLine one\r\nLine two\r\n";
        outside(dir.path(), "win.md", crlf);
        vault.rescan().unwrap();
        let tags = Value::Sequence(vec![Value::from("a"), Value::from("b")]);
        vault
            .edit_properties(&note("win.md"), &[("tags", Some(tags))], &human())
            .unwrap();
        let saved = fs::read_to_string(dir.path().join("win.md")).unwrap();
        assert_eq!(saved, "---\ntags:\n- a\n- b\n---\nLine one\nLine two\n");
    }

    #[test]
    fn edits_properties_of_a_note_whose_fence_has_trailing_spaces() {
        let (dir, mut vault) = setup();
        outside(dir.path(), "spaced.md", "---\ntitle: Kept\n--- \nBody\n");
        vault.rescan().unwrap();
        vault
            .edit_properties(
                &note("spaced.md"),
                &[("status", Some(Value::from("done")))],
                &human(),
            )
            .unwrap();
        let saved = fs::read_to_string(dir.path().join("spaced.md")).unwrap();
        assert_eq!(saved, "---\ntitle: Kept\nstatus: done\n---\nBody\n");
    }

    fn rejected<T: std::fmt::Debug>(result: Result<T>) -> bool {
        matches!(result, Err(VaultError::FrontmatterRejected { .. }))
    }

    // Humans may write any frontmatter; what the app builds for them must fit docs/01 §2.
    #[test]
    fn frontmatter_the_app_builds_must_fit_the_spec() {
        let (dir, mut vault) = setup();
        let mut odd = draft("Odd", "");
        odd.properties
            .insert(Value::from("status"), Value::from("draft"));
        assert!(rejected(vault.create_titled_note("", &odd, &human())));
        assert!(!dir.path().join("odd.md").exists());

        outside(dir.path(), "kept.md", "---\nstatus: draft\n---\nBody\n");
        vault.rescan().unwrap();
        let path = note("kept.md");
        let mut set =
            |key, value: Value| vault.edit_properties(&path, &[(key, Some(value))], &human());
        assert!(rejected(set("status", Value::from(3))));
        assert!(rejected(set("tags", Value::from("solo"))));
        // A key the note already had stays as it is while others change.
        set("date", Value::from("2026-12-10")).unwrap();
        let kept = text(&vault, "kept.md");
        assert!(kept.starts_with("---\nstatus: draft\ndate: 2026-12-10\n---\n"));
    }
}
