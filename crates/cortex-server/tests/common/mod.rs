// A server over a temp `/data`, driven in process. Each test file uses part of it.
#![allow(dead_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Method, Request, Response, StatusCode, header, request};
use cortex_server::config::DataDir;
use cortex_server::db::ServerDb;
use cortex_server::db::users::{self, NewUser, UserRow};
use cortex_server::domain::client_ip::TrustedProxy;
use cortex_server::domain::directory::Directory;
use cortex_server::domain::events::EventBus;
use cortex_server::domain::git::Git;
use cortex_server::domain::git_worker::WorkerSettings;
use cortex_server::domain::github::ServerGitHub;
use cortex_server::domain::link_guard::LinkGuard;
use cortex_server::domain::links::{LinkKey, PublicLinks};
use cortex_server::domain::mail::{Email, Mail, MailError, Mailer};
use cortex_server::domain::passwords::{PasswordError, Passwords};
use cortex_server::domain::presence::{Clock, Presence};
use cortex_server::domain::staging::{Author, stage_and_commit};
use cortex_server::domain::vault_host::{VaultHost, create_vault};
use cortex_server::http::{AppState, public_router, router};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, FuturesUnordered};
use futures_util::{FutureExt, StreamExt};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use vault_core::{Actor, ActorKind, NoteDraft, RevHash, VaultPath, YamlMapping};

pub const ADMIN: &str = "alice";
// Where emailed links point in tests.
pub const SERVER_URL: &str = "https://notes.example.com";
// A password the account rules take, which `paired_token` gives each user it signs in.
pub const PASSWORD: &str = "violet kettle orbit";

pub struct TestServer {
    pub data: DataDir,
    pub directory: Arc<Directory>,
    // Account passwords at a test's cost, as the routes hash them.
    pub passwords: Arc<Passwords>,
    pub vaults: Arc<VaultHost>,
    pub events: EventBus,
    pub git: Arc<Git>,
    pub admin: UserRow,
    pub app: Router,
    // Presence reads `clock`, which only `advance` moves.
    pub presence: Arc<Presence>,
    pub clock: Arc<ManualClock>,
    // With public links on: the public listener, reading the client's IP from
    // `CF-Connecting-IP` (`PUBLIC_IP` by default), and its rate limits on `clock`.
    pub public: Option<Router>,
    pub links: Option<Arc<PublicLinks>>,
    _dir: tempfile::TempDir,
}

// Where public links point in tests.
pub const PUBLIC_URL: &str = "https://share.example.com";
// The shell `CORTEX_WEBVIEW_DIR` holds in tests, and one asset beside it.
pub const SHELL: &str = "<!doctype html><html><head><title>Shared page · CortexMD</title>\
    <meta property=\"og:title\" content=\"Shared page · CortexMD\" />\
    <script type=\"module\" src=\"/s/_assets/webview-abc123.js\"></script></head>\
    <body><div id=\"root\"></div></body></html>";
pub const ASSET: &str = "webview-abc123.js";

// A clock that stands still until moved.
pub struct ManualClock {
    now: Mutex<Instant>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            now: Mutex::new(Instant::now()),
        }
    }

    pub fn advance(&self, by: Duration) {
        *self.now.lock().unwrap() += by;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        *self.now.lock().unwrap()
    }
}

// A mailer that keeps what it is given, or refuses it while `failing`.
#[derive(Default)]
pub struct RecordingMailer {
    sent: Mutex<Vec<Email>>,
    failing: AtomicBool,
}

impl RecordingMailer {
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    pub fn sent(&self) -> Vec<Email> {
        self.sent.lock().unwrap().clone()
    }

