use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
use tauri::State;
use vault_core::{
    Actor, ActorKind, BlockTarget, CalendarTask, ConflictOriginals, DiffLine, EditorSave, Envelope,
    ErrorCode, MediaSize, NoteDraft, NoteListing, RevHash, Vault, VaultError, VaultPath,
    YamlMapping, YamlValue, check_frontmatter, edit_frontmatter, is_conflict_copy, is_date,
    media_size,
};

use crate::vault_service::VaultGone;
use crate::{ATTACHMENTS_FOLDER, AppState, LOCAL_USER, vault_place};

const SEARCH_LIMIT: usize = 50;
const NEW_PAGE_TITLE: &str = "Untitled";

// Errors as the webview sees them: a vault-core code, plus a message written for the user
// when there is one. Without it, the webview shows its own words for the code (src/vault.js).
#[derive(Debug, Serialize)]
pub struct CommandError {
    code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

impl From<VaultError> for CommandError {
    fn from(error: VaultError) -> Self {
        match error {
            // Worded for agents (docs/02 §1) or raw system text, so not shown as is.
            VaultError::NotFound(_)
            | VaultError::PathInvalid { .. }
            | VaultError::AlreadyExists(_)
            | VaultError::PolicyDenied { .. }
            | VaultError::StaleRev { .. }
            | VaultError::TooLarge { .. }
            | VaultError::FrontmatterInvalid => Self::coded(error.code()),
            VaultError::Io(io) => match io.kind() {
                io::ErrorKind::StorageFull => Self::new(ErrorCode::Internal, DISK_FULL),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    Self::new(ErrorCode::NotWritable, vault_place::DENIED)
                }
                _ => Self::internal(io),
            },
            VaultError::Db(_) => Self::internal(error),
            _ => Self::new(error.code(), error.to_string()),
        }
    }
}

const DISK_FULL: &str = "The disk is full. Free some space, then try again.";

impl From<VaultGone> for CommandError {
    fn from(_: VaultGone) -> Self {
        Self::coded(ErrorCode::NoVault)
    }
}

pub(crate) type CommandResult<T> = Result<T, CommandError>;

impl CommandError {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: Some(message.into()),
        }
    }

    // Shown with the webview's words for `code`.
    pub(crate) fn coded(code: ErrorCode) -> Self {
        Self {
            code,
            message: None,
        }
    }

    // An unexpected failure: logged, and shown with the webview's words for INTERNAL.
    pub(crate) fn internal(error: impl std::fmt::Display) -> Self {
        eprintln!("A command failed: {error}");
        Self::coded(ErrorCode::Internal)
    }

    #[cfg(test)]
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn code(&self) -> ErrorCode {
        self.code
    }
}

#[derive(Debug, Serialize)]
pub struct NoteEntry {
    path: String,
    title: String,
    icon: Option<String>,
    // Set for a conflict copy: `original` is the note it was kept from, `None` once gone.
    conflict: Option<ConflictCopy>,
}

#[derive(Debug, Serialize)]
pub struct ConflictCopy {
    original: Option<String>,
}

// A note split for the editor; joining the three parts gives the file back (docs/03 §3).
// - `properties`: the parsed frontmatter, or `null` when it is not a YAML mapping.
// - `rev`: the file's hash, for writes that must start from this exact version.
#[derive(Debug, Deserialize, Serialize)]
pub struct NoteParts {
    frontmatter: String,
    body: String,
    review: String,
    #[serde(default, skip_deserializing)]
    properties: Option<JsonValue>,
    #[serde(default, skip_deserializing)]
    rev: String,
}

