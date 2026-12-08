// The server the Server side belongs to (docs/02 §1, §4): its address, this device's
// pairing and device token, the user's vault there, and whether the server answers. Sync
// itself is in `sync_runner`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cortex_sync_client::{install_tls, is_private_tunnel};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;
use vault_core::RevHash;

use crate::secret_store::SecretStore;
use crate::server_api::ServerApi;
use crate::vault_place::write_data;

const SETTINGS_FILE: &str = "server.json";
// Each server's copy lives in its own folder under this one in the app's data folder.
const SERVER_VAULTS_FOLDER: &str = "server-vaults";
// Hex chars of the address's hash naming its copy's folder.
const COPY_NAME_LEN: usize = 16;
// Pairing and status checks give up after this; a server that slow counts as offline.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const TOKEN_PREFIX: &str = "cxd_";

pub const NOT_HTTPS: &str = "Use an https:// address. Plain http:// works only for a private tunnel address, such as Tailscale’s 100.x.y.z.";
const NOT_AN_ADDRESS: &str =
    "That isn’t a server address. It looks like https://notes.example.com.";

// Kept on the device, in the app's data folder; the token is in the credential store (a
// file on mobile, `secret_store`).
// `user` and `device_id` are set once paired, `vault_id` (the user's own vault there) once
// sync first asks for it.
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

// Where the copy of the server at `url` is kept, so a copy is never synced with another.
pub fn copy_folder(data_dir: &Path, url: &str) -> PathBuf {
    let hash = RevHash::of(url.as_bytes());
    data_dir
        .join(SERVER_VAULTS_FOLDER)
        .join(&hash.as_str()[..COPY_NAME_LEN])
}

// Whether the server answers this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    Online,
    // Nothing answered in time: no network, or the server or its tunnel is down.
    Offline,
    // It answered but refused the device token: revoked, so pairing again is needed.
    Refused,
}

// What pairing failed on, in words for the user.
#[derive(Debug, PartialEq, Eq)]
pub enum PairError {
    Unreachable,
    BadCode,
    TooManyTries,
    // The server answered in a way this build doesn't understand.
    Unexpected(String),
}

