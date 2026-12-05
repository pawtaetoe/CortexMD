use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_norway::{Mapping, Value};

use crate::actor::{Actor, ActorKind};
use crate::attachment::{FileKind, ID_LEN, MAX_ATTACHMENT_BYTES, embed_line};
use crate::attachment_index::AttachmentIndexer;
use crate::diff::{DiffLine, line_diff};
use crate::envelope::Envelope;
use crate::error::{Result, VaultError};
use crate::hash::RevHash;
use crate::index_db::SearchHit;
use crate::indexer::{Indexer, note_files};
use crate::links::{code_free_lines, rewrite_links};
use crate::merge::{Merge, merge};
use crate::path::{MAX_PATH_CHARS, MAX_SEGMENT_BYTES, VaultPath, fold};
use crate::policy::{AgentOp, WritePolicy, authorize};
use crate::state_db::HistoryEntry;
use crate::text_extractor::TextExtractor;
use crate::writer::{Change, VaultWriter, normalize_text};

// Retries of a read-modify-write that lost a compare-and-swap race.
const MAX_WRITE_ATTEMPTS: usize = 3;
const MAX_SLUG_SUFFIX: usize = 100;
// Path-hash chars appended to shortened conflict-copy names.
const CONFLICT_TAG_LEN: usize = 8;
// Keeps generated slugs well under the 120-byte segment limit.
const MAX_SLUG_BYTES: usize = 80;
// Each note type and the top-level folder its notes live in (docs/01 §1).
pub const TYPE_FOLDERS: &[(&str, &str)] = &[
    ("project", "projects"),
    ("essay", "essays"),
    ("meeting", "meetings"),
    ("handoff", "handoffs"),
    ("entity", "entities"),
    ("inbox", "inbox"),
];

#[derive(Clone, Debug)]
pub struct NoteDraft {
    pub title: String,
    pub note_type: String,
    pub body: String,
    pub tags: Vec<String>,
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
    writer: VaultWriter,
    indexer: Indexer,
    attachments: AttachmentIndexer,
}