impl NoteParts {
    fn from_bytes(path: &VaultPath, bytes: Vec<u8>) -> CommandResult<Self> {
        let rev = RevHash::of(&bytes).as_str().to_owned();
        let text = String::from_utf8(bytes).map_err(|_| {
            CommandError::new(
                ErrorCode::NotText,
                format!(
                    "{} isn’t plain text, so it can’t be edited here.",
                    path.as_str()
                ),
            )
        })?;
        let envelope = Envelope::split(&text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        Ok(Self {
            frontmatter: frontmatter.to_owned(),
            body: envelope.body.to_owned(),
            review: envelope.review.unwrap_or_default().to_owned(),
            properties: if envelope.has_unreadable_frontmatter() {
                None
            } else {
                properties(frontmatter)
            },
            rev,
        })
    }

    fn assemble(&self, frontmatter: &str, body: &str) -> String {
        [frontmatter, body, self.review.as_str()].concat()
    }
}

// An empty object for no or empty frontmatter, `None` when the YAML is not a mapping.
fn properties(frontmatter: &str) -> Option<JsonValue> {
    let envelope = Envelope::split(frontmatter);
    match envelope.frontmatter_yaml() {
        None if frontmatter.is_empty() => Some(JsonValue::Object(Default::default())),
        Some(yaml) if yaml.trim().is_empty() => Some(JsonValue::Object(Default::default())),
        _ => serde_json::to_value(envelope.frontmatter_map()?).ok(),
    }
}

#[derive(Debug, Serialize)]
pub struct EditedFrontmatter {
    frontmatter: String,
    properties: Option<JsonValue>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SaveResult {
    // `note` is what the file now holds; `merged` means it includes other writers' changes.
    Saved { note: NoteParts, merged: bool },
    // Edits overlapped another writer: they went to `copy`, and `note` is the file as it stands.
    Conflict { note: NoteParts, copy: String },
    // The note was deleted meanwhile: the edits went to `copy`.
    Deleted { copy: String },
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    path: String,
    title: String,
    snippet: String,
    // Display name of the attachment the text was found in, if not the note itself.
    attachment: Option<String>,
}

pub(crate) fn human() -> Actor {
    Actor::new(LOCAL_USER, ActorKind::Human)
}

fn note_path(path: &str) -> CommandResult<VaultPath> {
    let path = VaultPath::parse(path)?;
    if !path.is_note() {
        return Err(VaultError::PathInvalid {
            path: path.as_str().to_owned(),
            reason: "only notes open in the editor",
        }
        .into());
    }
    Ok(path)
}

#[tauri::command]
pub async fn list_notes(state: State<'_, AppState>) -> CommandResult<Vec<NoteEntry>> {
    let notes = state.vault.run(|vault| vault.notes()).await??;
    Ok(note_entries(notes))
}

// Listed notes, each conflict copy with the note it was kept from.
fn note_entries(notes: Vec<NoteListing>) -> Vec<NoteEntry> {
    let paths: Vec<_> = notes
        .iter()
        .map(|note| VaultPath::parse(&note.path).ok())
        .collect();
    let originals = ConflictOriginals::new(paths.iter().flatten());
    let conflicts: Vec<_> = paths
        .iter()
        .map(|path| {
            let copy = path.as_ref().filter(|path| is_conflict_copy(path))?;
            let original = originals.of(copy);
            Some(ConflictCopy {
                original: original.map(|path| path.as_str().to_owned()),
            })
        })
        .collect();
    notes
        .into_iter()
        .zip(conflicts)
        .map(|(note, conflict)| NoteEntry {
            path: note.path,
            title: note.title,
            icon: note.icon,
            conflict,
        })
        .collect()
}

#[tauri::command]
pub async fn read_note(state: State<'_, AppState>, path: String) -> CommandResult<NoteParts> {
    let path = note_path(&path)?;
    let (bytes, _) = {
        let path = path.clone();
        state.vault.run(move |vault| vault.read(&path)).await??
    };
    NoteParts::from_bytes(&path, bytes)
}

// Saves new frontmatter and body over the loaded note, merging writes made since it loaded.
#[tauri::command]
pub async fn save_note(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    frontmatter: String,
    body: String,
) -> CommandResult<SaveResult> {
    let path = note_path(&path)?;
    let device_id = state.device_id.clone();
    let base_text = base.assemble(&base.frontmatter, &base.body);
    let edited = base.assemble(&frontmatter, &body);
    let saved = {
        let path = path.clone();
        state
            .vault
            .run(move |vault| save(vault, &path, &base_text, &edited, &device_id))
            .await??
    };
    Ok(match saved {
        EditorSave::Saved { bytes, merged, .. } => SaveResult::Saved {
            note: NoteParts::from_bytes(&path, bytes)?,
            merged,
        },
        EditorSave::Conflict { copy, bytes, .. } => SaveResult::Conflict {
            note: NoteParts::from_bytes(&path, bytes)?,
            copy: copy.as_str().to_owned(),
        },
        EditorSave::Deleted { copy } => SaveResult::Deleted {
            copy: copy.as_str().to_owned(),
        },
    })
}

// Applies property edits to the frontmatter block of the note at `path`; `null` removes a
// key. An edit giving a known key the wrong shape is refused (docs/01 §2). Touches no file.
#[tauri::command]
pub fn set_properties(
    path: String,
    frontmatter: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<EditedFrontmatter> {
    let path = note_path(&path)?;
    let edited = edit_frontmatter(&frontmatter, &yaml_edits(&edits)?)?;
    // A lone block reads as a note with no body.
    check_frontmatter(&path, &edited, Some(&frontmatter))?;
    Ok(EditedFrontmatter {
        properties: properties(&edited),
        frontmatter: edited,
    })
}

// Sets or removes (`null`) frontmatter keys of the page at `path` as it is now, in one write
// that never leaves a conflict copy, and returns its new rev (docs/03 §4, Calendar).
#[tauri::command]
pub async fn edit_properties(
    state: State<'_, AppState>,
    path: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<String> {
    let path = note_path(&path)?;
    let rev = state
        .vault
        .run(move |vault| {
            let edits = yaml_edits(&edits)?;
            vault.edit_properties(&path, &edits, &human())
        })
        .await??;
    Ok(rev.as_str().to_owned())
}

// The UI's `[key, value]` property edits as YAML; `null` removes a key.
fn yaml_edits(edits: &[(String, JsonValue)]) -> vault_core::Result<Vec<(&str, Option<YamlValue>)>> {
    edits
        .iter()
        .map(|(key, value)| {
            let value = match value {
                JsonValue::Null => None,
                value => Some(yaml_value(value)?),
            };
            Ok((key.as_str(), value))
        })
        .collect()
}

fn yaml_value(value: &JsonValue) -> vault_core::Result<YamlValue> {
    serde_json::from_value(value.clone()).map_err(|_| VaultError::FrontmatterInvalid)
}

// The loaded text's own hash is the rev the editor read.
fn save(
    vault: &mut Vault,
    path: &VaultPath,
    base_text: &str,
    edited: &str,
    device_id: &str,
) -> vault_core::Result<EditorSave> {
    let base = (base_text.as_bytes(), &RevHash::of(base_text.as_bytes()));
    vault.save_editor(path, base, edited.as_bytes(), device_id, &human())
}

#[tauri::command]
pub async fn search_notes(
    state: State<'_, AppState>,
    query: String,
) -> CommandResult<Vec<SearchResult>> {
    Ok(state
        .vault
        .run(move |vault| search(vault, &query))
        .await??)
}

// Hits on an attachment's text open the note embedding it; orphaned attachments drop out.
fn search(vault: &Vault, query: &str) -> Result<Vec<SearchResult>, VaultError> {
    let mut results = Vec::new();
    for hit in vault.search(query, SEARCH_LIMIT)? {
        let is_note = VaultPath::parse(&hit.path).is_ok_and(|path| path.is_note());
        if is_note {
            results.push(SearchResult {
                path: hit.path,
                title: hit.title,
                snippet: hit.snippet,
                attachment: None,
            });
        } else if let Some((path, title)) = vault.embedding_note(&hit.path)? {
            results.push(SearchResult {
                path,
                title,
                snippet: hit.snippet,
                attachment: Some(hit.title),
            });
        }
    }
    Ok(results)
}

#[derive(Debug, Serialize)]
pub struct LinkedFromEntry {
    path: String,
    title: String,
    snippet: String,
}

// Other pages linking to the note at `path`, by title, each with the line holding the link.
#[tauri::command]
pub async fn linked_from(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<Vec<LinkedFromEntry>> {
    let path = note_path(&path)?;
    let links = state
        .vault
        .run(move |vault| vault.linked_from(&path))
        .await??;
    Ok(links
        .into_iter()
        .map(|link| LinkedFromEntry {
            path: link.path,
            title: link.title,
            snippet: link.snippet,
        })
        .collect())
}

// An event page in the calendar (docs/01 §7); `end` is `date` for a one-day event, and `time`
// is null for an all-day one.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEntry {
    path: String,
    title: String,
    icon: Option<String>,
    date: String,
    end: String,
    time: Option<String>,
    end_time: Option<String>,
}

// A dated task: `title` is its page's, `rev` the page's hash to tick it with, `line` 1-based.
#[derive(Debug, Serialize)]
pub struct TaskEntry {
    path: String,
    title: String,
    rev: String,
    line: usize,
    text: String,
    date: String,
    done: bool,
}

impl From<CalendarTask> for TaskEntry {
    fn from(task: CalendarTask) -> Self {
        TaskEntry {
            path: task.path,
            title: task.title,
            rev: task.rev_hash.as_str().to_owned(),
            line: task.task.line,
            text: task.task.text,
            date: task.task.date,
            done: task.task.done,
        }
    }
}

// `overdue`: tasks not done and due before `today`, oldest first.
#[derive(Debug, Serialize)]
pub struct CalendarRange {
    events: Vec<EventEntry>,
    tasks: Vec<TaskEntry>,
    overdue: Vec<TaskEntry>,
}

// Events and dated tasks on the days from `from` to `to` (`YYYY-MM-DD`, inclusive), and the
// tasks overdue on the device's `today`, from the index; no file is read.
#[tauri::command]
pub async fn calendar(
    state: State<'_, AppState>,
    from: String,
    to: String,
    today: String,
) -> CommandResult<CalendarRange> {
    if !is_date(&from) || !is_date(&to) || !is_date(&today) || from > to {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "The calendar asked for days that aren’t a valid range.",
        ));
    }
    let ((events, tasks), overdue) = state
        .vault
        .run(move |vault| {
            Ok::<_, VaultError>((vault.calendar(&from, &to)?, vault.overdue_tasks(&today)?))
        })
        .await??;
    Ok(CalendarRange {
        events: events
            .into_iter()
            .map(|event| EventEntry {
                path: event.path,
                title: event.title,
                icon: event.icon,
                date: event.dates.date,
                end: event.dates.end,
                time: event.dates.time,
                end_time: event.dates.end_time,
            })
            .collect(),
        tasks: tasks.into_iter().map(TaskEntry::from).collect(),
        overdue: overdue.into_iter().map(TaskEntry::from).collect(),
    })
}

// Ticks or unticks the task on `line` of the page at `path`, still at `rev`, and returns the
// page's new rev; STALE_REV if the page changed since, NOT_FOUND if the line is no task.
#[tauri::command]
pub async fn set_task_done(
    state: State<'_, AppState>,
    path: String,
    rev: String,
    line: usize,
    done: bool,
) -> CommandResult<String> {
    let path = note_path(&path)?;
    let expected = version_hash(&rev)?;
    let rev = state
        .vault
        .run(move |vault| vault.set_task_done(&path, line, &expected, done, &human()))
        .await??;
    Ok(rev.as_str().to_owned())
}

// One earlier version of a note: `replaced_at` (unix seconds) is when `actor` replaced it;
// `restore` when that write restored a past version, and `replaced_by` the hash it produced.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    hash: String,
    replaced_at: i64,
    actor: &'static str,
    restore: bool,
    replaced_by: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DiffLineView {
    kind: &'static str,
    text: String,
}

fn version_hash(version: &str) -> CommandResult<RevHash> {
    RevHash::parse(version)
        .ok_or_else(|| CommandError::new(ErrorCode::PathInvalid, "That version id is not valid."))
}

// A note's history: `current` is the hash of the file now (`None` once deleted), and
// `entries` its earlier versions, newest first.
#[derive(Debug, Serialize)]
pub struct NoteHistory {
    current: Option<String>,
    entries: Vec<HistoryItem>,
}

#[tauri::command]
pub async fn note_history(state: State<'_, AppState>, path: String) -> CommandResult<NoteHistory> {
    let path = note_path(&path)?;
    let (current, entries) = state
        .vault
        .run(move |vault| -> vault_core::Result<_> {
            let current = match vault.read(&path) {
                Ok((_, rev)) => Some(rev),
                Err(VaultError::NotFound(_)) => None,
                Err(error) => return Err(error),
            };
            Ok((current, vault.history(&path)?))
        })
        .await??;
    Ok(NoteHistory {
        current: current.map(|rev| rev.as_str().to_owned()),
        entries: entries
            .into_iter()
            .map(|entry| HistoryItem {
                hash: entry.hash.as_str().to_owned(),
                replaced_at: entry.replaced_at,
                actor: entry.actor.as_str(),
                restore: entry.restore,
                replaced_by: entry.replaced_by.map(|hash| hash.as_str().to_owned()),
            })
            .collect(),
    })
}

// The changes restoring `version` would make: `removed` lines are only in the note as it is
// now, `added` lines only in the version. Empty when they match.
#[tauri::command]
pub async fn compare_version(
    state: State<'_, AppState>,
    path: String,
    version: String,
) -> CommandResult<Vec<Vec<DiffLineView>>> {
    let path = note_path(&path)?;
    let version = version_hash(&version)?;
    let hunks = state
        .vault
        .run(move |vault| vault.compare_version(&path, &version))
        .await??;
    Ok(hunk_views(hunks))
}

fn hunk_views(hunks: Vec<Vec<DiffLine>>) -> Vec<Vec<DiffLineView>> {
    hunks
        .into_iter()
        .map(|hunk| {
            hunk.into_iter()
                .map(|line| DiffLineView {
                    kind: line.kind.as_str(),
                    text: line.text,
                })
                .collect()
        })
        .collect()
}

// The changes keeping `other`'s text as the note at `path` would make: `removed` lines are only
// in the note, `added` lines only in `other`. Empty when they match.
#[tauri::command]
pub async fn compare_notes(
    state: State<'_, AppState>,
    path: String,
    other: String,
) -> CommandResult<Vec<Vec<DiffLineView>>> {
    let path = note_path(&path)?;
    let other = note_path(&other)?;
    let hunks = state
        .vault
        .run(move |vault| vault.compare_notes(&path, &other))
        .await??;
    Ok(hunk_views(hunks))
}

// Writes the conflict copy read as `copy_base` over the note the editor loaded as `base`, and
// moves the copy to the Bin, in one commit. `STALE_REV` if either changed since.
#[tauri::command]
pub async fn keep_copy(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    copy: String,
    copy_base: NoteParts,
) -> CommandResult<NoteParts> {
    let path = note_path(&path)?;
    let copy = note_path(&copy)?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    let copy_expected = RevHash::of(
        copy_base
            .assemble(&copy_base.frontmatter, &copy_base.body)
            .as_bytes(),
    );
    let bytes = {
        let path = path.clone();
        state
            .vault
            .run(move |vault| -> vault_core::Result<Vec<u8>> {
                vault.keep_copy(&path, &expected, &copy, &copy_expected, &human())?;
                Ok(vault.read(&path)?.0)
            })
            .await??
    };
    NoteParts::from_bytes(&path, bytes)
}

// Moves the conflict copy read as `copy_base` to the Bin, keeping the note the editor loaded
// as `base`. `STALE_REV` if either changed since.
#[tauri::command]
pub async fn keep_theirs(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    copy: String,
    copy_base: NoteParts,
) -> CommandResult<()> {
    let path = note_path(&path)?;
    let copy = note_path(&copy)?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    let copy_expected = RevHash::of(
        copy_base
            .assemble(&copy_base.frontmatter, &copy_base.body)
            .as_bytes(),
    );
    state
        .vault
        .run(move |vault| vault.keep_theirs(&path, &expected, &copy, &copy_expected, &human()))
        .await??;
    Ok(())
}

// Writes `version` back over the note the editor loaded as `base`, as a new version, so the
// current text stays in history; a deleted note comes back. `STALE_REV` if the file changed
// since `base`; `NOT_TEXT`, writing nothing, for a version the editor could not open.
#[tauri::command]
pub async fn restore_version(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    version: String,
) -> CommandResult<NoteParts> {
    let path = note_path(&path)?;
    let version = version_hash(&version)?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    let bytes = {
        let path = path.clone();
        state
            .vault
            .run(move |vault| -> CommandResult<Vec<u8>> {
                let old = vault.note_version(&path, &version)?;
                NoteParts::from_bytes(&path, old)?;
                let deleted = matches!(vault.read(&path), Err(VaultError::NotFound(_)));
                let current = (!deleted).then_some(&expected);
                vault.restore(&path, &version, current, &human())?;
                Ok(vault.read(&path)?.0)
            })
            .await??
    };
    NoteParts::from_bytes(&path, bytes)
}

// Creates a note at the top of the vault titled `title` ("Untitled" when blank or absent),
// with any more frontmatter `properties` in the same write, and returns it.
#[tauri::command]
pub async fn create_note(
    state: State<'_, AppState>,
    title: Option<String>,
    properties: Option<JsonMap<String, JsonValue>>,
) -> CommandResult<NoteEntry> {
    let draft = page_draft(title.as_deref().unwrap_or_default(), properties)?;
    let title = draft.title.clone();
    let (path, _) = state
        .vault
        .run(move |vault| vault.create_titled_note("", &draft, &human()))
        .await??;
    Ok(NoteEntry {
        path: path.as_str().to_owned(),
        title,
        icon: None,
        conflict: None,
    })
}

// A new page's title: `title` trimmed, "Untitled" when blank.
fn page_title(title: &str) -> String {
    match title.trim() {
        "" => NEW_PAGE_TITLE.to_owned(),
        text => text.to_owned(),
    }
}

// A new page titled as `page_title` says, with `properties` after the usual keys.
fn page_draft(
    title: &str,
    properties: Option<JsonMap<String, JsonValue>>,
) -> CommandResult<NoteDraft> {
    let title = page_title(title);
    let mut mapping = YamlMapping::new();
    for (key, value) in properties.unwrap_or_default() {
        mapping.insert(YamlValue::String(key), yaml_value(&value)?);
    }
    Ok(NoteDraft {
        title,
        note_type: None,
        body: String::new(),
        tags: Vec::new(),
        properties: mapping,
    })
}

// Creates a sub-page of `parent` titled `title` ("Untitled" when blank), with any more
// frontmatter `properties` in the same write, and returns it.
#[tauri::command]
pub async fn create_sub_page(
    state: State<'_, AppState>,
    parent: String,
    title: String,
    properties: Option<JsonMap<String, JsonValue>>,
) -> CommandResult<NoteEntry> {
    let parent = note_path(&parent)?;
    let draft = page_draft(&title, properties)?;
    let title = draft.title.clone();
    let (path, _) = state
        .vault
        .run(move |vault| vault.create_sub_page(&parent, &draft, &human()))
        .await??;
    Ok(NoteEntry {
        path: path.as_str().to_owned(),
        title,
        icon: None,
        conflict: None,
    })
}

// The path a new sub-page of `parent` titled `title` would get; nothing is written.
#[tauri::command]
pub async fn sub_page_path(
    state: State<'_, AppState>,
    parent: String,
    title: String,
) -> CommandResult<String> {
    let parent = note_path(&parent)?;
    let title = page_title(&title);
    let path = state
        .vault
        .run(move |vault| vault.sub_page_path(&parent, &title))
        .await??;
    Ok(path.as_str().to_owned())
}

// Where `move_blocks` puts the blocks: a new sub-page at a path from `sub_page_path`
// (Turn into page), or the end of another note (Move to…).
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BlocksTo {
    NewPage { path: String, title: String },
    Note { path: String },
}

// Takes blocks out of the note the editor loaded as `base`, in one commit with their new
// home (docs/03 §3): the note's body becomes `body`, and `blocks` (Markdown) go to `to`.
// Returns the note as written; STALE_REV if either note changed meanwhile.
#[tauri::command]
pub async fn move_blocks(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    body: String,
    blocks: String,
    to: BlocksTo,
) -> CommandResult<NoteParts> {
    let path = note_path(&path)?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    let text = base.assemble(&base.frontmatter, &body);
    let (target, title) = match to {
        BlocksTo::NewPage { path, title } => (note_path(&path)?, Some(page_title(&title))),
        BlocksTo::Note { path } => (note_path(&path)?, None),
    };
    let bytes = {
        let path = path.clone();
        state
            .vault
            .run(move |vault| -> vault_core::Result<Vec<u8>> {
                let target = match &title {
                    Some(title) => BlockTarget::NewPage {
                        path: &target,
                        title,
                    },
                    None => BlockTarget::Note(&target),
                };
                vault.move_blocks(&path, &expected, &text, &blocks, target, &human())?;
                Ok(vault.read(&path)?.0)
            })
            .await??
    };
    NoteParts::from_bytes(&path, bytes)
}

#[derive(Debug, Serialize)]
pub struct MovedPage {
    from: String,
    to: String,
}

// Moves the page the caller read as `base`, with its sub-pages, inside `parent`, or to the
// top level when `parent` is null; links to every moved page are rewritten. Returns each
// move, none if the page was already there; STALE_REV if the page changed since `base`.
#[tauri::command]
pub async fn move_page(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    parent: Option<String>,
) -> CommandResult<Vec<MovedPage>> {
    let path = note_path(&path)?;
    let parent = parent.as_deref().map(note_path).transpose()?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    let moved = state
        .vault
        .run(move |vault| vault.move_page(&path, parent.as_ref(), &expected, &human()))
        .await??;
    Ok(moved
        .into_iter()
        .map(|page| MovedPage {
            from: page.from.as_str().to_owned(),
            to: page.to.as_str().to_owned(),
        })
        .collect())
}

// Moves the page the caller read as `base`, with its sub-pages, to the Bin; STALE_REV if it
// changed since.
#[tauri::command]
pub async fn bin_page(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
) -> CommandResult<()> {
    let path = note_path(&path)?;
    let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
    state
        .vault
        .run(move |vault| vault.bin_page(&path, &expected, &human()))
        .await??;
    Ok(())
}

// A page in the Bin, with how many sub-pages went with it; `binnedAt` in unix seconds.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinItem {
    id: i64,
    path: String,
    title: String,
    sub_pages: usize,
    binned_at: i64,
}

#[tauri::command]
pub async fn list_bin(state: State<'_, AppState>) -> CommandResult<Vec<BinItem>> {
    let entries = state.vault.run(|vault| vault.bin_entries()).await??;
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let top = entry.pages.first()?;
            Some(BinItem {
                id: entry.batch,
                path: top.path.as_str().to_owned(),
                title: top.title.clone(),
                sub_pages: entry.pages.len() - 1,
                binned_at: entry.binned_at,
            })
        })
        .collect())
}