// A device token and who it acts for, from `/api/v1/pair`.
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
        match self.kind.as_deref() {
            Some(kind) => kind == "personal",
            None => self.role == "owner",
        }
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

    // Exchanges a one-time pairing code for a device token (docs/02 §1, Device Tokens).
    pub async fn pair(
        &self,
        url: &str,
        code: &str,
        device_name: &str,
    ) -> Result<Paired, PairError> {
        let body = serde_json::json!({ "code": code, "device_name": device_name });
        let response = self
            .http
            .post(format!("{url}/api/v1/pair"))
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                eprintln!("Couldn't reach the server to pair: {error}");
                PairError::Unreachable
            })?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::TOO_MANY_REQUESTS => return Err(PairError::TooManyTries),
            status if status.is_client_error() => return Err(PairError::BadCode),
            status => return Err(PairError::Unexpected(status.to_string())),
        }
        let paired: Paired = response
            .json()
            .await
            .map_err(|error| PairError::Unexpected(error.to_string()))?;
        if !paired.token.starts_with(TOKEN_PREFIX) {
            return Err(PairError::Unexpected("not a device token".to_owned()));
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
        owned.map(|vault| vault.vault_id).ok_or_else(|| {
            eprintln!("The server has no vault of this user's own to sync with.");
            Reach::Offline
        })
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
    // runtime. Without a store the device must pair again each session.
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
                eprintln!("The credential store is unavailable, so pair again: {error}");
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

    // Turns the server on or off at `url`. A new address drops the pairing, which belongs to
    // the old server; its copy stays in its own folder.
    pub async fn set(&self, enabled: bool, url: Option<String>) -> io::Result<ServerSettings> {
        let mut state = self.state.lock().await;
        let mut settings = state.0.clone();
        if settings.url != url {
            settings.user = None;
            settings.device_id = None;
            settings.vault_id = None;
            state.1 = DeviceToken::default();
        }
        settings.enabled = enabled;
        settings.url = url;
        settings.save(&self.data_dir)?;
        state.0 = settings.clone();
        Ok(settings)
    }

    // Pairs this device with the server set now, keeping the token in the credential store,
    // or for this session only when there is none.
    pub async fn pair(&self, code: &str, device_name: &str) -> Result<ServerSettings, PairError> {
        let url = self.state.lock().await.0.url.clone();
        self.join(&url.ok_or(PairError::Unreachable)?, code, device_name)
            .await
    }

    // Pairs this device with the server at `url` (checked), which becomes the one set, on.
    // A failed try leaves the settings and any earlier pairing as they were.
    pub async fn join(
        &self,
        url: &str,
        code: &str,
        device_name: &str,
    ) -> Result<ServerSettings, PairError> {
        let mut state = self.state.lock().await;
        let paired = self.client.pair(url, code, device_name).await?;
        let store = Arc::clone(&self.store);
        let token = paired.token.clone();
        let saved = tokio::task::spawn_blocking(move || store.save(&token))
            .await
            .map_err(|error| error.to_string())
            .and_then(|saved| saved)
            .inspect_err(|error| {
                eprintln!("Couldn't keep the device token, so it lasts this session: {error}");
            })
            .is_ok();
        let mut settings = state.0.clone();
        settings.enabled = true;
        settings.url = Some(url.to_owned());
        settings.user = Some(paired.user);
        settings.device_id = Some(paired.device_id);
        // Pairing may be as another user, whose vault sync asks for afresh.
        settings.vault_id = None;
        settings
            .save(&self.data_dir)
            .map_err(|error| PairError::Unexpected(error.to_string()))?;
        state.0 = settings.clone();
        state.1 = DeviceToken {
            value: Some(paired.token),
            saved,
        };
        Ok(settings)
    }

    // Whether the server answers; None while it is off or this device isn't paired.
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
    // pairing the first time; None while the server is off or this device isn't paired.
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
    // isn't paired.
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
    // this device isn't paired, `Refused` when the token didn't last the session.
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

    // Forgets this device's pairing with the server set now, its token too, as after it
    // revoked itself; the address stays, so pairing again is one code away.
    pub async fn sign_out(&self) -> io::Result<ServerSettings> {
        let mut state = self.state.lock().await;
        let mut settings = state.0.clone();
        settings.user = None;
        settings.device_id = None;
        settings.vault_id = None;
        settings.save(&self.data_dir)?;
        state.0 = settings.clone();
        state.1 = DeviceToken::default();
        let store = Arc::clone(&self.store);
        match tokio::task::spawn_blocking(move || store.clear()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("Couldn't clear the device token: {error}"),
            Err(error) => eprintln!("Couldn't clear the device token: {error}"),
        }
        Ok(settings)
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

    use axum::extract::connect_info::IntoMakeServiceWithConnectInfo;
    use cortex_server::config::DataDir;
    use cortex_server::domain::client_ip::TrustedProxy;
    use cortex_server::domain::directory::Directory;
    use cortex_server::domain::events::EventBus;
    use cortex_server::domain::git::Git;
    use cortex_server::domain::git_worker::WorkerSettings;
    use cortex_server::domain::link_guard::LinkGuard;
    use cortex_server::domain::links::{LinkKey, Passwords, PublicLinks};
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
    fn each_server_keeps_its_own_copy() {
        let dir = Path::new("/data");
        let one = copy_folder(dir, "https://a.example.com");
        assert_ne!(one, copy_folder(dir, "https://b.example.com"));
        assert_eq!(one, copy_folder(dir, "https://a.example.com"));
        assert!(one.starts_with("/data/server-vaults"));
    }

    // A real cortex-server on a local port, with `alice` as admin.
    pub(crate) struct Running {
        pub(crate) url: String,
        // The public links listener, when on.
        pub(crate) public_url: Option<String>,
        pub(crate) directory: Arc<Directory>,
        pub(crate) vaults: Arc<VaultHost>,
        dir: tempfile::TempDir,
    }

    impl Running {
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
            .init_admin("alice", "alice@example.com", |id| create_vault(&data, id))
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
            dir,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pairing_keeps_the_token_and_the_server_then_answers() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        assert_eq!(link.reach().await, None);
        link.set(true, Some(server.url.clone())).await.unwrap();

        assert_eq!(
            link.pair("AAAAA-AAAAA", "Laptop").await,
            Err(PairError::BadCode)
        );
        let code = server.directory.create_pairing_code("alice").unwrap();
        let settings = link.pair(&code, "Laptop").await.unwrap();
        assert_eq!(settings.user.as_deref(), Some("alice"));
        assert_eq!(settings.device_id.as_deref(), Some("alice-laptop"));
        assert!(link.token_saved().await);
        let kept = store.kept.lock().unwrap().clone().unwrap();
        assert!(kept.starts_with("cxd_"));
        assert_eq!(link.reach().await, Some(Reach::Online));
        // The code was used up.
        assert_eq!(link.pair(&code, "Laptop").await, Err(PairError::BadCode));

        // The next launch finds the pairing and the token again.
        let next = ServerLink::new(dir.path().to_path_buf(), store);
        next.load_token().await;
        assert_eq!(next.settings().await, settings);
        assert_eq!(next.reach().await, Some(Reach::Online));

        // Off, the server isn't asked.
        next.set(false, Some(server.url.clone())).await.unwrap();
        assert_eq!(next.reach().await, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn joining_pairs_with_the_server_named_and_a_failed_try_changes_nothing() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let old = Some("https://old.example.com".to_owned());
        link.set(false, old.clone()).await.unwrap();

        assert_eq!(
            link.join(&server.url, "AAAAA-AAAAA", "Laptop").await,
            Err(PairError::BadCode)
        );
        assert_eq!(link.settings().await.url, old);
        assert!(link.session().await.is_none());

        let code = server.directory.create_pairing_code("alice").unwrap();
        let settings = link.join(&server.url, &code, "Laptop").await.unwrap();
        assert!(settings.enabled);
        assert_eq!(settings.url.as_deref(), Some(server.url.as_str()));
        let session = link.session().await.unwrap().unwrap();
        assert!(session.token.starts_with("cxd_"));

        // Signing out keeps the address but not the pairing or its token.
        let out = link.sign_out().await.unwrap();
        assert_eq!((out.user, out.device_id), (None, None));
        assert_eq!(out.url.as_deref(), Some(server.url.as_str()));
        assert!(link.session().await.is_none());
        assert_eq!(*store.kept.lock().unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_credential_store_pairing_lasts_the_session() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(false)));
        link.set(true, Some(server.url.clone())).await.unwrap();
        let code = server.directory.create_pairing_code("alice").unwrap();
        link.pair(&code, "Laptop").await.unwrap();
        assert!(!link.token_saved().await);
        assert_eq!(link.reach().await, Some(Reach::Online));

        let next = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(false)));
        next.load_token().await;
        assert_eq!(next.reach().await, Some(Reach::Refused));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_doesnt_answer_is_offline_and_a_new_address_unpairs() {
        let server = serve().await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        link.set(true, Some(server.url.clone())).await.unwrap();
        let code = server.directory.create_pairing_code("alice").unwrap();
        link.pair(&code, "Laptop").await.unwrap();

        // A port nothing listens on.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let settings = link.set(true, Some(gone.clone())).await.unwrap();
        assert_eq!((settings.user, settings.device_id), (None, None));
        assert_eq!(link.reach().await, None);
        assert_eq!(
            link.pair("AAAAA-AAAAA", "Laptop").await,
            Err(PairError::Unreachable)
        );
        assert_eq!(
            ServerClient::new().reach(&gone, "cxd_x_y").await,
            Reach::Offline
        );
    }
}
