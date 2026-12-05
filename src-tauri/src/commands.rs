use serde::{Deserialize, Serialize};
use tauri::State;
use vault_core::{
    Actor, ActorKind, EditorSave, Envelope, NoteDraft, RevHash, TYPE_FOLDERS, Vault, VaultError,
    VaultPath,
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

#[derive(Debug, Serialize)]
pub struct Folder {
    folder: &'static str,
    #[serde(rename = "type")]
    note_type: &'static str,
}

// A note split for the editor; joining the three parts gives the file back (docs/03 §3).
#[derive(Debug, Deserialize, Serialize)]
pub struct NoteParts {
    frontmatter: String,
    body: String,
    review: String,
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
        Ok(Self {
            frontmatter: envelope.frontmatter.unwrap_or_default().to_owned(),
            body: envelope.body.to_owned(),
            review: envelope.review.unwrap_or_default().to_owned(),
        })
    }

    fn text_with_body(&self, body: &str) -> String {
        [self.frontmatter.as_str(), body, self.review.as_str()].concat()
    }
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
pub fn note_folders() -> Vec<Folder> {
    TYPE_FOLDERS
        .iter()
        .map(|&(note_type, folder)| Folder { folder, note_type })
        .collect()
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

// Saves a new body over the loaded note, merging writes made since it loaded.
#[tauri::command]
pub async fn save_note(
    state: State<'_, AppState>,
    path: String,
    base: NoteParts,
    body: String,
) -> CommandResult<SaveResult> {
    let path = note_path(&path)?;
    let device_id = state.device_id.clone();
    let base_text = base.text_with_body(&base.body);
    let edited = base.text_with_body(&body);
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
    let hits = state
        .vault
        .run(move |vault| vault.search(&query, SEARCH_LIMIT))
        .await??;
    Ok(hits
        .into_iter()
        .map(|hit| SearchResult {
            path: hit.path,
            title: hit.title,
            snippet: hit.snippet,
        })
        .collect())
}

// Creates an untitled note of `note_type` in its folder and returns it.
#[tauri::command]
pub async fn create_note(
    state: State<'_, AppState>,
    note_type: String,
) -> CommandResult<NoteEntry> {
    let folder = TYPE_FOLDERS
        .iter()
        .find(|(known, _)| *known == note_type)
        .map(|&(_, folder)| folder)
        .ok_or_else(|| CommandError {
            code: "PATH_INVALID",
            message: format!("{note_type} is not a note type."),
        })?;
    let draft = NoteDraft {
        title: NEW_PAGE_TITLE.to_owned(),
        note_type,
        body: String::new(),
        tags: Vec::new(),
    };
    let (path, _) = state
        .vault
        .run(move |vault| vault.create_titled_note(folder, &draft, &human()))
        .await??;
    Ok(NoteEntry {
        path: path.as_str().to_owned(),
        title: NEW_PAGE_TITLE.to_owned(),
    })
}