// Puts a Bin item back; returns the page's path, which has `-2`, … if its name was taken.
#[tauri::command]
pub async fn restore_binned(state: State<'_, AppState>, id: i64) -> CommandResult<String> {
    let path = state
        .vault
        .run(move |vault| vault.restore_binned(id, &human()))
        .await??;
    Ok(path.as_str().to_owned())
}

#[tauri::command]
pub async fn forget_binned(state: State<'_, AppState>, id: i64) -> CommandResult<()> {
    state
        .vault
        .run(move |vault| vault.forget_binned(id))
        .await??;
    Ok(())
}

// Copies a page and its sub-pages beside it; returns the copy as a list entry.
#[tauri::command]
pub async fn duplicate_page(state: State<'_, AppState>, path: String) -> CommandResult<NoteEntry> {
    let path = note_path(&path)?;
    let copy = state
        .vault
        .run(move |vault| vault.duplicate_page(&path, &human()))
        .await??;
    let path = copy.as_str().to_owned();
    let notes = state.vault.run(|vault| vault.notes()).await??;
    let listed = notes.into_iter().find(|note| note.path == path);
    Ok(NoteEntry {
        title: listed
            .as_ref()
            .map_or_else(|| path.clone(), |note| note.title.clone()),
        icon: listed.and_then(|note| note.icon),
        path,
        conflict: None,
    })
}

