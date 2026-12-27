// The server the Server side belongs to (docs/02 §1, §4): its address, signing this device
// in with a password and keeping its device token, the user's vault there, and whether the
// server answers. Sync itself is in `sync_runner`. Passwords go only to the server.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cortex_sync_client::{HttpTransport, install_tls, is_private_tunnel};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;
use vault_core::{RemoteError, SyncTransport};

use crate::account_commands::segment;
use crate::secret_store::{self, SecretStore};
use crate::server_api::ServerApi;
use crate::server_copies::{copies_aside, take_back, user_folder};
use crate::vault_place::write_data;

pub(crate) const SETTINGS_FILE: &str = "server.json";
// Sign-in and status checks give up after this; a server that slow counts as offline.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const TOKEN_PREFIX: &str = "cxd_";

pub const NOT_HTTPS: &str = "Use an https:// address. Plain http:// works only for a private tunnel address, such as Tailscale’s 100.x.y.z.";
const NOT_AN_ADDRESS: &str =
    "That isn’t a server address. It looks like https://notes.example.com.";

// Kept on the device, in the app's data folder; the token is in the credential store (a
// file on mobile, `secret_store`).
// `user` and `device_id` are set once signed in, `vault_id` (the user's own vault there)
// once sync first asks for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSettings {
    pub enabled: bool,
    pub url: Option<String>,
    pub user: Option<String>,
    pub device_id: Option<String>,
    #[serde(default)]
    pub vault_id: Option<String>,
}

impl ServerSettings {
    // The saved settings; none (no server) if none were saved or the file is unreadable.
    pub fn load(data_dir: &Path) -> Self {
        let text = match std::fs::read_to_string(data_dir.join(SETTINGS_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                eprintln!("Couldn't read the server settings, so no server is set: {error}");
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            eprintln!("The server settings are damaged, so no server is set.");
            Self::default()
        })
    }

    fn save(&self, data_dir: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        write_data(data_dir, SETTINGS_FILE, &text)
    }

    fn paired(&self) -> bool {
        self.url.is_some() && self.device_id.is_some()
    }

    // Where the signed-in user's copy is kept; None while the server is off or signed out.
    pub fn copy_folder(&self, data_dir: &Path) -> Option<PathBuf> {
        if !self.enabled || !self.paired() {
            return None;
        }
        let (url, user) = (self.url.as_deref()?, self.user.as_deref()?);
        Some(user_folder(data_dir, url, user))
    }
}

// The address as typed, checked and tidied: https, or http to a private tunnel address
// (docs/02 §1, Transport); no user, query or fragment; no trailing slash.
pub fn checked_url(input: &str) -> Result<String, &'static str> {
    let url = Url::parse(input.trim()).map_err(|_| NOT_AN_ADDRESS)?;
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    let host = url.host().ok_or(NOT_AN_ADDRESS)?;
    match url.scheme() {
        "https" => {}
        "http" if is_private_tunnel(&host) => {}
        "http" => return Err(NOT_HTTPS),
        _ => return Err(NOT_AN_ADDRESS),
    }
    if !plain {
        return Err(NOT_AN_ADDRESS);
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

// Whether the server answers this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    Online,
    // Nothing answered in time: no network, or the server or its tunnel is down.
    Offline,
    // It answered but refused the device token: revoked, so signing in again is needed.
    Refused,
}

// What signing in failed on; its caller words it for the user.
#[derive(Debug, PartialEq, Eq)]
pub enum SignInError {
    Unreachable,
    // A wrong email or password, or a used or expired link.
    Refused,
    TooManyTries,
    // The server refused in words for people, such as a password too easy to guess.
    Rejected(String),
    // The user's copy on this device couldn't be reached or moved, as while another app holds it.
    CopyInUse,
    // The server answered in a way this build doesn't understand.
    Unexpected(String),
}

// How this device signs in. Not `Debug`, so a password can't end up in a log line.
pub enum Credentials {
    Login {
        email: String,
        password: String,
    },
    // The server's first admin, while it has no users.
    Setup {
        name: String,
        email: String,
        password: String,
    },
    // An invite or password-reset code, and the password it sets.
    Join {
        code: String,
        password: String,
    },
    // A code from another of the user's signed-in devices; the password stays as it is.
    Device {
        code: String,
    },
}

