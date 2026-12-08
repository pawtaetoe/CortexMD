// How the bridge calls app-core: on its runtime, with the platform's secret stores, reading
// the JSON answers app-core gives a window into typed values, and its errors into words.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use app_core::{CommandError, Platform, Stores};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::app::BridgeError;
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
    pub body: String,
    pub properties: Option<serde_json::Value>,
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

// The OS credential store on desktop.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn stores(_data_dir: &Path) -> (Platform, Stores) {
    use app_core::public_links::KeyringAddresses;
    use app_core::secret_store::Keyring;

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
pub(crate) fn stores(data_dir: &Path) -> (Platform, Stores) {
    use app_core::public_links::FileAddresses;
    use app_core::secret_store::SecretFile;

    let stores = Stores {
        device_token: Arc::new(SecretFile::device(data_dir.to_path_buf())),
        github_token: Arc::new(SecretFile::github(data_dir.to_path_buf())),
        github_admin_token: Arc::new(SecretFile::github_admin(data_dir.to_path_buf())),
        link_addresses: Arc::new(FileAddresses {
            data_dir: data_dir.to_path_buf(),
        }),
    };
    (Platform::Mobile, stores)
}