// When a page last changed (unix seconds) and its body's word count, for its menu.
#[derive(Debug, Serialize)]
pub struct PageInfo {
    modified: i64,
    words: usize,
}

#[tauri::command]
pub async fn page_info(state: State<'_, AppState>, path: String) -> CommandResult<PageInfo> {
    let path = note_path(&path)?;
    let (modified, words) = state
        .vault
        .run(move |vault| vault.page_info(&path))
        .await??;
    Ok(PageInfo { modified, words })
}

// Shows the page's file selected in the system's file manager.
#[tauri::command]
pub async fn reveal_page(state: State<'_, AppState>, path: String) -> CommandResult<()> {
    let path = note_path(&path)?;
    let shown = path.as_str().to_owned();
    let file = state.vault.run(move |vault| vault.file_path(&path)).await?;
    fs::metadata(&file).map_err(|error| missing_file(&shown, error))?;
    tauri_plugin_opener::reveal_item_in_dir(&file).map_err(|error| {
        eprintln!("Couldn't show {shown} in the file manager: {error}");
        CommandError::new(
            ErrorCode::Internal,
            format!("Couldn’t open the file manager to show {shown}."),
        )
    })
}

// Where an embed's file is on disk, for the webview's asset URL.
// - `media`: an image's or PDF first page's shape, so its preview holds the space while it
//   loads; null for other files.
#[derive(Debug, Serialize)]
pub struct AttachmentInfo {
    path: String,
    size: u64,
    media: Option<MediaSize>,
}

