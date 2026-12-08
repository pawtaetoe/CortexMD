// How the bridge calls app-core: on its runtime, with the platform's secret stores, reading
// the JSON answers app-core gives a window into typed values, and its errors into words.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use app_core::sides::Side;
use app_core::{CommandError, Platform, Stores};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::app::BridgeError;
use crate::api::page::NoteBase;
use crate::runtime::runtime;

#[derive(Deserialize)]
pub(crate) struct ListedNote {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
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
    Open { root: String },
    Failed {},
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Server {
    pub enabled: bool,
    pub url: Option<String>,
    pub user: Option<String>,
    pub device_id: Option<String>,
    pub active: bool,
    pub token_saved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Me {
    pub name: String,
    pub email: String,
    pub admin: bool,
    pub guest: bool,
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

// Words for codes app-core leaves to the window (src/vault/vault.js has the full set).
fn coded_words(code: &str) -> &'static str {
    match code {
        "NO_VAULT" => "No vault is open.",
        "NOT_FOUND" => "That page isn’t there any more.",
        "READ_ONLY" => "This vault is read-only, so nothing was changed.",
        "PATH_INVALID" => "That name can’t be used for a page.",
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

// The OS credential store on desktop; files in `data_dir` when `isolated`, so tests and
// benches never touch the user's keyring.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn stores(data_dir: &Path, isolated: bool) -> (Platform, Stores) {
    use app_core::public_links::KeyringAddresses;
    use app_core::secret_store::Keyring;

    if isolated {
        return (Platform::Desktop, Stores::in_files(data_dir));
    }
    let stores = Stores {
        device_token: Arc::new(Keyring::DEVICE),
        github_token: Arc::new(Keyring::GITHUB),
        github_admin_token: Arc::new(Keyring::GITHUB_ADMIN),
        link_addresses: Arc::new(KeyringAddresses),
        agent_token: Arc::new(Keyring::AGENT),
    };
    (Platform::Desktop, stores)
}

// Files in the app's private data folder until the platform keystores hold them.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn stores(data_dir: &Path, _isolated: bool) -> (Platform, Stores) {
    (Platform::Mobile, Stores::in_files(data_dir))
}