    // The mail sent once there are `count`, waiting a few seconds at most.
    pub async fn wait_for(&self, count: usize) -> Vec<Email> {
        for _ in 0..500 {
            let sent = self.sent();
            if sent.len() >= count {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{count} emails never went out: {:?}", self.sent());
    }
}

impl Mailer for RecordingMailer {
    fn send(&self, email: Email) -> BoxFuture<'_, Result<(), MailError>> {
        Box::pin(async move {
            if self.failing.load(Ordering::SeqCst) {
                return Err(MailError::Send("refused in a test".to_owned()));
            }
            self.sent.lock().unwrap().push(email);
            Ok(())
        })
    }
}

// Settings that never commit on their own during a test.
pub fn idle_worker() -> WorkerSettings {
    WorkerSettings {
        debounce: Duration::from_secs(3600),
        ..WorkerSettings::default()
    }
}

impl TestServer {
    // `alice` is the admin; `extra` users are added with their own vaults.
    pub async fn start(extra: &[&str], settings: WorkerSettings) -> Self {
        Self::start_with(extra, settings, None).await
    }

    // `start`, serving `github` as the server's GitHub mirror.
    pub async fn start_with(
        extra: &[&str],
        settings: WorkerSettings,
        github: Option<Arc<ServerGitHub>>,
    ) -> Self {
        Self::build(extra, settings, github, None, None).await
    }

    // `start`, with email going to `mailer` and links pointing at `SERVER_URL`.
    pub async fn with_mail(extra: &[&str], mailer: Arc<RecordingMailer>) -> Self {
        Self::build(extra, idle_worker(), None, Some(mailer), None).await
    }

    // `start` with public links on, serving the web view from `webview`, or the test
    // shell when `None`.
    pub async fn with_links(extra: &[&str], webview: Option<PathBuf>) -> Self {
        Self::build(extra, idle_worker(), None, None, Some(webview)).await
    }

    async fn build(
        extra: &[&str],
        settings: WorkerSettings,
        github: Option<Arc<ServerGitHub>>,
        mailer: Option<Arc<RecordingMailer>>,
        public: Option<Option<PathBuf>>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let directory = Arc::new(Directory::open(&data.server_db()).unwrap());
        let admin = directory
            .init_admin(ADMIN, "alice@example.com", None, |vault_id| {
                create_vault(&data, vault_id)
            })
            .unwrap();
        let db = ServerDb::open(&data.server_db()).unwrap();
        for (n, name) in extra.iter().enumerate() {
            let vault_id = format!("{n:016x}");
            users::insert(
                db.conn(),
                &NewUser {
                    name,
                    display_name: name,
                    email: &format!("{name}@example.com"),
                    vault_id: Some(&vault_id),
                    admin: false,
                },
            )
            .unwrap();
            create_vault(&data, &vault_id).unwrap();
        }
        let events = EventBus::default();
        let git = Arc::new(Git::new(None, &data.known_hosts()));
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
            events.clone(),
            Arc::clone(&git),
            TrustedProxy::None,
            CancellationToken::new(),
        );
        // Revoked devices' event streams end within a test's patience.
        state.device_recheck = Duration::from_millis(100);
        let passwords = Arc::new(Passwords::with_cost(64, 1));
        state.passwords = Arc::clone(&passwords);
        let clock = Arc::new(ManualClock::new());
        let presence = Arc::new(Presence::new(
            events.clone(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        ));
        state.presence = Arc::clone(&presence);
        state.github = github;
        if let Some(mailer) = mailer {
            // The sign-in task ends with the test's runtime.
            drop(state.with_mail(Arc::new(Mail::new(mailer, SERVER_URL.to_owned()))));
        }
        if let Some(webview) = public {
            let webview = webview.unwrap_or_else(|| {
                let made = dir.path().join("webview");
                std::fs::create_dir_all(&made).unwrap();
                std::fs::write(made.join("webview.html"), SHELL).unwrap();
                std::fs::write(made.join(ASSET), "export {};").unwrap();
                made
            });
            state.links = Some(Arc::new(PublicLinks {
                key: LinkKey::load_or_create(&data.link_key()).unwrap(),
                url: PUBLIC_URL.to_owned(),
                passwords: Passwords::with_cost(64, 1),
                guard: LinkGuard::new(Arc::clone(&clock) as Arc<dyn Clock>),
                proxy: TrustedProxy::Cloudflare,
                webview,
            }));
        }
        let socket: SocketAddr = "198.51.100.7:40000".parse().unwrap();
        let links = state.links.clone();
        let public = links
            .is_some()
            .then(|| public_router(state.clone()).layer(MockConnectInfo(socket)));
        let app = router(state).layer(MockConnectInfo(socket));
        Self {
            data,
            directory,
            passwords,
            vaults,
            events,
            git,
            admin,
            app,
            presence,
            clock,
            public,
            links,
            _dir: dir,
        }
    }