// `<vault>/.attachments/<src>` in the vault open now.
async fn open_vault_attachment(state: &AppState, src: &str) -> CommandResult<PathBuf> {
    let attachments = state
        .vault
        .run(|vault| vault.root().join(ATTACHMENTS_FOLDER))
        .await?;
    attachment_file(&attachments, src)
}

// `<vault>/.attachments/<src>`; `src` must be one plain file name from an embed line.
fn attachment_file(attachments: &Path, src: &str) -> CommandResult<PathBuf> {
    let plain = !src.is_empty() && !src.starts_with('.') && !src.contains(['/', '\\']);
    if !plain {
        return Err(VaultError::PathInvalid {
            path: src.to_owned(),
            reason: "an embed names one file in .attachments",
        }
        .into());
    }
    VaultPath::parse(&format!(".attachments/{src}"))?;
    Ok(attachments.join(src))
}

fn missing_file(src: &str, error: io::Error) -> CommandError {
    match error.kind() {
        io::ErrorKind::NotFound => VaultError::NotFound(src.to_owned()).into(),
        _ => VaultError::from(error).into(),
    }
}

#[tauri::command]
pub async fn attachment_info(
    state: State<'_, AppState>,
    src: String,
) -> CommandResult<AttachmentInfo> {
    let file = open_vault_attachment(&state, &src).await?;
    let metadata = fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
    // A PDF is parsed to find its first page, so it stays off the async workers.
    let probed = file.clone();
    let media = tauri::async_runtime::spawn_blocking(move || media_size(&probed))
        .await
        .ok()
        .flatten();
    Ok(AttachmentInfo {
        path: file.to_string_lossy().into_owned(),
        size: metadata.len(),
        media,
    })
}

