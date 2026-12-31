// How the bridge calls app-core: on its runtime, with the platform's secret stores, reading
// the JSON answers app-core gives a window into typed values, and its errors into words.

use std::future::Future;
use std::path::Path;

use app_core::sides::Side;
use app_core::{CommandError, Platform, Stores};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::app::BridgeError;
use crate::api::page::NoteBase;
use crate::api::settings::LeftEdits;
use crate::api::spaces::DiffLine;
use crate::runtime::runtime;

#[derive(Deserialize)]
pub(crate) struct ListedNote {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub agent_threads: u32,
    #[serde(default)]
    pub conflict: Option<ListedConflict>,
}

#[derive(Deserialize)]
pub(crate) struct ListedConflict {
    pub original: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ServerActive {
    pub active: bool,
}

#[derive(Deserialize)]
pub(crate) struct NoteBody {
    pub frontmatter: String,
    pub body: String,
    pub review: String,
    pub rev: String,
    pub properties: Option<serde_json::Value>,
}

// The parts a later save starts from.
pub(crate) fn base_of(note: NoteBody) -> NoteBase {
    NoteBase {
        frontmatter: note.frontmatter,
        body: note.body,
        review: note.review,
        rev: note.rev,
        properties: note.properties.as_ref().map(ToString::to_string),
    }
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum NoteSaved {
    Saved { note: NoteBody, merged: bool },
    Conflict { note: NoteBody, copy: String },
    Deleted { copy: String },
}

#[derive(Deserialize)]
pub(crate) struct AttachmentInfo {
    pub path: String,
    pub size: u64,
    pub media: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub(crate) struct Created {
    pub path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Binned {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub sub_pages: u32,
    pub binned_at: i64,
}

#[derive(Deserialize)]
pub(crate) struct Found {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Deserialize)]
pub(crate) struct Moves {
    pub moves: Vec<Move>,
    pub notice: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Move {
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
pub(crate) struct History {
    pub entries: Vec<Version>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    pub hash: String,
    pub replaced_at: i64,
    pub actor: String,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum VaultOpen {
    Open {
        root: String,
        #[serde(rename = "readOnly")]
        read_only: bool,
    },
    Failed {},
}

#[derive(Deserialize)]
pub(crate) struct PageInfo {
    pub modified: i64,
    pub words: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Server {
    pub left_edits: Option<LeftEdits>,
    pub enabled: bool,
    pub url: Option<String>,
    pub user: Option<String>,
    pub device_id: Option<String>,
    pub active: bool,
    pub signed_in: bool,
    pub token_saved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Me {
    pub name: String,
    pub email: String,
    pub admin: bool,
    pub guest: bool,
    #[serde(default)]
    pub can_email: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Device {
    pub device_id: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub current: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Token {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Deserialize)]
pub(crate) struct MadeToken {
    pub id: String,
    pub name: String,
    pub token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListedEvent {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub date: String,
    pub end: String,
    pub time: Option<String>,
    pub end_time: Option<String>,
    pub calendar: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ListedCalendar {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub side: String,
    pub shared: bool,
    pub level: String,
}

#[derive(Deserialize)]
pub(crate) struct ListedTask {
    pub path: String,
    pub title: String,
    pub rev: String,
    pub line: u32,
    pub text: String,
    pub date: String,
    pub done: bool,
}

#[derive(Deserialize)]
pub(crate) struct ListedRange {
    pub events: Vec<ListedEvent>,
    pub tasks: Vec<ListedTask>,
    pub overdue: Vec<ListedTask>,
}

#[derive(Deserialize)]
pub(crate) struct ListedShare {
    pub user: String,
    pub name: String,
    pub email: String,
    pub level: String,
    #[serde(default)]
    pub guest: bool,
}

#[derive(Deserialize)]
pub(crate) struct ListedVia {
    pub path: String,
    pub title: String,
}

#[derive(Deserialize)]
pub(crate) struct ListedInherited {
    pub user: String,
    pub name: String,
    pub level: String,
    pub via: ListedVia,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListedShares {
    pub page_id: Option<String>,
    pub direct: Vec<ListedShare>,
    pub inherited: Vec<ListedInherited>,
}

#[derive(Deserialize)]
pub(crate) struct ListedInvite {
    pub link: String,
    pub emailed: bool,
}

#[derive(Deserialize)]
pub(crate) struct ListedImpact {
    pub losing: Vec<String>,
    pub gaining: Vec<String>,
    pub links: u32,
}

#[derive(Deserialize)]
pub(crate) struct ListedPeer {
    pub name: String,
    pub email: String,
    pub user: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ListedPeers {
    pub peers: Vec<ListedPeer>,
}

#[derive(Deserialize)]
pub(crate) struct ListedPerson {
    pub user: String,
    pub name: String,
    pub email: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListedLink {
    pub id: String,
    pub level: String,
    pub slug: String,
    pub name: Option<String>,
    pub scope: String,
    pub show_preview: bool,
    pub password: bool,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub active: bool,
    pub via: Option<ListedVia>,
    #[serde(default)]
    pub copyable: bool,
}

#[derive(Deserialize)]
pub(crate) struct ListedLinks {
    pub available: bool,
    pub links: Vec<ListedLink>,
}

#[derive(Deserialize)]
pub(crate) struct SharedBadge {
    pub path: String,
    pub people: u32,
    pub links: u32,
}

#[derive(Deserialize)]
pub(crate) struct ListedMember {
    pub user: String,
    pub name: String,
    pub email: String,
    pub role: String,
    #[serde(default)]
    pub guest: bool,
}

#[derive(Deserialize)]
pub(crate) struct ListedChange {
    pub commit: String,
    pub at: i64,
    pub path: String,
    pub user: String,
    #[serde(default)]
    pub name: String,
    pub actor: String,
}

#[derive(Deserialize)]
pub(crate) struct ListedDiffLine {
    pub kind: String,
    pub text: String,
}

#[derive(Deserialize)]
pub(crate) struct ListedDiff {
    pub before: Option<String>,
    pub after: Option<String>,
    pub hunks: Vec<Vec<ListedDiffLine>>,
}

pub(crate) fn diff_lines(hunks: Vec<Vec<ListedDiffLine>>) -> Vec<Vec<DiffLine>> {
    let shown = |line: ListedDiffLine| DiffLine {
        kind: line.kind,
        text: line.text,
    };
    hunks
        .into_iter()
        .map(|hunk| hunk.into_iter().map(shown).collect())
        .collect()
}

// An input refused before reaching app-core, in words for the user.
pub(crate) fn invalid(message: &str) -> BridgeError {
    BridgeError {
        code: "PATH_INVALID".to_owned(),
        message: message.to_owned(),
    }
}

#[derive(Deserialize)]
struct CodedError {
    code: String,
    message: Option<String>,
}

impl BridgeError {
    pub(crate) fn internal(error: impl std::fmt::Display) -> Self {
        eprintln!("A bridge call failed: {error}");
        Self {
            code: "INTERNAL".to_owned(),
            message: coded_words("INTERNAL").to_owned(),
        }
    }
}

impl From<CommandError> for BridgeError {
    fn from(error: CommandError) -> Self {
        let Ok(CodedError { code, message }) =
            serde_json::to_value(&error).and_then(serde_json::from_value)
        else {
            return Self::internal(format!("{error:?}"));
        };
        let message = message.unwrap_or_else(|| coded_words(&code).to_owned());
        Self { code, message }
    }
}

// Words for the codes app-core sends without a message of its own.
pub(crate) fn coded_words(code: &str) -> &'static str {
    match code {
        "NO_VAULT" => "No notes folder is open.",
        "NOT_FOUND" => "That page isn’t there any more.",
        "READ_ONLY" => "These notes are read-only, so nothing was changed.",
        "PATH_INVALID" => "That name can’t be used for a page.",
        "IN_APP_FOLDER" => {
            "That’s CortexMD’s own data folder. Choose the notes folder that holds it."
        }
        "TOO_BROAD" => {
            "Choose a folder inside your home folder, not the whole drive or home folder."
        }
        "BUSY" => "A notes folder is already opening. Wait for it, then try again.",
        _ => "Something went wrong. Try again.",
    }
}

// A command's typed answer, read from the JSON app-core gives the window.
pub(crate) fn typed<T: DeserializeOwned>(value: impl serde::Serialize) -> Result<T, BridgeError> {
    serde_json::to_value(value)
        .and_then(serde_json::from_value)
        .map_err(BridgeError::internal)
}

// Runs `work` on the bridge's tokio runtime, where app-core's timers and blocking calls live.
pub(crate) async fn on_runtime<T: Send + 'static>(
    work: impl Future<Output = Result<T, BridgeError>> + Send + 'static,
) -> Result<T, BridgeError> {
    runtime().spawn(work).await.map_err(BridgeError::internal)?
}

// The side a command names (`local`, `server`, `space:<slug>`, `shared:<root-slug>`).
pub(crate) fn side_named(id: &str) -> Result<Side, BridgeError> {
    serde_json::from_value(serde_json::Value::String(id.to_owned())).map_err(|_| BridgeError {
        code: "PATH_INVALID".to_owned(),
        message: coded_words("PATH_INVALID").to_owned(),
    })
}

// The OS credential store on desktop and the Keychain on iOS; files in `data_dir` when
// `isolated`, so tests and benches never touch the user's keyring.
#[cfg(not(target_os = "android"))]
pub(crate) fn stores(data_dir: &Path, isolated: bool) -> (Platform, Stores) {
    use std::sync::Arc;

    use app_core::public_links::KeyringAddresses;
    use app_core::secret_store::Keyring;

    let platform = if cfg!(target_os = "ios") {
        Platform::Mobile
    } else {
        Platform::Desktop
    };
    if isolated {
        return (platform, Stores::in_files(data_dir));
    }
    let stores = Stores {
        device_token: Arc::new(Keyring::DEVICE),
        github_token: Arc::new(Keyring::GITHUB),
        github_admin_token: Arc::new(Keyring::GITHUB_ADMIN),
        link_addresses: Arc::new(KeyringAddresses),
        #[cfg(not(target_os = "ios"))]
        agent_token: Arc::new(Keyring::AGENT),
    };
    (platform, stores)
}

// Files in the app's private data folder until the Android Keystore holds them.
#[cfg(target_os = "android")]
pub(crate) fn stores(data_dir: &Path, _isolated: bool) -> (Platform, Stores) {
    (Platform::Mobile, Stores::in_files(data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The app calls a vault a notes folder.
    #[test]
    fn words_for_codes_never_say_vault() {
        for code in ["NO_VAULT", "READ_ONLY", "IN_APP_FOLDER", "BUSY"] {
            let words = coded_words(code);
            assert_ne!(words, coded_words("INTERNAL"), "{code}");
            assert!(!words.to_lowercase().contains("vault"), "{words}");
        }
    }
}