    // `request` on the public listener.
    pub async fn send_public(&self, request: Request<Body>) -> Response<Body> {
        let public = self.public.clone().expect("public links are on");
        public.oneshot(request).await.unwrap()
    }

    pub async fn send(&self, request: Request<Body>) -> Response<Body> {
        self.app.clone().oneshot(request).await.unwrap()
    }

    pub async fn get(&self, uri: &str, token: Option<&str>) -> Response<Body> {
        self.call(Method::GET, uri, token, None).await
    }

    // `method` on `uri` with an optional bearer token and JSON body.
    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Response<Body> {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let body = match body {
            Some(json) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        self.send(request.body(body).unwrap()).await
    }

    // The answer to `request` when `meanwhile` runs after its body `text` is first read from and
    // before any of it arrives.
    pub async fn send_while(
        &self,
        request: request::Builder,
        text: impl Into<Bytes>,
        meanwhile: impl Future<Output = ()>,
    ) -> Response<Body> {
        Self::answer_while(self.app.clone(), request, text, meanwhile).await
    }

    // `send_while` on the public listener.
    pub async fn send_public_while(
        &self,
        request: request::Builder,
        text: impl Into<Bytes>,
        meanwhile: impl Future<Output = ()>,
    ) -> Response<Body> {
        let public = self.public.clone().expect("public links are on");
        Self::answer_while(public, request, text, meanwhile).await
    }

    async fn answer_while(
        app: Router,
        request: request::Builder,
        text: impl Into<Bytes>,
        meanwhile: impl Future<Output = ()>,
    ) -> Response<Body> {
        let (begin, begun) = oneshot::channel();
        let (release, released) = oneshot::channel::<()>();
        let text = text.into();
        let body = stream::once(async move {
            begin.send(()).unwrap();
            released.await.map(|()| text)
        });
        let request = request.body(Body::from_stream(body)).unwrap();
        let sending = tokio::spawn(app.oneshot(request));
        begun.await.expect("the body is read");
        meanwhile.await;
        release.send(()).unwrap();
        sending.await.unwrap().unwrap()
    }

    // `POST /api/v1/login` with `email` and `password`.
    pub async fn login(&self, email: &str, password: &str, device_name: &str) -> Response<Body> {
        let body = json!({ "email": email, "password": password, "deviceName": device_name });
        self.call(Method::POST, "/api/v1/login", None, Some(body))
            .await
    }

    // `POST /api/v1/join` with an invite or reset `code` and the password it sets.
    pub async fn join(&self, code: &str, password: &str, device_name: &str) -> Response<Body> {
        let body = json!({ "code": code, "password": password, "deviceName": device_name });
        self.call(Method::POST, "/api/v1/join", None, Some(body))
            .await
    }

    // Gives `user` the password `PASSWORD`.
    pub async fn set_password(&self, user: &str) {
        let hash = self.passwords.hash(PASSWORD.to_owned()).await.unwrap();
        self.directory.set_password(user, &hash).unwrap();
    }

    // A device token for `user`, who is given `PASSWORD`. The device is added as a sign-in
    // adds it, without the route, so its per-address limit never counts helpers.
    pub async fn paired_token(&self, user: &str, device_name: &str) -> String {
        // The password is set once, since replacing it signs out the user's devices.
        let email = self.directory.user(user).unwrap().email;
        let (id, hash) = match self.directory.password_of(&email).unwrap() {
            Some(found) => found,
            None => {
                let hash = self.passwords.hash(PASSWORD.to_owned()).await.unwrap();
                (self.directory.set_password(user, &hash).unwrap().id, hash)
            }
        };
        self.directory
            .add_device(id, &hash, device_name)
            .unwrap()
            .token
    }

    // Writes `bytes` to the admin's note at `path` through the vault's writer.
    pub async fn write(&self, path: &str, bytes: &[u8], kind: ActorKind) -> RevHash {
        let vault = self.vaults.get(&self.admin.vault_id).unwrap();
        let path = VaultPath::parse(path).unwrap();
        let bytes = bytes.to_vec();
        let actor = Actor::new(ADMIN, kind);
        vault
            .service
            .run(move |vault| {
                let current = vault.read(&path).ok().map(|(_, rev)| rev);
                vault.save(&path, &bytes, current.as_ref(), &actor)
            })
            .await
            .unwrap()
            .unwrap()
    }

    // Commits the vault `vault_id` as it is now, as the Git worker would.
    pub async fn commit(&self, vault_id: &str) {
        let git = Arc::clone(&self.git);
        let vault = self.vaults.get_or_open(vault_id).await.unwrap();
        vault
            .service
            .run(move |vault| {
                vault.with_git_commit(|root, deleted| {
                    let owner = Author::human(ADMIN);
                    stage_and_commit(&git, root, deleted, &HashMap::new(), &owner, |_| None)
                })
            })
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    // An agent's new note at `slug`, as an MCP tool would make it.
    pub async fn agent_creates(&self, slug: &str, body: &str) -> (String, RevHash) {
        let vault = self.vaults.get(&self.admin.vault_id).unwrap();
        let slug = slug.to_owned();
        let draft = NoteDraft {
            title: "From an agent".to_owned(),
            note_type: None,
            body: body.to_owned(),
            tags: Vec::new(),
            properties: YamlMapping::new(),
        };
        vault
            .service
            .run(move |vault| {
                vault.create_note(&slug, &draft, &Actor::new(ADMIN, ActorKind::Agent))
            })
            .await
            .unwrap()
            .map(|(path, rev)| (path.as_str().to_owned(), rev))
            .unwrap()
    }
}

// An MCP client on `/mcp` over Streamable HTTP, with one agent token.
pub struct McpClient<'a> {
    server: &'a TestServer,
    token: String,
    session: Option<String>,
    next_id: u64,
}

impl<'a> McpClient<'a> {
    pub async fn connect(server: &'a TestServer, token: String) -> Self {
        let mut client = Self {
            server,
            token,
            session: None,
            next_id: 1,
        };
        let init = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        });
        client.request("initialize", init).await;
        let done = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        let (status, _) = client.post(done, None).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        client
    }