// Header naming where `import_attachment` puts the file: percent-encoded `ImportTarget` JSON.
const IMPORT_HEADER: &str = "x-cortex-import";

// - `rev`: the note version the editor shows; the import fails with STALE_REV otherwise.
// - `at`: body line to insert before; `None` appends.
// - `name`: original file name; `None` for a pasted image.
#[derive(Debug, Deserialize)]
struct ImportTarget {
    path: String,
    rev: String,
    at: Option<usize>,
    name: Option<String>,
}

// The stored file as its embed shows it, and the note now holding the embed.
#[derive(Debug, Serialize)]
pub struct ImportedFile {
    src: String,
    name: Option<String>,
    note: NoteParts,
}

fn bad_import(message: &str) -> CommandError {
    CommandError::new(ErrorCode::PathInvalid, message)
}

fn import_target(headers: &tauri::http::HeaderMap) -> CommandResult<ImportTarget> {
    let header = headers
        .get(IMPORT_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| bad_import("The import is missing its note."))?;
    let json = percent_encoding::percent_decode_str(header)
        .decode_utf8()
        .map_err(|_| bad_import("The import’s note is not valid text."))?;
    serde_json::from_str(&json).map_err(|_| bad_import("The import’s note is not valid."))
}

// Stores the request body as an attachment and embeds it in the note, in one commit
// (docs/01 §3). The bytes come raw, not as JSON, as files run up to 100 MB.
#[tauri::command]
pub async fn import_attachment(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> CommandResult<ImportedFile> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(bad_import("The import has no file."));
    };
    let target = import_target(request.headers())?;
    let path = note_path(&target.path)?;
    let expected = version_hash(&target.rev)?;
    let bytes = bytes.clone();
    let name = target.name.clone();
    let (stored, note) = state
        .vault
        .run(move |vault| -> CommandResult<_> {
            let imported = vault.import_attachment(
                &path,
                &expected,
                (&bytes, name.as_deref()),
                target.at,
                &human(),
            )?;
            let note = NoteParts::from_bytes(&path, vault.read(&path)?.0)?;
            Ok((imported.path, note))
        })
        .await??;
    Ok(ImportedFile {
        src: stored_name(&stored),
        name: target.name,
        note,
    })
}