impl Credentials {
    fn route(&self) -> &'static str {
        match self {
            Self::Login { .. } => "/api/v1/login",
            Self::Setup { .. } => "/api/v1/setup",
            Self::Join { .. } => "/api/v1/join",
            Self::Device { .. } => "/api/v1/device-codes/redeem",
        }
    }

    fn body(&self, device_name: &str) -> serde_json::Value {
        match self {
            Self::Login { email, password } => serde_json::json!({
                "email": email, "password": password, "deviceName": device_name,
            }),
            Self::Setup {
                name,
                email,
                password,
            } => serde_json::json!({
                "name": name, "email": email, "password": password, "deviceName": device_name,
            }),
            Self::Join { code, password } => serde_json::json!({
                "code": code, "password": password, "deviceName": device_name,
            }),
            Self::Device { code } => serde_json::json!({
                "code": code, "deviceName": device_name,
            }),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetupStatus {
    needs_admin: bool,
}

// A refusal's words, when the server gave some.
#[derive(Deserialize)]
struct Refusal {
    message: Option<String>,
}

// A device token and who it acts for, from signing in.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Paired {
    pub user: String,
    pub device_id: String,
    pub token: String,
}

// What a sync round needs: the server, the device token, who it acts for, and the user's
// own vault there.
#[derive(Clone, Debug)]
pub struct SyncTarget {
    pub url: String,
    pub token: String,
    pub user: String,
    pub vault_id: String,
}

#[derive(Deserialize)]
struct VaultList {
    vaults: Vec<VaultEntry>,
}

// `kind` is `personal` or `space` from servers with spaces; older ones list only the user's
// own vault, as its owner.
#[derive(Deserialize)]
struct VaultEntry {
    vault_id: String,
    role: String,
    kind: Option<String>,
}

impl VaultEntry {
    fn is_personal(&self) -> bool {
        is_personal(self.kind.as_deref(), &self.role)
    }
}

// Whether a listed vault is the user's own, by its `kind` and the user's `role` in it.
pub fn is_personal(kind: Option<&str>, role: &str) -> bool {
    match kind {
        Some(kind) => kind == "personal",
        None => role == "owner",
    }
}

pub struct ServerClient {
    http: reqwest::Client,
    // For the event stream, which stays open: a connect timeout only.
    stream: reqwest::Client,
}

impl ServerClient {
    pub fn new() -> Self {
        install_tls();
        let built = "the HTTP client's TLS setup is built in";
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect(built);
        let stream = reqwest::Client::builder()
            .connect_timeout(REQUEST_TIMEOUT)
            .build()
            .expect(built);
        Self { http, stream }
    }

    // Whether the server at `url` still needs its first admin (`GET /api/v1/setup`).
    pub async fn needs_admin(&self, url: &str) -> Result<bool, SignInError> {
        let response = self
            .http
            .get(format!("{url}/api/v1/setup"))
            .send()
            .await
            .map_err(unreachable)?;
        let response = answered(response).await?;
        let status: SetupStatus = response
            .json()
            .await
            .map_err(|error| SignInError::Unexpected(error.to_string()))?;
        Ok(status.needs_admin)
    }

    // Signs in with `credentials` for a device token (docs/02 §1, Device Tokens).
    pub async fn sign_in(
        &self,
        url: &str,
        credentials: &Credentials,
        device_name: &str,
    ) -> Result<Paired, SignInError> {
        let response = self
            .http
            .post(format!("{url}{}", credentials.route()))
            .json(&credentials.body(device_name))
            .send()
            .await
            .map_err(unreachable)?;
        let paired: Paired = answered(response)
            .await?
            .json()
            .await
            .map_err(|error| SignInError::Unexpected(error.to_string()))?;
        if !paired.token.starts_with(TOKEN_PREFIX) {
            return Err(SignInError::Unexpected("not a device token".to_owned()));
        }
        Ok(paired)
    }

    // Asks the server for this device's vaults, the lightest route a device token opens.
    pub async fn reach(&self, url: &str, token: &str) -> Reach {
        match self.vaults(url, token).await {
            Ok(_) => Reach::Online,
            Err(reach) => reach,
        }
    }

    // The id of the user's own vault on the server, which the Server side syncs with.
    pub async fn owner_vault(&self, url: &str, token: &str) -> Result<String, Reach> {
        self.personal_vault(url, token).await?.ok_or_else(|| {
            eprintln!("The server has no vault of this user's own to sync with.");
            Reach::Offline
        })
    }

    // As `owner_vault`; None for a guest, who has none.
    async fn personal_vault(&self, url: &str, token: &str) -> Result<Option<String>, Reach> {
        let list: VaultList = self
            .vaults(url, token)
            .await?
            .json()
            .await
            .map_err(|error| {
                eprintln!("The server's vault list didn't read: {error}");
                Reach::Offline
            })?;
        // A space the user owns is listed as theirs too, so its kind decides.
        let owned = list.vaults.into_iter().find(VaultEntry::is_personal);
        Ok(owned.map(|vault| vault.vault_id))
    }

    // `GET /api/v1/vaults`: the answer, or how far the server got.
    async fn vaults(&self, url: &str, token: &str) -> Result<reqwest::Response, Reach> {
        let sent = self
            .http
            .get(format!("{url}/api/v1/vaults"))
            .bearer_auth(token)
            .send()
            .await;
        match sent {
            Ok(response) if response.status().is_success() => Ok(response),
            Ok(response) if response.status() == StatusCode::UNAUTHORIZED => Err(Reach::Refused),
            Ok(response) => {
                eprintln!("The server answered {}", response.status());
                Err(Reach::Offline)
            }
            Err(_) => Err(Reach::Offline),
        }
    }

    // Opens `GET /api/v1/events`, the device token's event stream (docs/02 §1).
    pub async fn events(&self, url: &str, token: &str) -> Result<reqwest::Response, Reach> {
        let sent = self
            .stream
            .get(format!("{url}/api/v1/events"))
            .bearer_auth(token)
            .send()
            .await;
        match sent {
            Ok(response) if response.status().is_success() => Ok(response),
            Ok(response) if response.status() == StatusCode::UNAUTHORIZED => Err(Reach::Refused),
            Ok(_) | Err(_) => Err(Reach::Offline),
        }
    }
}

fn unreachable(error: reqwest::Error) -> SignInError {
    eprintln!("Couldn't reach the server to sign in: {error}");
    SignInError::Unreachable
}

fn copy_in_use(error: io::Error) -> SignInError {
    eprintln!("Couldn't give the user their copy of the server back: {error}");
    SignInError::CopyInUse
}

// A sign-in answer when it succeeded, else why not.
async fn answered(response: reqwest::Response) -> Result<reqwest::Response, SignInError> {
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::UNAUTHORIZED => Err(SignInError::Refused),
        StatusCode::TOO_MANY_REQUESTS => Err(SignInError::TooManyTries),
        status if status.is_client_error() => {
            let refusal = response.json::<Refusal>().await.ok();
            match refusal.and_then(|refusal| refusal.message) {
                Some(message) => Err(SignInError::Rejected(message)),
                None => Err(SignInError::Unexpected(status.to_string())),
            }
        }
        status => Err(SignInError::Unexpected(status.to_string())),
    }
}