    // A message to this client's session, still without its body.
    pub fn message(&self) -> request::Builder {
        let request = Request::post("/mcp")
            .header(header::HOST, "notes.example.com")
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        match &self.session {
            Some(session) => request.header("mcp-session-id", session),
            None => request,
        }
    }

    // Sends `body`, keeping the session id the server gives; the status and response body.
    pub async fn post(&mut self, body: Value, origin: Option<&str>) -> (StatusCode, Body) {
        let mut request = self.message();
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let response = self
            .server
            .send(request.body(Body::from(body.to_string())).unwrap())
            .await;
        if let Some(session) = response.headers().get("mcp-session-id") {
            self.session = Some(session.to_str().unwrap().to_owned());
        }
        (response.status(), response.into_body())
    }

    // The result of one JSON-RPC request, read from the event stream it answers on.
    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let (status, mut stream) = self.post(body, None).await;
        assert_eq!(status, StatusCode::OK);
        let mut text = String::new();
        while let Some(frame) = stream.frame().await {
            if let Ok(data) = frame.unwrap().into_data() {
                text.push_str(std::str::from_utf8(&data).unwrap());
            }
            let answer = text
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
                .find(|message| message["id"] == id);
            if let Some(answer) = answer {
                return answer["result"].clone();
            }
        }
        panic!("no answer to {method}: {text}");
    }

    // A tool's reply: whether it is an error, and its text.
    pub async fn call_text(&mut self, tool: &str, arguments: Value) -> (bool, String) {
        let params = json!({ "name": tool, "arguments": arguments });
        let result = self.request("tools/call", params).await;
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (result["isError"] == true, text)
    }

    // A tool's reply: whether it is an error, and its JSON.
    pub async fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
        let (failed, text) = self.call_text(tool, arguments).await;
        (failed, serde_json::from_str(&text).unwrap())
    }
}

