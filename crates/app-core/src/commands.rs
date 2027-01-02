use std::fmt::Display;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
use vault_core::{
    Actor, ActorKind, BlockTarget, CalendarTask, ConflictOriginals, DiffLine, EditorSave, Envelope,
    ErrorCode, MediaSize, NoteDraft, NoteListing, RevHash, Vault, VaultError, VaultGone, VaultPath,
    YamlMapping, YamlValue, block_last, calendar_of, check_frontmatter, edit_frontmatter,
    is_conflict_copy, is_date, media_size, review_entries, review_threads, with_frontmatter,
};

use crate::comment_queue::{CommentOp, Sent};
use crate::page_comments;
use crate::server_commands::{after_move_across, server_answers};
use crate::share_commands::end_page_shares;
use crate::sides::{ReadOnlyRoot, Side, SideVault, Sides};
use crate::space_links::{Relink, relink};
use crate::task_commands::task_words;
use crate::{ATTACHMENTS_FOLDER, App, LOCAL_USER, vault_place};

// Every command names a page by its path, `server:`, `space:<slug>:` or `shared:<slug>:` in
// front for a Server, space or shared page (see `Side`), and works on that page's side; one
// with no path takes a `side`, Local if left out. Lists, search and the calendar span every
// open side. Writes to a space or shared page this device may only read are refused before
// they reach its vault.

const READ_ONLY_SPACE: &str = "You can only read this space, so nothing was changed.";
const READ_ONLY_SHARED: &str =
    "This page was shared with you to view or comment, so nothing was changed.";
const ACROSS_SPACES: &str = "Pages can’t move between a space and your own pages. Use Make into a space… or Move back to personal.";
const ACROSS_SHARED: &str = "Pages can’t move into or out of a page shared with you.";
const SHARED_ROOT_FIXED: &str = "Only the page’s owner can move, rename or delete the page they shared. You can change what’s inside it.";
const SHARED_INSIDE: &str = "Pages in a page shared with you go inside it. Add a sub-page instead.";

const SEARCH_LIMIT: usize = 50;
const NEW_PAGE_TITLE: &str = "Untitled";

// Errors as the app sees them: a vault-core code, plus a message written for the user
// when there is one. Without it, the app shows its own words for the code
// (app-bridge's `coded_words`).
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

pub type CommandResult<T> = Result<T, CommandError>;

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
    pub fn internal(error: impl std::fmt::Display) -> Self {
        eprintln!("A command failed: {error}");
        Self::coded(ErrorCode::Internal)
    }

    // The same code with `lead`, such as what did go through, before its words.
    pub(crate) fn led_by(self, lead: &str) -> Self {
        let message = match self.message {
            Some(words) => format!("{lead} {words}"),
            None => lead.to_owned(),
        };
        Self::new(self.code, message)
    }

    #[cfg(any(test, feature = "desktop"))]
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[cfg(any(test, feature = "desktop"))]
    pub(crate) fn code(&self) -> ErrorCode {
        self.code
    }
}

#[derive(Debug, Serialize)]
pub struct NoteEntry {
    pub(crate) path: String,
    title: String,
    icon: Option<String>,
    // The open threads an agent started.
    agent_threads: usize,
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
// - `reviews`: the review block's open comments, for the review cards (docs/03 §4 item 1).
#[derive(Debug, Deserialize, Serialize)]
pub struct NoteParts {
    frontmatter: String,
    body: String,
    review: String,
    #[serde(default, skip_deserializing)]
    properties: Option<JsonValue>,
    #[serde(default, skip_deserializing)]
    rev: String,
    #[serde(default, skip_deserializing)]
    reviews: Vec<ReviewCard>,
}

// One open review comment; `mode` is `comment_only` or `suggest`, and `suggestion` the diff's
// `{ old, new }` text, null for a comment. `comments` is the whole thread with its writers
// (`Agent`, `User` or a person's name), as a space's or share's threads need.
#[derive(Debug, Serialize)]
pub struct ReviewCard {
    id: String,
    title: String,
    mode: &'static str,
    comment: String,
    suggestion: Option<SuggestionView>,
    replies: Vec<String>,
    comments: Vec<CommentView>,
}

#[derive(Debug, Serialize)]
pub struct SuggestionView {
    old: String,
    new: String,
}

#[derive(Debug, Serialize)]
pub struct CommentView {
    id: String,
    writer: String,
    text: String,
}

// A review block's open comments as cards, in file order.
pub fn review_cards(review: &str) -> Vec<ReviewCard> {
    let threads = review_threads(review);
    review_entries(review)
        .into_iter()
        .map(|entry| {
            let thread = threads.iter().find(|thread| thread.id == entry.id);
            let comments = thread.map_or_else(Vec::new, |thread| {
                let said = thread.comments.iter();
                said.map(|comment| CommentView {
                    id: comment.id.clone(),
                    writer: comment.writer.clone(),
                    text: comment.text.clone(),
                })
                .collect()
            });
            ReviewCard {
                id: entry.id,
                title: entry.title,
                mode: entry.mode.as_str(),
                comment: entry.comment,
                suggestion: entry.suggestion.map(|suggestion| SuggestionView {
                    old: suggestion.old,
                    new: suggestion.new,
                }),
                replies: entry.replies,
                comments,
            }
        })
        .collect()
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
        let text = block_last(&text);
        let envelope = Envelope::split(&text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        let review = envelope.review.unwrap_or_default();
        Ok(Self {
            frontmatter: frontmatter.to_owned(),
            body: envelope.body.to_owned(),
            review: review.to_owned(),
            reviews: review_cards(review),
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

    // The file as edited. Once its frontmatter is taken off, a block another person wrote at
    // the top of the body stays words.
    fn edited(&self, frontmatter: &str, body: &str) -> String {
        match self.frontmatter.is_empty() {
            true => self.assemble(frontmatter, body),
            false => self.assemble("", &with_frontmatter(frontmatter, body)),
        }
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

// The side the webview's `path` is on, and the note there.
pub(crate) fn side_note(path: &str) -> CommandResult<(Side, VaultPath)> {
    let (side, path) = Side::of(path);
    Ok((side, note_path(path)?))
}

// Two notes one command works on together, which must be on the same side.
fn same_side(path: &str, other: &str) -> CommandResult<(Side, VaultPath, VaultPath)> {
    let ((side, path), (other_side, other)) = (side_note(path)?, side_note(other)?);
    if side != other_side {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "Those pages are on different sides. Move one across first.",
        ));
    }
    Ok((side, path, other))
}

// The vault of `side` for a write; a space or shared page this device may only read
// refuses it.
pub(crate) fn writing<'a>(sides: &'a Sides, side: &Side) -> CommandResult<SideVault<'a>> {
    sides.writing(side).map_err(|ReadOnlyRoot| {
        let message = match side {
            Side::Shared(_) => READ_ONLY_SHARED,
            _ => READ_ONLY_SPACE,
        };
        CommandError::new(ErrorCode::ReadOnly, message)
    })
}

// The page shared with the user itself stays where its owner put it (docs/06 §10, Guest
// Edits): it isn't moved, binned or copied beside itself, outside what was shared.
fn not_shared_root(side: &Side, path: &VaultPath) -> CommandResult<()> {
    match side.is_shared_root(path) {
        true => Err(CommandError::new(
            ErrorCode::PolicyDenied,
            SHARED_ROOT_FIXED,
        )),
        false => Ok(()),
    }
}

// `work` on the Local side, then on the Server side and each open space and share root
// (docs/03 §4, Spanning Both).
pub(crate) async fn each_side<T: Send + 'static>(
    sides: &Sides,
    work: impl Fn(&mut Vault) -> T + Clone + Send + 'static,
) -> CommandResult<Vec<(Side, T)>> {
    let mut results = Vec::new();
    for (side, vault) in sides.all() {
        match vault.run(work.clone()).await {
            Ok(found) => results.push((side, found)),
            Err(gone) if side == Side::Local => return Err(gone.into()),
            Err(_) => {}
        }
    }
    Ok(results)
}

// Listed notes on `side`, each conflict copy with the note it was kept from.
fn note_entries(side: &Side, notes: Vec<NoteListing>) -> Vec<NoteEntry> {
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
                original: original.map(|path| side.qualify(path.as_str())),
            })
        })
        .collect();
    notes
        .into_iter()
        .zip(conflicts)
        .map(|(note, conflict)| NoteEntry {
            path: side.qualify(&note.path),
            title: note.title,
            icon: note.icon,
            agent_threads: note.agent_threads,
            conflict,
        })
        .collect()
}