// The device token in use, and whether it outlives this session.
#[derive(Clone, Debug, Default)]
struct DeviceToken {
    value: Option<String>,
    saved: bool,
}

// The server settings and device token, changed one at a time.
pub struct ServerLink {
    data_dir: PathBuf,
    store: Arc<dyn SecretStore>,
    client: ServerClient,
    // The account routes: devices, agent tokens, people and Peers.
    api: ServerApi,
    state: Mutex<(ServerSettings, DeviceToken)>,
}

impl ServerLink {
    pub fn new(data_dir: PathBuf, store: Arc<dyn SecretStore>) -> Self {
        let settings = ServerSettings::load(&data_dir);
        Self {
            data_dir,
            store,
            client: ServerClient::new(),
            api: ServerApi::new(),
            state: Mutex::new((settings, DeviceToken::default())),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn api(&self) -> &ServerApi {
        &self.api
    }

    // Reads the kept device token; the store may wait on the OS, so this runs off the async
    // runtime. Without a store the device must sign in again each session.
    pub async fn load_token(&self) {
        let mut state = self.state.lock().await;
        let store = Arc::clone(&self.store);
        let loaded = tokio::task::spawn_blocking(move || store.load()).await;
        state.1 = match loaded {
            Ok(Ok(Some(value))) if value.starts_with(TOKEN_PREFIX) => DeviceToken {
                value: Some(value),
                saved: true,
            },
            Ok(Ok(_)) => DeviceToken::default(),
            Ok(Err(error)) => {
                eprintln!("The credential store is unavailable, so sign in again: {error}");
                DeviceToken::default()
            }
            Err(error) => {
                eprintln!("Couldn't read the device token: {error}");
                DeviceToken::default()
            }
        };
    }

    pub async fn settings(&self) -> ServerSettings {
        self.state.lock().await.0.clone()
    }

    // Whether the device token is kept between sessions.
    pub async fn token_saved(&self) -> bool {
        self.state.lock().await.1.saved
    }

    // Whether this device is signed in now: it has a device and its token. Without a
    // credential store the token goes with the session, so the next one must sign in again.
    pub async fn signed_in(&self) -> bool {
        let state = self.state.lock().await;
        state.0.paired() && state.1.value.is_some()
    }

    // Turns the server on or off at `url`. A new address drops the sign-in and forgets its
    // kept token, which belong to the old server; its copy stays in its own folder.
    pub async fn set(&self, enabled: bool, url: Option<String>) -> io::Result<ServerSettings> {
        let mut state = self.state.lock().await;
        let mut settings = state.0.clone();
        let new_address = settings.url != url;
        if new_address {
            settings.user = None;
            settings.device_id = None;
            settings.vault_id = None;
        }
        settings.enabled = enabled;
        settings.url = url;
        settings.save(&self.data_dir)?;
        state.0 = settings.clone();
        if new_address {
            state.1 = DeviceToken::default();
            self.clear_kept_token().await;
        }
        Ok(settings)
    }

    // Whether the server at `url` (checked) still needs its first admin.
    pub async fn needs_admin(&self, url: &str) -> Result<bool, SignInError> {
        self.client.needs_admin(url).await
    }

    // Signs in at `url` (checked) with `credentials`, changing nothing here until
    // `keep_sign_in` or `drop_sign_in` takes the answer.
    pub async fn pair(
        &self,
        url: &str,
        credentials: &Credentials,
        device_name: &str,
    ) -> Result<Paired, SignInError> {
        self.client.sign_in(url, credentials, device_name).await
    }

    // Signs a device just paired at `url` out there again, as the user went back; a failure
    // is only logged, leaving it among that user's devices.
    pub async fn drop_sign_in(&self, url: &str, paired: Paired) {
        let path = format!("/api/v1/devices/{}", segment(&paired.device_id));
        let session = Session {
            url: url.to_owned(),
            user: paired.user,
            token: paired.token,
        };
        if let Err(error) = self.api.delete(&session, &path).await {
            eprintln!("Couldn't sign the device out again: {error:?}");
        }
    }

    #[cfg(test)]
    pub async fn connect(
        &self,
        url: &str,
        credentials: &Credentials,
        device_name: &str,
    ) -> Result<ServerSettings, SignInError> {
        let paired = self.pair(url, credentials, device_name).await?;
        self.keep_sign_in(url, paired).await
    }

    // Makes `paired` this device's sign-in; the server at `url` becomes the one set, on. The
    // token is kept in the credential store, or for this session only when there is none or it
    // refuses it; then the earlier kept token is forgotten too. A failed try leaves the
    // settings and any earlier sign-in as they were.
    pub async fn keep_sign_in(
        &self,
        url: &str,
        paired: Paired,
    ) -> Result<ServerSettings, SignInError> {
        let mut state = self.state.lock().await;
        // Before the sign-in is kept: after it, a fresh copy would take that one's place.
        self.take_back_copy(url, &paired).await?;
        let store = Arc::clone(&self.store);
        let token = paired.token.clone();
        let saved =
            tokio::task::spawn_blocking(move || secret_store::replace(store.as_ref(), &token))
                .await
                .map_err(|error| error.to_string())
                .and_then(|saved| saved)
                .unwrap_or_else(|error| {
                    eprintln!(
                        "The credential store may still hold an earlier device token: {error}"
                    );
                    false
                });
        let mut settings = state.0.clone();
        settings.enabled = true;
        settings.url = Some(url.to_owned());
        settings.user = Some(paired.user);
        settings.device_id = Some(paired.device_id);
        // Signing in may be as another user, whose vault sync asks for afresh.
        settings.vault_id = None;
        settings
            .save(&self.data_dir)
            .map_err(|error| SignInError::Unexpected(error.to_string()))?;
        state.0 = settings.clone();
        state.1 = DeviceToken {
            value: Some(paired.token),
            saved,
        };
        Ok(settings)
    }

    // Gives `paired`'s user their copy of the server at `url` if an update moved it aside and
    // they have none since. One that may be someone else's stays aside.
    async fn take_back_copy(&self, url: &str, paired: &Paired) -> Result<(), SignInError> {
        let own = user_folder(&self.data_dir, url, &paired.user);
        let aside = copies_aside(&self.data_dir, url).map_err(copy_in_use)?;
        if aside.is_empty() || own.try_exists().map_err(copy_in_use)? {
            return Ok(());
        }
        let vault_id = self.client.personal_vault(url, &paired.token).await;
        // A guest has no vault, so nothing tells which copy is theirs.
        let Some(vault_id) = vault_id.map_err(|_| SignInError::Unreachable)? else {
            return Ok(());
        };
        let (url, paired) = (url.to_owned(), paired.clone());
        tokio::task::spawn_blocking(move || {
            let manifest = HttpTransport::new(&url, &vault_id, &paired.token)
                .and_then(|server| server.manifest(0, None, &[]))
                .map_err(|error| match error {
                    RemoteError::Unreachable(_) => SignInError::Unreachable,
                    error => SignInError::Unexpected(error.to_string()),
                })?;
            take_back(&aside, &own, &paired.user, &manifest).map_err(copy_in_use)
        })
        .await
        .map_err(|error| SignInError::Unexpected(error.to_string()))?
    }

    // Whether the server answers; None while it is off or this device isn't signed in.
    pub async fn reach(&self) -> Option<Reach> {
        let (settings, token) = self.state.lock().await.clone();
        if !settings.enabled || !settings.paired() {
            return None;
        }
        let Some(token) = token.value else {
            return Some(Reach::Refused);
        };
        Some(self.client.reach(settings.url.as_deref()?, &token).await)
    }

    // What sync needs, asking the server for the user's vault and keeping it with the
    // sign-in the first time; None while the server is off or this device isn't signed in.
    pub async fn sync_target(&self) -> Result<Option<SyncTarget>, Reach> {
        let mut state = self.state.lock().await;
        let settings = &state.0;
        let (Some(url), Some(user), Some(_)) = (&settings.url, &settings.user, &settings.device_id)
        else {
            return Ok(None);
        };
        if !settings.enabled {
            return Ok(None);
        }
        let (url, user) = (url.clone(), user.clone());
        let token = state.1.value.clone().ok_or(Reach::Refused)?;
        let vault_id = match &state.0.vault_id {
            Some(vault_id) => vault_id.clone(),
            None => {
                let vault_id = self.client.owner_vault(&url, &token).await?;
                let mut settings = state.0.clone();
                settings.vault_id = Some(vault_id.clone());
                if let Err(error) = settings.save(&self.data_dir) {
                    eprintln!("Couldn't keep the server vault's id, so it is asked again: {error}");
                }
                state.0 = settings;
                vault_id
            }
        };
        Ok(Some(SyncTarget {
            url,
            token,
            user,
            vault_id,
        }))
    }

    // What sync needs for the space `vault_id`; None while the server is off or this device
    // isn't signed in.
    pub async fn space_target(&self, vault_id: &str) -> Result<Option<SyncTarget>, Reach> {
        match self.session().await {
            None => Ok(None),
            Some(Err(reach)) => Err(reach),
            Some(Ok(session)) => Ok(Some(SyncTarget {
                url: session.url,
                token: session.token,
                user: session.user,
                vault_id: vault_id.to_owned(),
            })),
        }
    }

    // Opens the server's event stream for `session`.
    pub async fn events(&self, session: &Session) -> Result<reqwest::Response, Reach> {
        self.client.events(&session.url, &session.token).await
    }

    // The server and device token for an account call; None while the server is off or
    // this device isn't signed in, `Refused` when the token didn't last the session.
    pub async fn session(&self) -> Option<Result<Session, Reach>> {
        let (settings, token) = self.state.lock().await.clone();
        if !settings.enabled || !settings.paired() {
            return None;
        }
        let (url, user) = (settings.url?, settings.user?);
        Some(
            token
                .value
                .map(|token| Session { url, user, token })
                .ok_or(Reach::Refused),
        )
    }

    // Forgets this device's sign-in with the server set now, its token too, as after it
    // revoked itself; the address stays, so signing in again needs only the password.
    pub async fn sign_out(&self) -> io::Result<ServerSettings> {
        let mut state = self.state.lock().await;
        let mut settings = state.0.clone();
        settings.user = None;
        settings.device_id = None;
        settings.vault_id = None;
        settings.save(&self.data_dir)?;
        state.0 = settings.clone();
        state.1 = DeviceToken::default();
        self.clear_kept_token().await;
        Ok(settings)
    }

    // Forgets the kept device token off the async runtime; a failure is only logged.
    async fn clear_kept_token(&self) {
        let store = Arc::clone(&self.store);
        match tokio::task::spawn_blocking(move || store.clear()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("Couldn't clear the device token: {error}"),
            Err(error) => eprintln!("Couldn't clear the device token: {error}"),
        }
    }
}

// What an account call needs: the server, who this device acts for, and its token, which
// stays in Rust.
#[derive(Clone)]
pub struct Session {
    pub url: String,
    pub user: String,
    pub token: String,
}

#[cfg(test)]
pub(crate) mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use axum::extract::connect_info::IntoMakeServiceWithConnectInfo;
    use cortex_server::config::DataDir;
    use cortex_server::domain::client_ip::TrustedProxy;
    use cortex_server::domain::directory::Directory;
    use cortex_server::domain::events::EventBus;
    use cortex_server::domain::git::Git;
    use cortex_server::domain::git_worker::WorkerSettings;
    use cortex_server::domain::link_guard::LinkGuard;
    use cortex_server::domain::links::{LinkKey, PublicLinks};
    use cortex_server::domain::passwords::Passwords;
    use cortex_server::domain::presence::SystemClock;
    use cortex_server::domain::vault_host::{VaultHost, create_vault};
    use cortex_server::http::{AppState, public_router, router};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::agent_token::tests::MemoryStore;

    #[test]
    fn only_https_or_a_private_tunnel_address_is_taken() {
        let ok = |input: &str| checked_url(input).unwrap();
        assert_eq!(
            ok("https://notes.example.com/"),
            "https://notes.example.com"
        );
        assert_eq!(
            ok(" https://example.com/cortex "),
            "https://example.com/cortex"
        );
        for private in [
            "http://100.101.102.103:8080",
            "http://10.0.0.5",
            "http://192.168.1.20",
            "http://172.16.0.1",
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://[fd7a:115c:a1e0::1]:8080",
        ] {
            assert!(checked_url(private).is_ok(), "{private}");
        }
        for public in [
            "http://notes.example.com",
            "http://8.8.8.8",
            "http://100.128.0.1",
            "http://[2001:db8::1]",
        ] {
            assert_eq!(checked_url(public), Err(NOT_HTTPS), "{public}");
        }
        for odd in [
            "notes.example.com",
            "ftp://example.com",
            "https://me:pw@example.com",
            "https://example.com/?a=1",
        ] {
            assert_eq!(checked_url(odd), Err(NOT_AN_ADDRESS), "{odd}");
        }
    }

    #[test]
    fn only_a_signed_in_user_of_a_server_that_is_on_has_a_copy_to_open() {
        let dir = Path::new("/data");
        let on = ServerSettings {
            enabled: true,
            url: Some("https://a.example.com".to_owned()),
            user: Some("alice".to_owned()),
            device_id: Some("alice-laptop".to_owned()),
            vault_id: None,
        };
        let folder = user_folder(dir, "https://a.example.com", "alice");
        assert_eq!(on.copy_folder(dir), Some(folder));
        let off = ServerSettings {
            enabled: false,
            ..on.clone()
        };
        assert_eq!(off.copy_folder(dir), None);
        let signed_out = ServerSettings {
            user: None,
            device_id: None,
            ..on
        };
        assert_eq!(signed_out.copy_folder(dir), None);
    }

    // A password the account rules take, which `Running::login` gives each user.
    pub(crate) const PASSWORD: &str = "violet kettle orbit";

    // A real cortex-server on a local port, with `alice` as admin.
    pub(crate) struct Running {
        pub(crate) url: String,
        // The public links listener, when on.
        pub(crate) public_url: Option<String>,
        pub(crate) directory: Arc<Directory>,
        pub(crate) vaults: Arc<VaultHost>,
        passwords: Arc<Passwords>,
        pub(crate) dir: tempfile::TempDir,
    }

    impl Running {
        // Gives `user` the password `PASSWORD`; returns how they sign in with it.
        pub(crate) async fn login(&self, user: &str) -> Credentials {
            let hash = self.passwords.hash(PASSWORD.to_owned()).await.unwrap();
            let found = self.directory.set_password(user, &hash).unwrap();
            Credentials::Login {
                email: found.email,
                password: PASSWORD.to_owned(),
            }
        }

        // Makes a full user named `name`, with a personal vault; returns their user name.
        pub(crate) fn add_user(&self, name: &str, email: &str) -> String {
            let data = DataDir::new(self.dir.path());
            let added = self
                .directory
                .add_person(name, email, |id| create_vault(&data, id))
                .unwrap();
            added.user.name
        }
    }

    pub(crate) async fn serve() -> Running {
        serve_with(|router| router).await
    }

    // As `serve`, its router changed by `wrap` first.
    pub(crate) async fn serve_with(wrap: impl FnOnce(axum::Router) -> axum::Router) -> Running {
        start(wrap, false).await
    }

    // As `serve`, with public links served on a second local port.
    pub(crate) async fn serve_public() -> Running {
        start(|router| router, true).await
    }

    // A local port and its address.
    async fn bind() -> (tokio::net::TcpListener, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        (listener, url)
    }

    fn serve_on(listener: tokio::net::TcpListener, app: axum::Router) {
        let app: IntoMakeServiceWithConnectInfo<_, SocketAddr> =
            app.into_make_service_with_connect_info();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    }

    async fn start(wrap: impl FnOnce(axum::Router) -> axum::Router, public: bool) -> Running {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let directory = Arc::new(Directory::open(&data.server_db()).unwrap());
        directory
            .init_admin("alice", "alice@example.com", None, |id| {
                create_vault(&data, id)
            })
            .unwrap();
        let events = EventBus::default();
        let git = Arc::new(Git::new(None, &data.known_hosts()));
        let settings = WorkerSettings {
            debounce: Duration::from_secs(3600),
            ..WorkerSettings::default()
        };
        let vaults = Arc::new(
            VaultHost::start(
                &data,
                Arc::clone(&directory),
                events.clone(),
                Arc::clone(&git),
                settings,
            )
            .await
            .unwrap(),
        );
        let mut state = AppState::new(
            Arc::clone(&directory),
            Arc::clone(&vaults),
            events,
            git,
            TrustedProxy::None,
            CancellationToken::new(),
        );
        // Debug builds hash slowly, so tests use a small cost.
        let passwords = Arc::new(Passwords::with_cost(64, 1));
        state.passwords = Arc::clone(&passwords);
        let public_url = match public {
            true => {
                // Bound first, as each link's address names it.
                let (listener, url) = bind().await;
                let webview = dir.path().join("webview");
                std::fs::create_dir_all(&webview).unwrap();
                std::fs::write(webview.join("webview.html"), "<!doctype html>").unwrap();
                state.links = Some(Arc::new(PublicLinks {
                    key: LinkKey::load_or_create(&data.link_key()).unwrap(),
                    url: url.clone(),
                    passwords: Passwords::with_cost(64, 1),
                    guard: LinkGuard::new(Arc::new(SystemClock)),
                    proxy: TrustedProxy::None,
                    webview,
                }));
                serve_on(listener, public_router(state.clone()));
                Some(url)
            }
            false => None,
        };
        let (listener, url) = bind().await;
        serve_on(listener, wrap(router(state)));
        Running {
            url,
            public_url,
            directory,
            vaults,
            passwords,
            dir,
        }
    }

    pub(crate) fn login(email: &str, password: &str) -> Credentials {
        Credentials::Login {
            email: email.to_owned(),
            password: password.to_owned(),
        }
    }

    // `routes` plus a stand-in sign-in that lets `alice` in as `alice-laptop`.
    pub(crate) fn with_stub_sign_in(routes: axum::Router) -> axum::Router {
        let grant = serde_json::json!({
            "user": "alice", "device_id": "alice-laptop", "token": "cxd_a_b",
        });
        routes.route(
            "/api/v1/login",
            axum::routing::post(move || async move { axum::Json(grant) }),
        )
    }

    // Signs `link` in at a stand-in server built with `with_stub_sign_in`.
    pub(crate) async fn stub_sign_in(link: &ServerLink, url: &str) {
        let alice = login("alice@example.com", PASSWORD);
        link.connect(url, &alice, "Laptop").await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_older_servers_owned_vault_is_the_users_own() {
        let listed = serde_json::json!({ "vaults": [
            { "vault_id": "u-bea", "role": "editor" },
            { "vault_id": "u-alice", "role": "owner" },
        ] });
        let routes = axum::Router::new().route(
            "/api/v1/vaults",
            axum::routing::get(move || async move { axum::Json(listed) }),
        );
        let (url, _) = crate::server_api::tests::serve(routes).await;
        let own = ServerClient::new().owner_vault(&url, "cxd_a_b").await;
        assert_eq!(own, Ok("u-alice".to_owned()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signing_in_keeps_the_token_and_the_server_then_answers() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        assert_eq!(link.reach().await, None);
        let alice = server.login("alice").await;
        assert_eq!(link.needs_admin(&server.url).await, Ok(false));

        assert_eq!(
            link.connect(
                &server.url,
                &login("alice@example.com", "wrong guess"),
                "Laptop"
            )
            .await,
            Err(SignInError::Refused)
        );
        let settings = link.connect(&server.url, &alice, "Laptop").await.unwrap();
        assert!(settings.enabled);
        assert_eq!(settings.user.as_deref(), Some("alice"));
        assert_eq!(settings.device_id.as_deref(), Some("alice-laptop"));
        assert!(link.token_saved().await);
        let kept = store.kept.lock().unwrap().clone().unwrap();
        assert!(kept.starts_with("cxd_"));
        assert_eq!(link.reach().await, Some(Reach::Online));

        // The next launch finds the sign-in and the token again.
        let next = ServerLink::new(dir.path().to_path_buf(), store);
        next.load_token().await;
        assert_eq!(next.settings().await, settings);
        assert_eq!(next.reach().await, Some(Reach::Online));

        // Off, the server isn't asked.
        next.set(false, Some(server.url.clone())).await.unwrap();
        assert_eq!(next.reach().await, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn joining_signs_in_at_the_server_named_and_a_failed_try_changes_nothing() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let old = Some("https://old.example.com".to_owned());
        link.set(false, old.clone()).await.unwrap();
        let join = |code: &str, password: &str| Credentials::Join {
            code: code.to_owned(),
            password: password.to_owned(),
        };

        let code = server.directory.invite("alice").unwrap().code;
        assert_eq!(
            link.connect(&server.url, &join("AAAAA-AAAAA", PASSWORD), "Laptop")
                .await,
            Err(SignInError::Refused)
        );
        // The server's words for a weak password reach the caller.
        assert_eq!(
            link.connect(&server.url, &join(&code, "short"), "Laptop")
                .await,
            Err(SignInError::Rejected(
                "Use at least 8 characters for the password.".to_owned()
            ))
        );
        assert_eq!(link.settings().await.url, old);
        assert!(link.session().await.is_none());

        let settings = link
            .connect(&server.url, &join(&code, PASSWORD), "Laptop")
            .await
            .unwrap();
        assert!(settings.enabled);
        assert_eq!(settings.url.as_deref(), Some(server.url.as_str()));
        let session = link.session().await.unwrap().unwrap();
        assert!(session.token.starts_with("cxd_"));

        // Signing out keeps the address but not the sign-in or its token.
        let out = link.sign_out().await.unwrap();
        assert_eq!((out.user, out.device_id), (None, None));
        assert_eq!(out.url.as_deref(), Some(server.url.as_str()));
        assert!(link.session().await.is_none());
        assert_eq!(*store.kept.lock().unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_device_code_signs_in_once_without_a_password() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        // The code comes from a device already signed in.
        let laptop_dir = tempfile::tempdir().unwrap();
        let laptop = ServerLink::new(
            laptop_dir.path().to_path_buf(),
            Arc::new(MemoryStore::new(true)),
        );
        let alice = server.login("alice").await;
        laptop.connect(&server.url, &alice, "Laptop").await.unwrap();
        let token = laptop.session().await.unwrap().unwrap().token;
        let session = server.directory.authenticate_device(&token);
        let session = session.unwrap().unwrap();
        let code = server.directory.device_code(&session).unwrap().code;
        let device = || Credentials::Device { code: code.clone() };

        let settings = link.connect(&server.url, &device(), "Phone").await.unwrap();
        assert_eq!(settings.user.as_deref(), Some("alice"));
        assert_eq!(settings.device_id.as_deref(), Some("alice-phone"));
        assert_eq!(link.reach().await, Some(Reach::Online));

        let other_dir = tempfile::tempdir().unwrap();
        let other = ServerLink::new(
            other_dir.path().to_path_buf(),
            Arc::new(MemoryStore::new(true)),
        );
        assert_eq!(
            other.connect(&server.url, &device(), "Tablet").await,
            Err(SignInError::Refused)
        );
        assert!(other.session().await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_credential_store_signing_in_lasts_the_session() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(false)));
        let alice = server.login("alice").await;
        link.connect(&server.url, &alice, "Laptop").await.unwrap();
        assert!(!link.token_saved().await);
        assert!(link.signed_in().await);
        assert_eq!(link.reach().await, Some(Reach::Online));

        let next = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(false)));
        next.load_token().await;
        assert!(!next.signed_in().await);
        assert_eq!(next.reach().await, Some(Reach::Refused));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_token_save_does_not_bring_back_the_old_servers_token() {
        let old_server = serve().await;
        let new_server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let alice = old_server.login("alice").await;
        link.connect(&old_server.url, &alice, "Laptop")
            .await
            .unwrap();
        assert!(store.kept.lock().unwrap().is_some());

        store.refuse_saves.store(true, Ordering::SeqCst);
        let alice = new_server.login("alice").await;
        link.connect(&new_server.url, &alice, "Laptop")
            .await
            .unwrap();
        assert!(!link.token_saved().await);
        assert_eq!(link.reach().await, Some(Reach::Online));
        assert_eq!(*store.kept.lock().unwrap(), None);

        // The next launch must sign in again, not reuse the old server's token.
        let next = ServerLink::new(dir.path().to_path_buf(), store);
        next.load_token().await;
        assert!(!next.signed_in().await);
        assert_eq!(next.reach().await, Some(Reach::Refused));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_address_clears_the_kept_device_token() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let alice = server.login("alice").await;
        link.connect(&server.url, &alice, "Laptop").await.unwrap();

        // The same address, turned off, keeps the token.
        link.set(false, Some(server.url.clone())).await.unwrap();
        assert!(store.kept.lock().unwrap().is_some());

        link.set(true, Some("https://other.example.com".to_owned()))
            .await
            .unwrap();
        assert_eq!(*store.kept.lock().unwrap(), None);
        let next = ServerLink::new(dir.path().to_path_buf(), store);
        next.load_token().await;
        assert!(!next.signed_in().await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_doesnt_answer_is_offline_and_a_new_address_signs_out() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        let alice = server.login("alice").await;
        link.connect(&server.url, &alice, "Laptop").await.unwrap();

        // A port nothing listens on.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let settings = link.set(true, Some(gone.clone())).await.unwrap();
        assert_eq!((settings.user, settings.device_id), (None, None));
        assert_eq!(link.reach().await, None);
        assert_eq!(
            link.connect(&gone, &alice, "Laptop").await,
            Err(SignInError::Unreachable)
        );
        assert_eq!(link.needs_admin(&gone).await, Err(SignInError::Unreachable));
        assert_eq!(
            ServerClient::new().reach(&gone, "cxd_x_y").await,
            Reach::Offline
        );
    }
}