// Password checks a server queues behind the 2 it runs at once.
pub const PASSWORD_QUEUE: usize = 8;
// A stored hash slow enough to queue behind.
const SLOW_HASH: &str = "argon2id$m=65536,t=1,p=1$00000000000000000000000000000000$00";

type PasswordCheck<'a> = BoxFuture<'a, Result<bool, PasswordError>>;

// Takes both running places of `passwords` until dropped, so later checks stay queued: the
// next two checks in line are given the places and never polled again.
pub async fn hold_password_checks(passwords: &Passwords) -> [PasswordCheck<'_>; 2] {
    let slow = || {
        passwords
            .verify(String::new(), SLOW_HASH.to_owned())
            .boxed()
    };
    let quick = || passwords.verify_absent(String::new()).boxed();
    let mut running = [slow(), slow()];
    let mut held = [quick(), quick()];
    for check in running.iter_mut().chain(&mut held) {
        assert_eq!(check.now_or_never(), None);
    }
    for check in running {
        assert_eq!(check.await, Ok(false));
    }
    held
}

// `hold_password_checks` with the queue full but for one place, so `until_queue_full` tells
// when the next check waits in it.
pub async fn hold_all_but_one_check(passwords: &Passwords) -> Vec<PasswordCheck<'_>> {
    let mut held = Vec::from(hold_password_checks(passwords).await);
    for _ in 1..PASSWORD_QUEUE {
        let mut ahead = passwords.verify_absent(String::new()).boxed();
        assert_eq!((&mut ahead).now_or_never(), None);
        held.push(ahead);
    }
    held
}

// Sends `requests` until their checks fill the queue of `passwords`, whose running places
// are held, then drops them unanswered as closed connections do.
pub async fn drop_while_queued(
    app: &Router,
    passwords: &Passwords,
    requests: impl IntoIterator<Item = Request<Body>>,
) {
    let mut waiting: FuturesUnordered<_> = requests
        .into_iter()
        .map(|request| app.clone().oneshot(request))
        .collect();
    for _ in 0..300 {
        let answered = tokio::time::timeout(Duration::from_millis(100), waiting.next()).await;
        assert!(answered.is_err(), "answered while queued: {answered:?}");
        if queue_is_full(passwords) {
            return;
        }
    }
    panic!("the checks never filled the queue");
}

// Waits until no more checks fit in the queue of `passwords`, whose running places are held.
pub async fn until_queue_full(passwords: &Passwords) {
    for _ in 0..3000 {
        if queue_is_full(passwords) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the queue never filled");
}

fn queue_is_full(passwords: &Passwords) -> bool {
    let probe = passwords.verify_absent(String::new()).now_or_never();
    probe == Some(Err(PasswordError::Busy))
}

pub async fn json(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

pub async fn bytes(response: Response<Body>) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

// The id's frontmatter line, quoted as the app would: digits alone read as a number.
pub fn id_line(id: &str) -> String {
    let block = vault_core::edit_frontmatter("", &[("id", Some(id.into()))]).unwrap();
    block.lines().nth(1).unwrap().to_owned()
}

// Frontmatter lines whose parse takes minutes without `read_yaml`'s limits.
pub fn slow_frontmatter() -> [String; 3] {
    let aliases = format!(
        "a: &a [{}]\nb: [{}]\n",
        "1, ".repeat(9_000),
        "*a, ".repeat(9_000)
    );
    [
        "x: [[[\n".repeat(15_000),
        format!("x: {}\n", "[".repeat(100_000)),
        aliases,
    ]
}