// Stores the request body as an image and makes it the note's cover, in one commit
// (docs/01 §2). Takes the same header as `import_attachment`, without `at`.
#[tauri::command]
pub async fn set_cover(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> CommandResult<ImportedFile> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(bad_import("The cover has no image."));
    };
    let target = import_target(request.headers())?;
    let path = note_path(&target.path)?;
    let expected = version_hash(&target.rev)?;
    let bytes = bytes.clone();
    let name = target.name.clone();
    let (stored, note) = state
        .vault
        .run(move |vault| -> CommandResult<_> {
            let (stored, _) =
                vault.set_cover(&path, &expected, (&bytes, name.as_deref()), &human())?;
            let note = NoteParts::from_bytes(&path, vault.read(&path)?.0)?;
            Ok((stored, note))
        })
        .await??;
    Ok(ImportedFile {
        src: stored_name(&stored),
        name: target.name,
        note,
    })
}

// How embeds and covers name a stored file: `<id>.<ext>`.
fn stored_name(stored: &VaultPath) -> String {
    stored.segments().last().unwrap_or_default().to_owned()
}

// Hands an embedded file to the system's default app, only on the user's click (docs/03 §4).
#[tauri::command]
pub async fn open_attachment(state: State<'_, AppState>, src: String) -> CommandResult<()> {
    let file = open_vault_attachment(&state, &src).await?;
    fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
    tauri_plugin_opener::open_path(&file, None::<&str>).map_err(|error| {
        eprintln!("Couldn't open {src} in its app: {error}");
        CommandError::new(
            ErrorCode::Internal,
            format!("Couldn’t open {src}. Check that an app for this kind of file is installed."),
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parts(text: &str) -> NoteParts {
        let path = VaultPath::parse("projects/a.md").unwrap();
        NoteParts::from_bytes(&path, text.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn listed_conflict_copies_name_the_note_they_were_kept_from() {
        let listing = |path: &str| NoteListing {
            path: path.to_owned(),
            title: "Plan".to_owned(),
            icon: None,
        };
        let entries = note_entries(vec![
            listing("plan.conflict-d.md"),
            listing("plan.md"),
            listing("gone.conflict-d.md"),
        ]);
        assert_eq!(
            json!(entries),
            json!([
                { "path": "plan.conflict-d.md", "title": "Plan", "icon": null,
                  "conflict": { "original": "plan.md" } },
                { "path": "plan.md", "title": "Plan", "icon": null, "conflict": null },
                { "path": "gone.conflict-d.md", "title": "Plan", "icon": null,
                  "conflict": { "original": null } },
            ]),
        );
    }

    // The webview keys its messages on this list; src/__tests__/vault.test.js checks each has one.
    #[test]
    fn the_webview_lists_every_error_code() {
        let listed: Vec<String> =
            serde_json::from_str(include_str!("../../src/errorCodes.json")).unwrap();
        let codes: Vec<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        assert_eq!(
            listed, codes,
            "update src/errorCodes.json to match ErrorCode"
        );
    }

    #[test]
    fn errors_worded_for_people_keep_their_message() {
        let held = json!(CommandError::from(VaultError::FileInUse("Plan.md".into())));
        assert_eq!(
            held,
            json!({
                "code": "FILE_IN_USE",
                "message": "“Plan.md” is open in another app. Close it there, then try again.",
            }),
        );
        let read_only = json!(CommandError::from(VaultError::ReadOnlyFile(
            "Plan.md".into()
        )));
        assert_eq!(
            read_only,
            json!({
                "code": "NOT_WRITABLE",
                "message": "“Plan.md” is read-only. Turn off Read-only in its Properties, then try again.",
            }),
        );
    }

    #[test]
    fn agent_and_system_errors_leave_the_wording_to_the_webview() {
        let gone = CommandError::from(VaultError::NotFound("a.md".into()));
        assert_eq!(json!(gone), json!({ "code": "NOT_FOUND" }));
        let unsafe_edit = CommandError::from(VaultError::FrontmatterInvalid);
        assert_eq!(json!(unsafe_edit), json!({ "code": "FRONTMATTER_INVALID" }));
        let storage = CommandError::from(VaultError::Io(io::Error::other("disk on fire")));
        assert_eq!(json!(storage), json!({ "code": "INTERNAL" }));
        assert_eq!(
            json!(CommandError::from(VaultGone)),
            json!({ "code": "NO_VAULT" })
        );
    }

    #[test]
    fn storage_failures_a_person_can_fix_say_how() {
        let io_error = |kind| CommandError::from(VaultError::Io(io::Error::from(kind)));
        let full = io_error(io::ErrorKind::StorageFull);
        assert_eq!(
            json!(full),
            json!({
                "code": "INTERNAL",
                "message": "The disk is full. Free some space, then try again.",
            }),
        );
        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::ReadOnlyFilesystem,
        ] {
            let denied = io_error(kind);
            assert_eq!(denied.code(), ErrorCode::NotWritable);
            assert!(denied.message().unwrap().contains("permissions"));
        }
    }

    #[test]
    fn property_edits_must_give_known_keys_their_shape() {
        let edit = |key: &str, value| {
            let block = "---\nstatus: draft\n---\n".to_owned();
            set_properties("a.md".into(), block, vec![(key.to_owned(), value)])
        };
        let refused = edit("status", json!(3)).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::FrontmatterInvalid);
        assert!(refused.message().unwrap().contains("`status`"));
        // A key the block already had stays as it is while others change.
        let edited = edit("title", json!("T")).unwrap();
        assert_eq!(edited.frontmatter, "---\nstatus: draft\ntitle: T\n---\n");
    }

    #[test]
    fn a_file_that_is_not_utf8_is_not_text() {
        let path = VaultPath::parse("projects/a.md").unwrap();
        let error = NoteParts::from_bytes(&path, vec![0xff, 0xfe])
            .err()
            .unwrap();
        assert_eq!(error.code(), ErrorCode::NotText);
    }

    #[test]
    fn properties_parse_the_frontmatter() {
        let note = parts("---\ntitle: T\ntags: [a]\n---\nBody\n");
        assert_eq!(
            note.properties,
            Some(json!({ "title": "T", "tags": ["a"] }))
        );
    }

    #[test]
    fn a_note_without_frontmatter_has_empty_properties() {
        assert_eq!(parts("Body\n").properties, Some(json!({})));
        assert_eq!(parts("---\n---\nBody\n").properties, Some(json!({})));
    }

    #[test]
    fn frontmatter_the_editor_cannot_edit_has_no_properties() {
        for text in [
            "---\n- a list\n---\nBody\n",
            "---\ntitle: [unclosed\n---\nBody\n",
            "\u{feff}---\ntitle: T\n---\nBody\n",
            "---\ntitle: T\nno closing fence\n",
        ] {
            assert_eq!(parts(text).properties, None, "{text:?}");
        }
    }

    #[test]
    fn the_import_header_names_the_note_and_spot() {
        let mut headers = tauri::http::HeaderMap::new();
        let json = r#"{"path":"projects/a.md","rev":"abc","at":3,"name":"Q3 Report.pdf"}"#;
        let encoded =
            percent_encoding::utf8_percent_encode(json, percent_encoding::NON_ALPHANUMERIC);
        headers.insert(IMPORT_HEADER, encoded.to_string().parse().unwrap());
        let target = import_target(&headers).unwrap();
        assert_eq!(target.path, "projects/a.md");
        assert_eq!(target.at, Some(3));
        assert_eq!(target.name.as_deref(), Some("Q3 Report.pdf"));

        assert!(import_target(&tauri::http::HeaderMap::new()).is_err());
        headers.insert(IMPORT_HEADER, "%7Bnot-json".parse().unwrap());
        assert!(import_target(&headers).is_err());
    }

    #[test]
    fn block_targets_parse_as_the_editor_sends_them() {
        let page: BlocksTo =
            serde_json::from_value(json!({ "kind": "newPage", "path": "a/b.md", "title": "B" }))
                .unwrap();
        assert!(
            matches!(page, BlocksTo::NewPage { path, title } if path == "a/b.md" && title == "B")
        );
        let note: BlocksTo =
            serde_json::from_value(json!({ "kind": "note", "path": "c.md" })).unwrap();
        assert!(matches!(note, BlocksTo::Note { path } if path == "c.md"));
        assert!(serde_json::from_value::<BlocksTo>(json!({ "kind": "folder" })).is_err());
    }

    #[test]
    fn embeds_reach_only_files_directly_in_attachments() {
        let dir = Path::new("/vault/.attachments");
        assert_eq!(
            attachment_file(dir, "9f86d081884c.pdf").unwrap(),
            dir.join("9f86d081884c.pdf")
        );
        for bad in [
            "",
            "../notes.md",
            "a/b.png",
            "a\\b.png",
            ".hidden",
            "..",
            "x\0.png",
        ] {
            assert!(attachment_file(dir, bad).is_err(), "{bad:?}");
        }
    }
}