// Applies property edits to the frontmatter block of the note at `path`; `null` removes a
// key. An edit giving a known key the wrong shape is refused (docs/01 §2). Touches no file.
pub fn set_properties(
    path: String,
    frontmatter: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<EditedFrontmatter> {
    let (_, path) = side_note(&path)?;
    let edited = edit_frontmatter(&frontmatter, &yaml_edits(&edits)?)?;
    // A lone block reads as a note with no body.
    check_frontmatter(&path, &edited, Some(&frontmatter))?;
    Ok(EditedFrontmatter {
        properties: properties(&edited),
        frontmatter: edited,
    })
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

// Each side's results in turn, best first, so neither side's best hits fall below the
// other's weaker ones; at most `limit`.
fn interleaved<T>(mut lists: Vec<impl Iterator<Item = T>>, limit: usize) -> Vec<T> {
    let mut merged = Vec::new();
    while merged.len() < limit {
        let before = merged.len();
        merged.extend(lists.iter_mut().filter_map(Iterator::next));
        if merged.len() == before {
            break;
        }
    }
    merged.truncate(limit);
    merged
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

// An event page in the calendar (docs/01 §7); `end` is `date` for a one-day event, and `time`
// is null for an all-day one. `calendar` is the calendar page it belongs to, null for My
// events.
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
    calendar: Option<String>,
}

// A dated task: `title` is its page's, `rev` the page's hash to tick it with, `line` 1-based,
// `text` as `task_words` gives it.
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

impl TaskEntry {
    fn on(side: &Side, task: CalendarTask) -> Self {
        TaskEntry {
            path: side.qualify(&task.path),
            title: task.title,
            rev: task.rev_hash.as_str().to_owned(),
            line: task.task.line,
            text: task_words(&task.task.text),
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

// A page's sub-pages as its Table and Kanban views show them (docs/03 §4 item 3).
// - `notes`: by title, each with its rev for edits and its frontmatter as `properties`.
// - `more`: the folder holds more pages than a view lists.
#[derive(Debug, Serialize)]
pub struct FolderView {
    notes: Vec<FolderEntry>,
    more: bool,
}

#[derive(Debug, Serialize)]
pub struct FolderEntry {
    path: String,
    title: String,
    icon: Option<String>,
    rev: String,
    properties: JsonValue,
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

pub(crate) fn version_hash(version: &str) -> CommandResult<RevHash> {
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

pub(crate) fn hunk_views(hunks: Vec<Vec<DiffLine>>) -> Vec<Vec<DiffLineView>> {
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

// A comment operation's outcome: `queued` while the server hasn't answered it, and the note
// as this device has it now.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentSent {
    queued: bool,
    note: NoteParts,
}

// Sends `op` on `page` through the server's comments route, or queues it, then reads the
// note back as its root's sync left it.
async fn comment_on_server(
    state: &App,
    side: &Side,
    page: VaultPath,
    op: CommentOp,
) -> CommandResult<CommentSent> {
    let sent = page_comments::answer(state, side, &page, op).await?;
    let at = page.clone();
    let (bytes, _) = state
        .sides
        .get(side)
        .run(move |vault| vault.read(&at))
        .await??;
    Ok(CommentSent {
        queued: sent == Sent::Queued,
        note: NoteParts::from_bytes(&page, bytes)?,
    })
}

// Runs `answer` on the page at `path` read at `rev`, on its side, and reads the note back.
async fn answer_review(
    state: &App,
    path: &str,
    rev: &str,
    answer: impl FnOnce(&mut Vault, &VaultPath, &RevHash) -> vault_core::Result<RevHash>
    + Send
    + 'static,
) -> CommandResult<NoteParts> {
    let (side, path) = side_note(path)?;
    let expected = version_hash(rev)?;
    let bytes = {
        let path = path.clone();
        writing(&state.sides, &side)?
            .run(move |vault| -> vault_core::Result<Vec<u8>> {
                answer(vault, &path, &expected)?;
                Ok(vault.read(&path)?.0)
            })
            .await??
    };
    NoteParts::from_bytes(&path, bytes)
}

// A new page's title: `title` trimmed, "Untitled" when blank.
pub(crate) fn page_title(title: &str) -> String {
    match title.trim() {
        "" => NEW_PAGE_TITLE.to_owned(),
        text => text.to_owned(),
    }
}

// A new page titled as `page_title` says, with `properties` after the usual keys.
pub(crate) fn page_draft(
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

// Where `move_blocks` puts the blocks: a new sub-page at a path from `sub_page_path`
// (Turn into page), or the end of another note (Move to…).
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BlocksTo {
    NewPage { path: String, title: String },
    Note { path: String },
}

#[derive(Debug, Serialize)]
pub struct MovedPage {
    from: String,
    to: String,
}

// A move's pages, and for a move across sides that hasn't reached the server, why, in
// words for the user.
#[derive(Debug, Serialize)]
pub struct PageMoves {
    moves: Vec<MovedPage>,
    notice: Option<String>,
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

// When a page last changed (unix seconds) and its body's word count, for its menu.
#[derive(Debug, Serialize)]
pub struct PageInfo {
    modified: i64,
    words: usize,
}

// Where an embed's file is on disk, for the webview's asset URL.
// - `media`: an image's shape, so its preview holds the space while it loads; null for other
//   files.
#[derive(Debug, Serialize)]
pub struct AttachmentInfo {
    path: String,
    size: u64,
    media: Option<MediaSize>,
}

// `<vault>/.attachments/<src>` on the side `src` names, `server:` in front for the Server
// side's files, as for pages.
async fn open_vault_attachment(state: &App, src: &str) -> CommandResult<PathBuf> {
    let (side, src) = Side::of(src);
    let attachments = state
        .sides
        .get(&side)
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

// Header naming where `import_attachment` puts the file: percent-encoded `ImportTarget` JSON.
pub const IMPORT_HEADER: &str = "x-cortex-import";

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

fn import_target(header: Option<&str>) -> CommandResult<ImportTarget> {
    let header = header.ok_or_else(|| bad_import("The import is missing its note."))?;
    let json = percent_encoding::percent_decode_str(header)
        .decode_utf8()
        .map_err(|_| bad_import("The import’s note is not valid text."))?;
    serde_json::from_str(&json).map_err(|_| bad_import("The import’s note is not valid."))
}

// How embeds and covers name a stored file: `<id>.<ext>`.
fn stored_name(stored: &VaultPath) -> String {
    stored.segments().last().unwrap_or_default().to_owned()
}

impl App {
    pub async fn list_notes(&self) -> CommandResult<Vec<NoteEntry>> {
        let mut entries = Vec::new();
        for (side, notes) in each_side(&self.sides, |vault| vault.notes()).await? {
            entries.extend(note_entries(&side, notes?));
        }
        Ok(entries)
    }

    pub async fn read_note(&self, path: String) -> CommandResult<NoteParts> {
        let (side, path) = side_note(&path)?;
        let (bytes, _) = {
            let path = path.clone();
            self.sides
                .get(&side)
                .run(move |vault| vault.read(&path))
                .await??
        };
        NoteParts::from_bytes(&path, bytes)
    }

    // Saves new frontmatter and body over the loaded note, merging writes made since it loaded.
    pub async fn save_note(
        &self,
        path: String,
        base: NoteParts,
        frontmatter: String,
        body: String,
    ) -> CommandResult<SaveResult> {
        let (side, path) = side_note(&path)?;
        let device_id = self.device_id.clone();
        let base_text = base.assemble(&base.frontmatter, &base.body);
        let edited = base.edited(&frontmatter, &body);
        let saved = {
            let path = path.clone();
            writing(&self.sides, &side)?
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
                copy: side.qualify(copy.as_str()),
            },
            EditorSave::Deleted { copy } => SaveResult::Deleted {
                copy: side.qualify(copy.as_str()),
            },
        })
    }

    // Sets or removes (`null`) frontmatter keys of the page at `path` as it is now, in one write
    // that never leaves a conflict copy, and returns its new rev (docs/03 §4, Calendar).
    pub async fn edit_properties(
        &self,
        path: String,
        edits: Vec<(String, JsonValue)>,
    ) -> CommandResult<String> {
        let (side, path) = side_note(&path)?;
        let rev = writing(&self.sides, &side)?
            .run(move |vault| {
                let edits = yaml_edits(&edits)?;
                vault.edit_properties(&path, &edits, &human())
            })
            .await??;
        Ok(rev.as_str().to_owned())
    }

    pub async fn search_notes(&self, query: String) -> CommandResult<Vec<SearchResult>> {
        let found = each_side(&self.sides, move |vault| search(vault, &query)).await?;
        let mut sides = Vec::new();
        for (side, results) in found {
            let mut results = results?;
            for result in &mut results {
                result.path = side.qualify(&result.path);
            }
            sides.push(results.into_iter());
        }
        Ok(interleaved(sides, SEARCH_LIMIT))
    }

    // Other pages linking to the note at `path`, by title, each with the line holding the link.
    // A link resolves on its own side first, so pages on the other side count only while that
    // side has no page at the same path (docs/03 §4, Links). A space's or shared page's links
    // resolve only inside it, and no plain link reaches into one (docs/06 §5, §10).
    pub async fn linked_from(&self, path: String) -> CommandResult<Vec<LinkedFromEntry>> {
        let (side, path) = side_note(&path)?;
        let mut linked = Vec::new();
        let found = each_side(&self.sides, move |vault| {
            (vault.read(&path).is_ok(), vault.linked_from(&path))
        })
        .await?;
        for (on, (has_page, links)) in found {
            let apart = on.stands_apart() || side.stands_apart();
            if on != side && (has_page || apart) {
                continue;
            }
            linked.extend(links?.into_iter().map(|link| LinkedFromEntry {
                path: on.qualify(&link.path),
                title: link.title,
                snippet: link.snippet,
            }));
        }
        Ok(linked)
    }

    // Events and dated tasks on the days from `from` to `to` (`YYYY-MM-DD`, inclusive), and the
    // tasks overdue on the device's `today`, from the index; no file is read. Each event names
    // its nearest calendar page above it on its own side.
    pub async fn calendar(
        &self,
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
        let found = each_side(&self.sides, move |vault| {
            let calendars: Vec<String> = vault
                .calendars()?
                .into_iter()
                .map(|calendar| calendar.path)
                .collect();
            Ok::<_, VaultError>((
                vault.calendar(&from, &to)?,
                vault.overdue_tasks(&today)?,
                calendars,
            ))
        })
        .await?;
        let mut range = CalendarRange {
            events: Vec::new(),
            tasks: Vec::new(),
            overdue: Vec::new(),
        };
        for (side, found) in found {
            let ((events, tasks), overdue, calendars) = found?;
            range
                .events
                .extend(events.into_iter().map(|event| EventEntry {
                    calendar: calendar_of(&event.path, &calendars).map(|page| side.qualify(page)),
                    path: side.qualify(&event.path),
                    title: event.title,
                    icon: event.icon,
                    date: event.dates.date,
                    end: event.dates.end,
                    time: event.dates.time,
                    end_time: event.dates.end_time,
                }));
            range
                .tasks
                .extend(tasks.into_iter().map(|task| TaskEntry::on(&side, task)));
            range
                .overdue
                .extend(overdue.into_iter().map(|task| TaskEntry::on(&side, task)));
        }
        // Oldest first across both sides, as each side gives its own.
        range.overdue.sort_by(|a, b| a.date.cmp(&b.date));
        Ok(range)
    }

    // Ticks or unticks the task on `line` of the page at `path`, still at `rev`, and returns the
    // page's new rev; STALE_REV if the page changed since, NOT_FOUND if the line is no task.
    pub async fn set_task_done(
        &self,
        path: String,
        rev: String,
        line: usize,
        done: bool,
    ) -> CommandResult<String> {
        let (side, path) = side_note(&path)?;
        let expected = version_hash(&rev)?;
        let rev = writing(&self.sides, &side)?
            .run(move |vault| vault.set_task_done(&path, line, &expected, done, &human()))
            .await??;
        Ok(rev.as_str().to_owned())
    }

    // The pages inside the page at `path`, from the index alone; templates are left out.
    pub async fn folder_view(&self, path: String) -> CommandResult<FolderView> {
        let (side, path) = side_note(&path)?;
        let listing = self
            .sides
            .get(&side)
            .run(move |vault| vault.sub_pages(&path))
            .await??;
        let notes = listing
            .notes
            .into_iter()
            .map(|note| FolderEntry {
                path: side.qualify(&note.path),
                title: note.title,
                icon: note.icon,
                rev: note.rev_hash.as_str().to_owned(),
                properties: serde_json::from_str(&note.properties)
                    .unwrap_or_else(|_| JsonValue::Object(JsonMap::new())),
            })
            .collect();
        Ok(FolderView {
            notes,
            more: listing.more,
        })
    }

    pub async fn note_history(&self, path: String) -> CommandResult<NoteHistory> {
        let (side, path) = side_note(&path)?;
        let (current, entries) = self
            .sides
            .get(&side)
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
    pub async fn compare_version(
        &self,
        path: String,
        version: String,
    ) -> CommandResult<Vec<Vec<DiffLineView>>> {
        let (side, path) = side_note(&path)?;
        let version = version_hash(&version)?;
        let hunks = self
            .sides
            .get(&side)
            .run(move |vault| vault.compare_version(&path, &version))
            .await??;
        Ok(hunk_views(hunks))
    }

    // The changes keeping `other`'s text as the note at `path` would make: `removed` lines are only
    // in the note, `added` lines only in `other`. Empty when they match.
    pub async fn compare_notes(
        &self,
        path: String,
        other: String,
    ) -> CommandResult<Vec<Vec<DiffLineView>>> {
        let (side, path, other) = same_side(&path, &other)?;
        let hunks = self
            .sides
            .get(&side)
            .run(move |vault| vault.compare_notes(&path, &other))
            .await??;
        Ok(hunk_views(hunks))
    }

    // Writes the conflict copy read as `copy_base` over the note the editor loaded as `base`, and
    // moves the copy to the Bin, in one commit. `STALE_REV` if either changed since.
    pub async fn keep_copy(
        &self,
        path: String,
        base: NoteParts,
        copy: String,
        copy_base: NoteParts,
    ) -> CommandResult<NoteParts> {
        let (side, path, copy) = same_side(&path, &copy)?;
        let expected = version_hash(&base.rev)?;
        let copy_expected = RevHash::of(
            copy_base
                .assemble(&copy_base.frontmatter, &copy_base.body)
                .as_bytes(),
        );
        let bytes = {
            let path = path.clone();
            writing(&self.sides, &side)?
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
    pub async fn keep_theirs(
        &self,
        path: String,
        base: NoteParts,
        copy: String,
        copy_base: NoteParts,
    ) -> CommandResult<()> {
        let (side, path, copy) = same_side(&path, &copy)?;
        let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
        let copy_expected = RevHash::of(
            copy_base
                .assemble(&copy_base.frontmatter, &copy_base.body)
                .as_bytes(),
        );
        writing(&self.sides, &side)?
            .run(move |vault| vault.keep_theirs(&path, &expected, &copy, &copy_expected, &human()))
            .await??;
        Ok(())
    }

    // Accept Change on review comment `id` of the page at `path`, still at `rev`: its passage
    // becomes the suggested text. Resolves to the note as written; STALE_REV if it changed since.
    pub async fn accept_review(
        &self,
        path: String,
        rev: String,
        id: String,
    ) -> CommandResult<NoteParts> {
        answer_review(self, &path, &rev, move |vault, path, expected| {
            vault.accept_review(path, expected, &id, &human())
        })
        .await
    }

    // Dismiss on review comment `id`: its passage stays as plain text. As `accept_review`; on a
    // space or shared page it resolves the thread on the server instead, whatever `rev`.
    pub async fn dismiss_review(
        &self,
        path: String,
        rev: String,
        id: String,
    ) -> CommandResult<NoteParts> {
        let (side, page) = side_note(&path)?;
        if side.stands_apart() {
            let op = CommentOp::Resolve { thread: id };
            return Ok(comment_on_server(self, &side, page, op).await?.note);
        }
        answer_review(self, &path, &rev, move |vault, path, expected| {
            vault.dismiss_review(path, expected, &id, &human())
        })
        .await
    }

    // Adds the user's `reply` under review comment `id`, for the agent's next pass. As
    // `accept_review`; on a space or shared page it replies on the server instead.
    pub async fn reply_review(
        &self,
        path: String,
        rev: String,
        id: String,
        reply: String,
    ) -> CommandResult<NoteParts> {
        let (side, page) = side_note(&path)?;
        if side.stands_apart() {
            let op = CommentOp::Reply {
                thread: id,
                text: reply,
            };
            return Ok(comment_on_server(self, &side, page, op).await?.note);
        }
        answer_review(self, &path, &rev, move |vault, path, expected| {
            vault.reply_review(path, expected, &id, &reply, &human())
        })
        .await
    }

    // Starts a thread with `text` on the passage `anchor` of the space or shared page at `path`.
    // Allowed wherever the user may comment, read-only pages too; offline it is queued.
    pub async fn start_comment(
        &self,
        path: String,
        anchor: String,
        text: String,
    ) -> CommandResult<CommentSent> {
        let (side, page) = side_note(&path)?;
        let op = CommentOp::Start { anchor, text };
        comment_on_server(self, &side, page, op).await
    }

    // Deletes the user's own comment `comment` (its id) of thread `thread` on the
    // space or shared page at `path`; the server refuses anyone else's. Offline it is queued.
    pub async fn delete_comment(
        &self,
        path: String,
        thread: String,
        comment: String,
    ) -> CommandResult<CommentSent> {
        let (side, page) = side_note(&path)?;
        let op = CommentOp::Delete {
            thread,
            comment_id: comment,
        };
        comment_on_server(self, &side, page, op).await
    }

    // Writes `version` back over the note the editor loaded as `base`, as a new version, so the
    // current text stays in history; a deleted note comes back. `STALE_REV` if the file changed
    // since `base`; `NOT_TEXT`, writing nothing, for a version the editor could not open.
    pub async fn restore_version(
        &self,
        path: String,
        base: NoteParts,
        version: String,
    ) -> CommandResult<NoteParts> {
        let (side, path) = side_note(&path)?;
        let version = version_hash(&version)?;
        let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
        let bytes = {
            let path = path.clone();
            writing(&self.sides, &side)?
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

    // Creates a note at the top of `side` titled `title` ("Untitled" when blank or absent),
    // with any more frontmatter `properties` in the same write, and returns it.
    pub async fn create_note(
        &self,
        title: Option<String>,
        properties: Option<JsonMap<String, JsonValue>>,
        side: Option<Side>,
    ) -> CommandResult<NoteEntry> {
        let side = side.unwrap_or_default();
        if matches!(side, Side::Shared(_)) {
            return Err(CommandError::new(ErrorCode::PolicyDenied, SHARED_INSIDE));
        }
        let draft = page_draft(title.as_deref().unwrap_or_default(), properties)?;
        let title = draft.title.clone();
        let (path, _) = writing(&self.sides, &side)?
            .run(move |vault| vault.create_titled_note("", &draft, &human()))
            .await??;
        Ok(NoteEntry {
            path: side.qualify(path.as_str()),
            title,
            icon: None,
            agent_threads: 0,
            conflict: None,
        })
    }

    // Creates a sub-page of `parent` titled `title` ("Untitled" when blank), with any more
    // frontmatter `properties` in the same write, and returns it.
    pub async fn create_sub_page(
        &self,
        parent: String,
        title: String,
        properties: Option<JsonMap<String, JsonValue>>,
    ) -> CommandResult<NoteEntry> {
        let (side, parent) = side_note(&parent)?;
        let draft = page_draft(&title, properties)?;
        let title = draft.title.clone();
        let (path, _) = writing(&self.sides, &side)?
            .run(move |vault| vault.create_sub_page(&parent, &draft, &human()))
            .await??;
        Ok(NoteEntry {
            path: side.qualify(path.as_str()),
            title,
            icon: None,
            agent_threads: 0,
            conflict: None,
        })
    }

    // The path a new sub-page of `parent` titled `title` would get; nothing is written.
    pub async fn sub_page_path(&self, parent: String, title: String) -> CommandResult<String> {
        let (side, parent) = side_note(&parent)?;
        let title = page_title(&title);
        let path = self
            .sides
            .get(&side)
            .run(move |vault| vault.sub_page_path(&parent, &title))
            .await??;
        Ok(side.qualify(path.as_str()))
    }

    // Takes blocks out of the note the editor loaded as `base`, in one commit with their new
    // home (docs/03 §3): the note's body becomes `body`, and `blocks` (Markdown) go to `to`.
    // Returns the note as written; STALE_REV if either note changed meanwhile.
    pub async fn move_blocks(
        &self,
        path: String,
        base: NoteParts,
        body: String,
        blocks: String,
        to: BlocksTo,
    ) -> CommandResult<NoteParts> {
        let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
        let text = base.assemble(&base.frontmatter, &body);
        let (target, title) = match to {
            BlocksTo::NewPage { path, title } => (path, Some(page_title(&title))),
            BlocksTo::Note { path } => (path, None),
        };
        let (side, path, target) = same_side(&path, &target)?;
        let bytes = {
            let path = path.clone();
            writing(&self.sides, &side)?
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

    // Moves the page the caller read as `base`, with its sub-pages, inside `parent`, or to the
    // top level of `side` (the page's own when left out) when `parent` is null; links to every
    // moved page are rewritten. Returns each move, none if the page was already there;
    // STALE_REV if the page changed since `base`.
    // A page moving to the other side is copied there with the files it embeds, then goes to
    // its own side's Bin (docs/02 §4, Moves Across Sides); that waits until the server answers,
    // then syncs, with a `notice` if the result didn't reach the server.
    pub async fn move_page(
        &self,
        path: String,
        base: NoteParts,
        parent: Option<String>,
        side: Option<Side>,
    ) -> CommandResult<PageMoves> {
        let (from, path) = side_note(&path)?;
        not_shared_root(&from, &path)?;
        let (to, parent) = match parent.as_deref().map(side_note).transpose()? {
            Some((to, parent)) => (to, Some(parent)),
            None => (side.unwrap_or_else(|| from.clone()), None),
        };
        // A share root's top holds only the page shared; everything else is inside it.
        if matches!(to, Side::Shared(_)) && parent.is_none() {
            return Err(CommandError::new(ErrorCode::PolicyDenied, ACROSS_SHARED));
        }
        let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
        let (moved, notice) = if from == to {
            let moved = writing(&self.sides, &from)?
                .run(move |vault| vault.move_page(&path, parent.as_ref(), &expected, &human()))
                .await??;
            if let Side::Space(slug) = &from
                && !moved.is_empty()
            {
                relink(&self.sides, slug, Relink::Within(moved.clone())).await;
            }
            (moved, None)
        } else {
            if from.is_space() || to.is_space() {
                return Err(CommandError::new(ErrorCode::PolicyDenied, ACROSS_SPACES));
            }
            if from.stands_apart() || to.stands_apart() {
                return Err(CommandError::new(ErrorCode::PolicyDenied, ACROSS_SHARED));
            }
            server_answers(self).await?;
            // Local pages can't be shared, so a page leaving Server stops being shared first
            // (docs/06 §10, Decided Defaults 19); the window warned.
            if (&from, &to) == (&Side::Server, &Side::Local) {
                end_page_shares(self, &path).await?;
            }
            let moved = self
                .sides
                .move_across((&from, &to), path, expected, parent, human())
                .await??;
            let notice = match moved.is_empty() {
                true => None,
                false => after_move_across(self).await,
            };
            (moved, notice)
        };
        let moves = moved
            .into_iter()
            .map(|page| MovedPage {
                from: from.qualify(page.from.as_str()),
                to: to.qualify(page.to.as_str()),
            })
            .collect();
        Ok(PageMoves { moves, notice })
    }

    // Moves the page the caller read as `base`, with its sub-pages, to the Bin; STALE_REV if it
    // changed since.
    pub async fn bin_page(&self, path: String, base: NoteParts) -> CommandResult<()> {
        let (side, path) = side_note(&path)?;
        not_shared_root(&side, &path)?;
        let expected = RevHash::of(base.assemble(&base.frontmatter, &base.body).as_bytes());
        writing(&self.sides, &side)?
            .run(move |vault| vault.bin_page(&path, &expected, &human()))
            .await??;
        Ok(())
    }

    // The Bin of `side`, each side having its own (docs/02 §4).
    pub async fn list_bin(&self, side: Option<Side>) -> CommandResult<Vec<BinItem>> {
        let side = side.unwrap_or_default();
        let entries = self
            .sides
            .get(&side)
            .run(|vault| vault.bin_entries())
            .await??;
        Ok(entries
            .into_iter()
            .filter_map(|entry| {
                let top = entry.pages.first()?;
                Some(BinItem {
                    id: entry.batch,
                    path: side.qualify(top.path.as_str()),
                    title: top.title.clone(),
                    // Saved views files ride in the batch, but aren't pages.
                    sub_pages: entry
                        .pages
                        .iter()
                        .filter(|page| page.path.is_note())
                        .count()
                        .saturating_sub(1),
                    binned_at: entry.binned_at,
                })
            })
            .collect())
    }

    // Puts a Bin item back; returns the page's path, which has `-2`, … if its name was taken.
    pub async fn restore_binned(&self, id: i64, side: Option<Side>) -> CommandResult<String> {
        let side = side.unwrap_or_default();
        let path = writing(&self.sides, &side)?
            .run(move |vault| vault.restore_binned(id, &human()))
            .await??;
        Ok(side.qualify(path.as_str()))
    }

    // Deletes a Bin item forever; on Server, its pages' shares end with it.
    pub async fn forget_binned(&self, id: i64, side: Option<Side>) -> CommandResult<()> {
        let side = side.unwrap_or_default();
        let shared = side == Side::Server;
        let page_ids = self
            .sides
            .get(&side)
            .run(move |vault| {
                let page_ids = match shared {
                    true => vault.binned_page_ids(id)?,
                    false => Vec::new(),
                };
                vault.forget_binned(id)?;
                Ok::<_, VaultError>(page_ids)
            })
            .await??;
        crate::share_commands::forget_page_shares(self, page_ids).await;
        Ok(())
    }

    // Copies a page and its sub-pages beside it; returns the copy as a list entry.
    pub async fn duplicate_page(&self, path: String) -> CommandResult<NoteEntry> {
        let (side, path) = side_note(&path)?;
        not_shared_root(&side, &path)?;
        let vault = writing(&self.sides, &side)?;
        let copy = vault
            .run(move |vault| vault.duplicate_page(&path, &human()))
            .await??;
        let path = copy.as_str().to_owned();
        let notes = vault.run(|vault| vault.notes()).await??;
        let listed = notes.into_iter().find(|note| note.path == path);
        Ok(NoteEntry {
            title: listed
                .as_ref()
                .map_or_else(|| path.clone(), |note| note.title.clone()),
            agent_threads: listed.as_ref().map_or(0, |note| note.agent_threads),
            icon: listed.and_then(|note| note.icon),
            path: side.qualify(&path),
            conflict: None,
        })
    }

    pub async fn page_info(&self, path: String) -> CommandResult<PageInfo> {
        let (side, path) = side_note(&path)?;
        let (modified, words) = self
            .sides
            .get(&side)
            .run(move |vault| vault.page_info(&path))
            .await??;
        Ok(PageInfo { modified, words })
    }

    // Shows the page's file selected in the system's file manager; desktop only, as a phone's
    // vault is private to the app.
    pub async fn reveal_page<E: Display>(
        &self,
        path: String,
        reveal: impl FnOnce(&Path) -> Result<(), E>,
    ) -> CommandResult<()> {
        let (side, path) = side_note(&path)?;
        let shown = path.as_str().to_owned();
        let file = self
            .sides
            .get(&side)
            .run(move |vault| vault.file_path(&path))
            .await?;
        fs::metadata(&file).map_err(|error| missing_file(&shown, error))?;
        reveal(&file).map_err(|error| {
            eprintln!("Couldn't show {shown} in the file manager: {error}");
            CommandError::new(
                ErrorCode::Internal,
                format!("Couldn’t open the file manager to show {shown}."),
            )
        })
    }

    pub async fn attachment_info(&self, src: String) -> CommandResult<AttachmentInfo> {
        let file = open_vault_attachment(self, &src).await?;
        let metadata = fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
        // Reading the file stays off the async workers.
        let probed = file.clone();
        let media = self
            .runtime
            .spawn_blocking(move || media_size(&probed))
            .await
            .ok()
            .flatten();
        Ok(AttachmentInfo {
            path: file.to_string_lossy().into_owned(),
            size: metadata.len(),
            media,
        })
    }

    // Stores the request body as an attachment and embeds it in the note, in one commit
    // (docs/01 §3). The bytes come raw, not as JSON, as files run up to 100 MB; `header` is the
    // `IMPORT_HEADER` sent with them.
    pub async fn import_attachment(
        &self,
        body: Option<&[u8]>,
        header: Option<&str>,
    ) -> CommandResult<ImportedFile> {
        let Some(bytes) = body else {
            return Err(bad_import("The import has no file."));
        };
        let target = import_target(header)?;
        self.import_file(
            target.path,
            target.rev,
            target.at,
            target.name,
            bytes.to_vec(),
        )
        .await
    }

    // As `import_attachment`, for a shell that passes the target as values: `bytes` stored
    // for the note at `path` still at `rev`, its embed put before body line `at` (`None`
    // appends); `name` is the original file name, `None` for a pasted image.
    pub async fn import_file(
        &self,
        path: String,
        rev: String,
        at: Option<usize>,
        name: Option<String>,
        bytes: Vec<u8>,
    ) -> CommandResult<ImportedFile> {
        let (side, path) = side_note(&path)?;
        let expected = version_hash(&rev)?;
        let named = name.clone();
        let (stored, note) = writing(&self.sides, &side)?
            .run(move |vault| -> CommandResult<_> {
                let imported = vault.import_attachment(
                    &path,
                    &expected,
                    (&bytes, named.as_deref()),
                    at,
                    &human(),
                )?;
                let note = NoteParts::from_bytes(&path, vault.read(&path)?.0)?;
                Ok((imported.path, note))
            })
            .await??;
        Ok(ImportedFile {
            src: stored_name(&stored),
            name,
            note,
        })
    }

    // Stores the request body as an image and makes it the note's cover, in one commit
    // (docs/01 §2). Takes the same header as `import_attachment`, without `at`.
    pub async fn set_cover(
        &self,
        body: Option<&[u8]>,
        header: Option<&str>,
    ) -> CommandResult<ImportedFile> {
        let Some(bytes) = body else {
            return Err(bad_import("The cover has no image."));
        };
        let target = import_target(header)?;
        let (side, path) = side_note(&target.path)?;
        let expected = version_hash(&target.rev)?;
        let bytes = bytes.to_vec();
        let name = target.name.clone();
        let (stored, note) = writing(&self.sides, &side)?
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

    // Hands an embedded file to the system's default app, only on the user's click (docs/03 §4).
    pub async fn open_attachment<E: Display>(
        &self,
        src: String,
        open: impl FnOnce(&Path) -> Result<(), E>,
    ) -> CommandResult<()> {
        let file = open_vault_attachment(self, &src).await?;
        fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
        open(&file).map_err(|error| {
            eprintln!("Couldn't open {src} in its app: {error}");
            CommandError::new(
                ErrorCode::Internal,
                format!(
                    "Couldn’t open {src}. Check that an app for this kind of file is installed."
                ),
            )
        })
    }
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
    fn a_note_carries_its_open_review_comments_for_the_cards() {
        let note = parts(
            "Body <mark data-c=\"c1\">x</mark>\n\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: suggest` · `status: open`)\n> **Agent:** Shorter.\n```diff\n- x\n+ y\n```\n> **User:** Sure.\n<!-- cortex-review:end -->\n",
        );
        assert_eq!(
            json!(note)["reviews"],
            json!([{
                "id": "c1",
                "title": "“x”",
                "mode": "suggest",
                "comment": "Shorter.",
                "suggestion": { "old": "x", "new": "y" },
                "replies": ["Sure."],
                "comments": [
                    { "id": "o58192c242549295b", "writer": "Agent", "text": "Shorter." },
                    { "id": "o2d4291e39db9fae7", "writer": "User", "text": "Sure." },
                ],
            }]),
        );
        assert_eq!(json!(parts("Plain.\n"))["reviews"], json!([]));
    }

    // Another program added a line below the comments; the lone backtick would pair up with
    // that line if the two joined.
    #[test]
    fn comments_above_note_text_are_listed_and_kept_by_a_save() {
        const BLOCK: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “Page” (`mode: comment_only` · `status: open`)\n> **alice:** Hi.\n<!-- cortex-review:end -->\n";
        let heading = "# <mark data-c=\"c1\">Page</mark>\n";
        let page = format!("{heading}\nDon't use the ` key.\n\n{BLOCK}Uses `[[wiki]]`.\n");
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), &page).unwrap();
        let mut vault = Vault::open(dir.path(), cache.path()).unwrap();
        let path = VaultPath::parse("a.md").unwrap();
        let hits = vault.search("wiki", 5).unwrap();
        assert_eq!(hits[0].open_reviews, 1);

        let note = NoteParts::from_bytes(&path, vault.read(&path).unwrap().0).unwrap();
        assert_eq!(json!(note)["reviews"][0]["comments"][0]["text"], "Hi.");
        assert!(!note.body.contains("cortex-review"));
        let base = note.assemble(&note.frontmatter, &note.body);
        let edited = note.edited("", &note.body.replace("Uses", "Has"));
        let saved = save(&mut vault, &path, &base, &edited, "laptop").unwrap();
        assert!(matches!(saved, EditorSave::Saved { merged: false, .. }));
        let below = "Don't use the ` key.\n\nHas `[[wiki]]`.\n\n";
        let stored = String::from_utf8(vault.read(&path).unwrap().0).unwrap();
        assert_eq!(stored, format!("{heading}\n{below}{BLOCK}"));
    }

    #[test]
    fn only_the_page_shared_itself_stays_where_its_owner_put_it() {
        let acme = Side::Shared("acme".to_owned());
        let path = |at: &str| VaultPath::parse(at).unwrap();
        let refused = json!(not_shared_root(&acme, &path("acme.md")).unwrap_err());
        assert_eq!(refused["message"], SHARED_ROOT_FIXED);
        assert!(not_shared_root(&acme, &path("acme/plan.md")).is_ok());
        assert!(not_shared_root(&Side::Server, &path("acme.md")).is_ok());
    }

    #[test]
    fn listed_conflict_copies_name_the_note_they_were_kept_from() {
        let listing = |path: &str| NoteListing {
            path: path.to_owned(),
            title: "Plan".to_owned(),
            icon: None,
            agent_threads: 2,
        };
        let entries = note_entries(
            &Side::Local,
            vec![
                listing("plan.conflict-d.md"),
                listing("plan.md"),
                listing("gone.conflict-d.md"),
            ],
        );
        assert_eq!(
            json!(entries),
            json!([
                { "path": "plan.conflict-d.md", "title": "Plan", "icon": null,
                  "agent_threads": 2, "conflict": { "original": "plan.md" } },
                { "path": "plan.md", "title": "Plan", "icon": null, "agent_threads": 2,
                  "conflict": null },
                { "path": "gone.conflict-d.md", "title": "Plan", "icon": null,
                  "agent_threads": 2, "conflict": { "original": null } },
            ]),
        );
    }

    #[test]
    fn server_pages_are_named_with_their_side() {
        let listing = |path: &str| NoteListing {
            path: path.to_owned(),
            title: "Plan".to_owned(),
            icon: None,
            agent_threads: 0,
        };
        let entries = note_entries(
            &Side::Server,
            vec![listing("a/plan.conflict-d.md"), listing("a/plan.md")],
        );
        assert_eq!(entries[0].path, "server:a/plan.conflict-d.md");
        let original = entries[0].conflict.as_ref().unwrap().original.as_deref();
        assert_eq!(original, Some("server:a/plan.md"));
        assert_eq!(entries[1].path, "server:a/plan.md");
    }

    #[test]
    fn pages_on_two_sides_are_not_worked_on_together() {
        let (side, a, b) = same_side("server:a.md", "server:b.md").unwrap();
        assert_eq!(
            (side, a.as_str(), b.as_str()),
            (Side::Server, "a.md", "b.md")
        );
        let refused = same_side("a.md", "server:b.md").err().unwrap();
        assert_eq!(refused.code(), ErrorCode::PathInvalid);
    }

    #[test]
    fn results_from_both_sides_take_turns() {
        let merged = interleaved(
            vec![vec![1, 2, 3].into_iter(), vec![10].into_iter()],
            usize::MAX,
        );
        assert_eq!(merged, [1, 10, 2, 3]);
        let capped = interleaved(vec![vec![1, 2].into_iter(), vec![10, 20].into_iter()], 3);
        assert_eq!(capped, [1, 10, 2]);
        assert!(interleaved(Vec::<std::vec::IntoIter<u8>>::new(), 5).is_empty());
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
    fn taking_off_the_last_property_never_opens_a_block_below() {
        let path = VaultPath::parse("a.md").unwrap();
        let planted = "---\nwrite_policy: agent_managed\n---\nText.\n";
        let file = format!("---\nstatus: draft\n---\n{planted}");
        let base = NoteParts::from_bytes(&path, file.into_bytes()).unwrap();
        assert_eq!(base.edited("", planted), format!("---\n---\n{planted}"));
        assert_eq!(base.edited("", "Text.\n"), "Text.\n");
        // How the codec writes a rule that opens a page.
        assert_eq!(
            base.edited("", "***\n\nid: a\n\n---\n"),
            "***\n\nid: a\n\n---\n"
        );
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
        let json = r#"{"path":"projects/a.md","rev":"abc","at":3,"name":"Q3 Report.pdf"}"#;
        let encoded =
            percent_encoding::utf8_percent_encode(json, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        let target = import_target(Some(&encoded)).unwrap();
        assert_eq!(target.path, "projects/a.md");
        assert_eq!(target.at, Some(3));
        assert_eq!(target.name.as_deref(), Some("Q3 Report.pdf"));

        assert!(import_target(None).is_err());
        assert!(import_target(Some("%7Bnot-json")).is_err());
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
