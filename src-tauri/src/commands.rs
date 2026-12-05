use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tauri::State;
use vault_core::{
    Actor, ActorKind, EditorSave, Envelope, NoteDraft, RevHash, Vault, VaultError, VaultPath,
    YamlValue, edit_frontmatter,
};

use crate::AppState;
use crate::vault_service::VaultGone;

const SEARCH_LIMIT: usize = 50;
const NEW_PAGE_TITLE: &str = "Untitled";

// Errors as the webview sees them: a stable code plus a readable message.
#[derive(Debug, Serialize)]
pub struct CommandError {
    code: &'static str,
    message: String,
}

impl From<VaultError> for CommandError {
    fn from(error: VaultError) -> Self {
        Self {
            code: error.code(),
            message: error.to_string(),
        }
    }
}

impl From<VaultGone> for CommandError {
    fn from(_: VaultGone) -> Self {
        Self {
            code: "INTERNAL",
            message: "The vault is closed. Restart CortexMD.".to_owned(),
        }
    }
}

type CommandResult<T> = Result<T, CommandError>;

#[derive(Debug, Serialize)]
pub struct NoteEntry {
    path: String,
    title: String,
}

// A note split for the editor; joining the three parts gives the file back (docs/03 §3).
// `properties` is the parsed frontmatter, or `null` when it is not a YAML mapping.
#[derive(Debug, Deserialize, Serialize)]
pub struct NoteParts {
    frontmatter: String,
    body: String,
    review: String,
    #[serde(default, skip_deserializing)]
    properties: Option<JsonValue>,
}

impl NoteParts {
    fn from_bytes(path: &VaultPath, bytes: Vec<u8>) -> CommandResult<Self> {
        let text = String::from_utf8(bytes).map_err(|_| CommandError {
            code: "NOT_TEXT",
            message: format!(
                "{} is not UTF-8 text and cannot be edited here.",
                path.as_str()
            ),
        })?;
        let envelope = Envelope::split(&text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        Ok(Self {
            frontmatter: frontmatter.to_owned(),
            body: envelope.body.to_owned(),
            review: envelope.review.unwrap_or_default().to_owned(),
            properties: if looks_like_frontmatter(envelope.body) && frontmatter.is_empty() {
                None
            } else {
                properties(frontmatter)
            },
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

// A body opening with a fence that `split` did not take as frontmatter (a leading BOM or no
// closing fence). Adding properties would put a second block above it, so the bar stays read-only.
fn looks_like_frontmatter(body: &str) -> bool {
    let first_line = body.trim_start_matches('\u{feff}').lines().next();
    first_line.is_some_and(|line| line.trim_end() == "---")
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

fn human() -> Actor {
    Actor::new("local", ActorKind::Human)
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
    Ok(notes
        .into_iter()
        .map(|(path, title)| NoteEntry { path, title })
        .collect())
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

// Applies property edits to a frontmatter block; `null` removes a key. Touches no file.
#[tauri::command]
pub fn set_properties(
    frontmatter: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<EditedFrontmatter> {
    let mut yaml_edits = Vec::with_capacity(edits.len());
    for (key, value) in &edits {
        let value = match value {
            JsonValue::Null => None,
            value => Some(
                serde_json::from_value::<YamlValue>(value.clone())
                    .map_err(|_| VaultError::FrontmatterInvalid)?,
            ),
        };
        yaml_edits.push((key.as_str(), value));
    }
    let frontmatter = edit_frontmatter(&frontmatter, &yaml_edits)?;
    Ok(EditedFrontmatter {
        properties: properties(&frontmatter),
        frontmatter,
    })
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
    RevHash::parse(version).ok_or_else(|| CommandError {
        code: "PATH_INVALID",
        message: "That version id is not valid.".to_owned(),
    })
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
    Ok(hunks
        .into_iter()
        .map(|hunk| {
            hunk.into_iter()
                .map(|line| DiffLineView {
                    kind: line.kind.as_str(),
                    text: line.text,
                })
                .collect()
        })
        .collect())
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

// Creates an untitled note at the top of the vault and returns it.
#[tauri::command]
pub async fn create_note(state: State<'_, AppState>) -> CommandResult<NoteEntry> {
    let draft = NoteDraft {
        title: NEW_PAGE_TITLE.to_owned(),
        note_type: None,
        body: String::new(),
        tags: Vec::new(),
    };
    let (path, _) = state
        .vault
        .run(move |vault| vault.create_titled_note("", &draft, &human()))
        .await??;
    Ok(NoteEntry {
        path: path.as_str().to_owned(),
        title: NEW_PAGE_TITLE.to_owned(),
    })
}

// Creates a sub-page of `parent` titled `title` ("Untitled" when blank) and returns it.
#[tauri::command]
pub async fn create_sub_page(
    state: State<'_, AppState>,
    parent: String,
    title: String,
) -> CommandResult<NoteEntry> {
    let parent = note_path(&parent)?;
    let title = match title.trim() {
        "" => NEW_PAGE_TITLE.to_owned(),
        text => text.to_owned(),
    };
    let (path, _) = {
        let title = title.clone();
        state
            .vault
            .run(move |vault| vault.create_sub_page(&parent, &title, &human()))
            .await??
    };
    Ok(NoteEntry {
        path: path.as_str().to_owned(),
        title,
    })
}

// Where an embed's file is on disk, for the webview's asset URL.
#[derive(Debug, Serialize)]
pub struct AttachmentInfo {
    path: String,
    size: u64,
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
        _ => CommandError {
            code: "IO",
            message: format!("Couldn’t read {src}: {error}"),
        },
    }
}

#[tauri::command]
pub async fn attachment_info(
    state: State<'_, AppState>,
    src: String,
) -> CommandResult<AttachmentInfo> {
    let file = attachment_file(&state.attachments, &src)?;
    let metadata = fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
    Ok(AttachmentInfo {
        path: file.to_string_lossy().into_owned(),
        size: metadata.len(),
    })
}

// Hands an embedded file to the system's default app, only on the user's click (docs/03 §4).
#[tauri::command]
pub async fn open_attachment(state: State<'_, AppState>, src: String) -> CommandResult<()> {
    let file = attachment_file(&state.attachments, &src)?;
    fs::metadata(&file).map_err(|error| missing_file(&src, error))?;
    tauri_plugin_opener::open_path(&file, None::<&str>).map_err(|error| CommandError {
        code: "IO",
        message: format!("Couldn’t open {src}: {error}"),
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