impl Vault {
    // Extracts attachment text with the `cortex-extract` helper shipped beside the app.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(root, TextExtractor::beside_current_exe())
    }

    pub fn open_with(root: impl AsRef<Path>, extractor: TextExtractor) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        let writer = VaultWriter::open(&root)?;
        let mut indexer = Indexer::open(&root)?;
        indexer.scan()?;
        let attachments = AttachmentIndexer::start(&root, extractor)?;
        // Every attachment: titles may follow notes edited while the vault was closed.
        for path in indexer.attachment_paths()? {
            attachments.enqueue(path);
        }
        Ok(Self {
            root,
            writer,
            indexer,
            attachments,
        })
    }

    pub fn read(&self, path: &VaultPath) -> Result<(Vec<u8>, RevHash)> {
        self.writer.read(path)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.indexer.search(query, limit)
    }

    pub fn backlinks(&self, path: &VaultPath) -> Result<Vec<String>> {
        self.indexer.backlinks(path)
    }

    // Every note as (path, title), by path; attachments excluded.
    pub fn notes(&self) -> Result<Vec<(String, String)>> {
        self.indexer.notes()
    }

    // The note, by path, that embeds `attachment`, as `(path, title)`; search hits on an
    // attachment's text open it.
    pub fn embedding_note(&self, attachment: &str) -> Result<Option<(String, String)>> {
        self.indexer.embedding_note(attachment)
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        self.writer.history(path)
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
        self.writer.history_version(version)
    }

    // Saves a whole note; an agent may only rewrite notes whose policy allows it.
    pub fn save(
        &mut self,
        path: &VaultPath,
        bytes: &[u8],
        expected: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<RevHash> {
        if actor.kind == ActorKind::Agent
            && let Ok((current, _)) = self.read_text(path)
        {
            check_policy(actor, AgentOp::PatchReplace, path, &current)?;
        }
        let change = Change::Write {
            path: path.clone(),
            bytes: bytes.to_vec(),
            expected: expected.cloned(),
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
        let (base_text, edited_text) = (utf8(&base)?, utf8(&edited)?);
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
            let (disk, rev) = match self.writer.read(path) {
                Err(VaultError::NotFound(_)) => {
                    return self.save_deleted(path, &edited, device_id, actor);
                }
                result => result?,
            };
            // Text another app saved in another encoding cannot merge.
            let normalized = normalize_text(&disk);
            let outcome = std::str::from_utf8(&normalized)
                .map_or(Merge::Conflict, |disk| merge(base_text, disk, edited_text));
            match outcome {
                Merge::Clean(text) => (bytes, merged, expected) = (text.into_bytes(), true, rev),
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
        let existing = match self.writer.read(&copy) {
            Ok((_, rev)) => Some(rev),
            Err(VaultError::NotFound(_)) => None,
            Err(error) => return Err(error),
        };
        self.save(&copy, bytes, existing.as_ref(), actor)?;
        Ok(copy)
    }

    // Agent-facing create: `slug_path` is `<folder>/<kebab-slug>` and must match the type folder.
    pub fn create_note(
        &mut self,
        slug_path: &str,
        draft: &NoteDraft,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let invalid = |reason| VaultError::PathInvalid {
            path: slug_path.to_owned(),
            reason,
        };
        let folder = folder_for(&draft.note_type).ok_or_else(|| invalid("unknown note type"))?;
        let mut segments = slug_path.split('/');
        if segments.next() != Some(folder) {
            return Err(invalid("folder does not match the note type"));
        }
        let slugs: Vec<&str> = segments.collect();
        if slugs.is_empty() || !slugs.iter().all(|slug| is_kebab(slug)) {
            return Err(invalid("slug must be lowercase kebab-case"));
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
        let base = slugify(&draft.title);
        for attempt in 1..=MAX_SLUG_SUFFIX {
            let name = match attempt {
                1 => base.clone(),
                n => format!("{base}-{n}"),
            };
            let joined = match folder {
                "" => name,
                folder => format!("{folder}/{name}"),
            };
            let path = VaultPath::parse(&format!("{joined}.md"))?;
            match self.create(&path, draft, actor) {
                Err(VaultError::AlreadyExists(_)) => continue,
                result => return result.map(|rev| (path, rev)),
            }
        }
        Err(VaultError::AlreadyExists(format!("{folder}/{base}")))
    }

    // New child of `parent` titled `title`, in the sibling folder named after the parent's
    // slug (docs/01 §1, Sub-Pages). It takes the parent's note type, else the type its top
    // folder holds, else `entity`.
    pub fn create_sub_page(
        &mut self,
        parent: &VaultPath,
        title: &str,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        if !parent.is_note() {
            return Err(VaultError::PathInvalid {
                path: parent.as_str().to_owned(),
                reason: "only a note can hold sub-pages",
            });
        }
        let folder = parent.as_str().trim_end_matches(".md");
        let draft = NoteDraft {
            title: title.to_owned(),
            note_type: self.sub_page_type(parent)?,
            body: String::new(),
            tags: Vec::new(),
        };
        self.create_titled_note(folder, &draft, actor)
    }

    fn sub_page_type(&self, parent: &VaultPath) -> Result<String> {
        let declared = match self.read(parent) {
            Ok((bytes, _)) => String::from_utf8(bytes).ok().and_then(|text| {
                let map = Envelope::split(&text).frontmatter_map()?;
                map.get("type")?.as_str().map(str::to_owned)
            }),
            Err(VaultError::NotFound(_)) => None,
            Err(error) => return Err(error),
        };
        let top = parent.as_str().split('/').next().unwrap_or_default();
        let by_folder = TYPE_FOLDERS
            .iter()
            .find(|(_, folder)| *folder == top)
            .map(|(kind, _)| *kind);
        Ok(declared
            .filter(|kind| folder_for(kind).is_some())
            .or(by_folder.map(str::to_owned))
            .unwrap_or_else(|| "entity".to_owned()))
    }

    // Appends `- HH:MM text` to today's inbox note, creating it if needed (docs/02 §3).
    pub fn capture(
        &mut self,
        text: &str,
        source_url: Option<&str>,
        at: LocalTime,
        actor: &Actor,
    ) -> Result<VaultPath> {
        let path = VaultPath::parse(&format!("inbox/{}.md", at.date))?;
        let mut line = format!("- {} {}", at.time, single_line(text));
        if let Some(url) = source_url {
            line.push_str(&format!(" ([source](<{}>))", link_destination(url)));
        }
        line.push('\n');

        let mut last_error = None;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let (bytes, expected) = match self.writer.read(&path) {
                Ok((mut bytes, rev)) => {
                    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
                        bytes.push(b'\n');
                    }
                    bytes.extend_from_slice(line.as_bytes());
                    (bytes, Some(rev))
                }
                Err(VaultError::NotFound(_)) => {
                    let draft = NoteDraft {
                        title: at.date.to_owned(),
                        note_type: "inbox".to_owned(),
                        body: line.clone(),
                        tags: Vec::new(),
                    };
                    (note_markdown(&draft, actor)?.into_bytes(), None)
                }
                Err(error) => return Err(error),
            };
            let change = Change::Write {
                path: path.clone(),
                bytes,
                expected,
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
        let (from_slug, to_slug) = (slug_of(from), slug_of(to));
        if fold(to_slug).starts_with(&format!("{}/", fold(from_slug))) {
            return Err(invalid("a page cannot move into its own sub-pages"));
        }
        let moved = self.moved_pages(from_slug, to_slug)?;
        let rename = |slug: &str| renamed_slug(slug, from_slug, to_slug);

        let mut changes = Vec::new();
        for page in &moved {
            let (text, rev) = self.read_text(&page.from)?;
            if &page.from == from && &rev != expected {
                return Err(VaultError::StaleRev {
                    path: from.as_str().to_owned(),
                    current: rev,
                });
            }
            check_policy(actor, AgentOp::MoveSubject, &page.from, &text)?;
            let text = rewrite_body(&text, rename).unwrap_or(text);
            changes.push(Change::Write {
                path: page.to.clone(),
                bytes: text.into_bytes(),
                expected: None,
            });
            changes.push(Change::Delete {
                path: page.from.clone(),
                expected: rev,
            });
        }
        for referrer in self.referrers(&moved)? {
            let (text, rev) = self.read_text(&referrer)?;
            let Some(rewritten) = rewrite_body(&text, rename) else {
                continue;
            };
            check_policy(actor, AgentOp::MoveReferrer, &referrer, &text)?;
            changes.push(Change::Write {
                path: referrer,
                bytes: rewritten.into_bytes(),
                expected: Some(rev),
            });
        }
        self.commit(changes, actor)?;
        Ok(moved)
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
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(VaultError::TooLarge {
                size: bytes.len(),
                limit: MAX_ATTACHMENT_BYTES,
            });
        }
        if !note.is_note() {
            return Err(VaultError::PathInvalid {
                path: note.as_str().to_owned(),
                reason: "attachments embed only in notes",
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
        check_policy(actor, AgentOp::PatchReplace, note, &text)?;
        let (path, is_new) = self.attachment_slot(bytes, name)?;
        let file = path.as_str().rsplit('/').next().unwrap_or_default();
        let embed = embed_line(file, name);

        let mut changes = Vec::new();
        if is_new {
            changes.push(Change::Write {
                path: path.clone(),
                bytes: bytes.to_vec(),
                expected: None,
            });
        }
        changes.push(Change::Write {
            path: note.clone(),
            bytes: insert_block(&text, at, &embed).into_bytes(),
            expected: Some(expected.clone()),
        });
        let note_rev = self
            .commit(changes, actor)?
            .pop()
            .flatten()
            .ok_or_else(|| VaultError::NotFound(note.as_str().to_owned()))?;
        Ok(Imported {
            path,
            embed,
            note_rev,
        })
    }

    // `.attachments/<id>.<ext>`, reused while it holds these bytes, else `<id>-N`.
    fn attachment_slot(&self, bytes: &[u8], name: Option<&str>) -> Result<(VaultPath, bool)> {
        let hash = RevHash::of(bytes);
        let id = &hash.as_str()[..ID_LEN];
        let ext = FileKind::sniff(bytes).extension(name);
        for attempt in 1..=MAX_SLUG_SUFFIX {
            let stem = match attempt {
                1 => id.to_owned(),
                n => format!("{id}-{n}"),
            };
            let path = VaultPath::parse(&format!(".attachments/{stem}.{ext}"))?;
            match self.writer.read(&path) {
                Ok((_, existing)) if existing == hash => return Ok((path, false)),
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
        self.save(path, markdown.as_bytes(), None, actor)
    }

    fn commit(&mut self, changes: Vec<Change>, actor: &Actor) -> Result<Vec<Option<RevHash>>> {
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        let results = self.writer.commit(changes, actor)?;
        // Notes first, so an attachment's title can come from its embed.
        let (notes, mut attachments): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(VaultPath::is_note);
        for path in &notes {
            // Embeds before and after, so added, renamed and dropped aliases all retitle.
            attachments.extend(self.indexer.embedded_attachments(path)?);
            self.indexer.refresh(path)?;
            attachments.extend(self.indexer.embedded_attachments(path)?);
        }
        let mut queued = HashSet::new();
        for path in attachments {
            if queued.insert(path.clone()) {
                self.attachments.enqueue(path);
            }
        }
        Ok(results)
    }

    #[cfg(test)]
    fn flush_attachment_index(&self) {
        self.attachments.flush();
    }

    fn read_text(&self, path: &VaultPath) -> Result<(String, RevHash)> {
        let (bytes, rev) = self.writer.read(path)?;
        Ok((utf8(&bytes)?.to_owned(), rev))
    }

    // The page plus every note in its same-named sub-page folder (docs/01 §1).
    fn moved_pages(&self, from_slug: &str, to_slug: &str) -> Result<Vec<Moved>> {
        let mut pages = vec![Moved {
            from: VaultPath::parse(&format!("{from_slug}.md"))?,
            to: VaultPath::parse(&format!("{to_slug}.md"))?,
        }];
        let mut children = note_files(&self.root, &self.root.join(from_slug))?;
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

// Long note names are shortened and tagged with a path hash to stay unique.
fn conflict_copy_path(path: &VaultPath, device_id: &str) -> Result<VaultPath> {
    let invalid = |reason| VaultError::PathInvalid {
        path: device_id.to_owned(),
        reason,
    };
    if device_id.contains('/') {
        return Err(invalid("device id must be one path segment"));
    }
    let slug = slug_of(path);
    let (dir, stem) = match slug.rsplit_once('/') {
        Some((dir, stem)) => (format!("{dir}/"), stem),
        None => (String::new(), slug),
    };
    let suffix = format!(".conflict-{device_id}.md");
    let room = MAX_SEGMENT_BYTES
        .min(MAX_PATH_CHARS.saturating_sub(dir.len()))
        .checked_sub(suffix.len())
        .ok_or_else(|| invalid("device id is too long"))?;
    if stem.len() <= room {
        return VaultPath::parse(&format!("{dir}{stem}{suffix}"));
    }
    let hash = RevHash::of(path.as_str().as_bytes());
    let tag = &hash.as_str()[..CONFLICT_TAG_LEN];
    let keep = room
        .checked_sub(tag.len() + 1)
        .ok_or_else(|| invalid("device id is too long"))?;
    let cut = (0..=keep)
        .rev()
        .find(|&i| stem.is_char_boundary(i))
        .unwrap_or(0);
    VaultPath::parse(&format!("{dir}{}-{tag}{suffix}", &stem[..cut]))
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error).into())
}

fn check_policy(actor: &Actor, op: AgentOp, path: &VaultPath, text: &str) -> Result<()> {
    authorize(actor, op, path, WritePolicy::of_note(path, text))
}

fn rewrite_body(text: &str, rename: impl Fn(&str) -> Option<String>) -> Option<String> {
    let envelope = Envelope::split(text);
    let body = rewrite_links(envelope.body, rename)?;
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

fn slug_of(path: &VaultPath) -> &str {
    path.as_str().strip_suffix(".md").unwrap_or(path.as_str())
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

fn folder_for(note_type: &str) -> Option<&'static str> {
    TYPE_FOLDERS
        .iter()
        .find(|(kind, _)| *kind == note_type)
        .map(|(_, folder)| *folder)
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
fn slugify(title: &str) -> String {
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

fn single_line(text: &str) -> String {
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
        ActorKind::Human | ActorKind::Sync => "human",
    };
    let mut frontmatter = Mapping::new();
    for (key, value) in [
        ("title", draft.title.as_str()),
        ("type", draft.note_type.as_str()),
        ("status", "active"),
        ("author", author),
        ("write_policy", "hybrid"),
    ] {
        frontmatter.insert(Value::from(key), Value::from(value));
    }
    if !draft.tags.is_empty() {
        let tags = draft
            .tags
            .iter()
            .map(|tag| Value::from(tag.as_str()))
            .collect();
        frontmatter.insert(Value::from("tags"), Value::Sequence(tags));
    }
    let yaml = serde_norway::to_string(&frontmatter).map_err(io::Error::other)?;
    let body = draft.body.trim_end_matches('\n');
    Ok(match body {
        "" => format!("---\n{yaml}---\n"),
        body => format!("---\n{yaml}---\n{body}\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment_text::tests::pdf_with_pages;
    use crate::diff::DiffKind;

    fn open(root: &Path) -> Vault {
        Vault::open_with(root, TextExtractor::InProcess).unwrap()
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

    fn draft(title: &str, note_type: &str, body: &str) -> NoteDraft {
        NoteDraft {
            title: title.to_owned(),
            note_type: note_type.to_owned(),
            body: body.to_owned(),
            tags: Vec::new(),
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
    fn agent_create_validates_folder_and_slug() {
        let (_dir, mut vault) = setup();
        let project = draft("CortexMD", "project", "Spec");
        let (path, _) = vault
            .create_note("projects/cortex-md", &project, &agent())
            .unwrap();
        assert_eq!(path.as_str(), "projects/cortex-md.md");
        assert_eq!(
            text(&vault, "projects/cortex-md.md"),
            "---\ntitle: CortexMD\ntype: project\nstatus: active\nauthor: agent\nwrite_policy: hybrid\n---\nSpec\n",
        );
        assert_eq!(
            vault.search("cortexmd", 5).unwrap()[0].path,
            "projects/cortex-md.md"
        );

        for bad in ["essays/x", "projects/Bad_Slug", "projects", "projects/-x"] {
            let result = vault.create_note(bad, &project, &agent());
            assert!(
                matches!(result, Err(VaultError::PathInvalid { .. })),
                "{bad}"
            );
        }
        let result = vault.create_note("projects/cortex-md", &project, &agent());
        assert!(matches!(result, Err(VaultError::AlreadyExists(_))));
    }

    #[test]
    fn titled_notes_get_unique_slugs() {
        let (_dir, mut vault) = setup();
        let meeting = draft("Weekly Sync: Q3 / Plans!", "meeting", "");
        let (first, _) = vault
            .create_titled_note("meetings", &meeting, &human())
            .unwrap();
        let (second, _) = vault
            .create_titled_note("meetings", &meeting, &human())
            .unwrap();
        assert_eq!(first.as_str(), "meetings/weekly-sync-q3-plans.md");
        assert_eq!(second.as_str(), "meetings/weekly-sync-q3-plans-2.md");

        let (cjk, _) = vault
            .create_titled_note("", &draft("會議 筆記", "entity", ""), &human())
            .unwrap();
        assert_eq!(cjk.as_str(), "會議-筆記.md");
    }

    #[test]
    fn sub_pages_go_in_the_parents_folder_with_its_type() {
        let (_dir, mut vault) = setup();
        let (parent, _) = vault
            .create_note(
                "projects/cortex-md",
                &draft("CortexMD", "project", ""),
                &human(),
            )
            .unwrap();
        let (child, _) = vault
            .create_sub_page(&parent, "Sync Design", &human())
            .unwrap();
        assert_eq!(child.as_str(), "projects/cortex-md/sync-design.md");
        assert!(text(&vault, child.as_str()).contains("type: project\n"));

        let (grandchild, _) = vault.create_sub_page(&child, "Merge", &human()).unwrap();
        assert_eq!(
            grandchild.as_str(),
            "projects/cortex-md/sync-design/merge.md"
        );

        let (again, _) = vault
            .create_sub_page(&parent, "Sync Design", &human())
            .unwrap();
        assert_eq!(again.as_str(), "projects/cortex-md/sync-design-2.md");
    }

    #[test]
    fn sub_page_type_falls_back_to_the_folder_then_entity() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "meetings/standup.md", "Notes\n", "hybrid");
        let (child, _) = vault
            .create_sub_page(&note("meetings/standup.md"), "Actions", &human())
            .unwrap();
        assert!(text(&vault, child.as_str()).contains("type: meeting\n"));

        put(&mut vault, "loose.md", "Notes\n", "hybrid");
        let (child, _) = vault
            .create_sub_page(&note("loose.md"), "Child", &human())
            .unwrap();
        assert_eq!(child.as_str(), "loose/child.md");
        assert!(text(&vault, child.as_str()).contains("type: entity\n"));
    }

    #[test]
    fn only_notes_hold_sub_pages() {
        let (_dir, mut vault) = setup();
        let attachment = note(".attachments/0123456789ab.png");
        let result = vault.create_sub_page(&attachment, "Child", &human());
        assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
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
        vault.writer.delete(&path, &base, &sync()).unwrap();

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
    fn conflict_copy_of_a_long_name_is_shortened_and_tagged() {
        let at_limit = format!("notes/{}.md", "x".repeat(95));
        let copy = conflict_copy_path(&note(&at_limit), "alice-laptop").unwrap();
        assert_eq!(
            copy.as_str(),
            format!("notes/{}.conflict-alice-laptop.md", "x".repeat(95))
        );

        let long = note(&format!("notes/{}.md", "x".repeat(110)));
        let copy = conflict_copy_path(&long, "alice-laptop").unwrap();
        let name = copy.as_str().strip_prefix("notes/").unwrap();
        assert_eq!(name.len(), 120);
        let hash = RevHash::of(long.as_str().as_bytes());
        let tag = &hash.as_str()[..CONFLICT_TAG_LEN];
        assert!(name.ends_with(&format!("-{tag}.conflict-alice-laptop.md")));

        let too_long_device = "d".repeat(120);
        assert!(conflict_copy_path(&long, &too_long_device).is_err());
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
        vault.writer.delete(&imported.path, &rev, &human()).unwrap();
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
    fn notes_lists_titles_by_path_without_attachments() {
        let (_dir, mut vault) = setup();
        assert!(vault.notes().unwrap().is_empty());

        let rev = put(&mut vault, "projects/b.md", "Text\n", "hybrid");
        put(&mut vault, "inbox/a.md", "Text\n", "hybrid");
        vault
            .import_attachment(&note("projects/b.md"), &rev, (PDF, None), None, &human())
            .unwrap();
        vault.flush_attachment_index();

        let titles = vec![
            ("inbox/a.md".to_owned(), "T".to_owned()),
            ("projects/b.md".to_owned(), "T".to_owned()),
        ];
        assert_eq!(vault.notes().unwrap(), titles);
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
}
