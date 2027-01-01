// The desktop app's local MCP endpoint (docs/02 §6): cortex-mcp's tools served at
// `http://127.0.0.1:<port>/mcp` while the app runs, on and off and moved from Settings.

use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use cortex_mcp::{CortexMcp, StreamableHttpServerConfig, streamable_http_service};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::agent_guard::{Guard, guard};
use crate::agent_token::AgentToken;
use crate::claude_cli::SERVER_NAME;
use crate::claude_connect::ClaudeToken;
use crate::secret_store::SecretStore;
use crate::vault_place::write_data;

const SETTINGS_FILE: &str = "agent-access.json";
pub const DEFAULT_PORT: u16 = 47700;
// Ports below need administrator rights on Linux.
pub const MIN_PORT: u16 = 1024;
// How long a stopping endpoint may take to finish its requests before it is cut off.
const STOP_GRACE: Duration = Duration::from_secs(2);

// Kept on the device, in the app's data folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    pub enabled: bool,
    pub port: u16,
    #[serde(default)]
    pub claude_token: Option<ClaudeToken>,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_PORT,
            claude_token: None,
        }
    }
}

impl AgentSettings {
    // The saved settings; the defaults if none were saved or the file is unreadable.
    pub fn load(data_dir: &Path) -> Self {
        let text = match std::fs::read_to_string(data_dir.join(SETTINGS_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                eprintln!(
                    "Couldn't read the agent access settings, so the defaults apply: {error}"
                );
                return Self::default();
            }
        };
        serde_json::from_str::<Self>(&text)
            .ok()
            .filter(|settings| settings.port >= MIN_PORT)
            .unwrap_or_else(|| {
                eprintln!("The agent access settings are damaged, so the defaults apply.");
                Self::default()
            })
    }

    fn save(&self, data_dir: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        write_data(data_dir, SETTINGS_FILE, &text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EndpointStatus {
    Off,
    Running,
    // Another app holds the port; a different one can be chosen in Settings.
    PortInUse,
    // Couldn't listen for another reason, logged.
    Failed,
}

// What Settings shows. `token_saved` false: the token lasts this session only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub enabled: bool,
    pub port: u16,
    pub status: EndpointStatus,
    pub token_saved: bool,
}

// A new token is in use, but the credential store could not forget the old one.
#[derive(Debug)]
pub struct OldTokenKept;

struct Running {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

impl Running {
    // Ends open streams and sessions, then waits briefly for the server to let go.
    async fn stop(self) {
        self.stop.cancel();
        let mut task = self.task;
        if tokio::time::timeout(STOP_GRACE, &mut task).await.is_err() {
            task.abort();
        }
    }
}

struct Endpoint {
    settings: AgentSettings,
    status: EndpointStatus,
    running: Option<Running>,
}

pub struct AgentAccess {
    data_dir: PathBuf,
    mcp: CortexMcp,
    token: AgentToken,
    store: Arc<dyn SecretStore>,
    // Held while the endpoint starts or stops, so changes from Settings never overlap.
    endpoint: Arc<Mutex<Endpoint>>,
    // Held while Claude Code is being connected, so two presses never overlap.
    pub(crate) connecting: Mutex<()>,
}

impl AgentAccess {
    pub fn new(data_dir: PathBuf, mcp: CortexMcp, store: Arc<dyn SecretStore>) -> Self {
        let settings = AgentSettings::load(&data_dir);
        Self {
            data_dir,
            mcp,
            token: AgentToken::default(),
            store,
            endpoint: Arc::new(Mutex::new(Endpoint {
                settings,
                status: EndpointStatus::Off,
                running: None,
            })),
            connecting: Mutex::new(()),
        }
    }

    // Loads the token, then starts the endpoint if it is on. Settings asked meanwhile waits
    // for this, so it never shows a status from before.
    pub fn launch(self: Arc<Self>, runtime: &tokio::runtime::Handle) {
        let held = Arc::clone(&self.endpoint).try_lock_owned();
        runtime.spawn(async move {
            let mut endpoint = match held {
                Ok(endpoint) => endpoint,
                Err(_) => Arc::clone(&self.endpoint).lock_owned().await,
            };
            let (token, store) = (self.token.clone(), Arc::clone(&self.store));
            if let Err(error) =
                tokio::task::spawn_blocking(move || token.load(store.as_ref())).await
            {
                eprintln!("Couldn't load the agent token: {error}");
            }
            self.apply(&mut endpoint).await;
        });
    }

    pub async fn info(&self) -> AgentInfo {
        let endpoint = self.endpoint.lock().await;
        self.info_of(&endpoint)
    }

    pub async fn set_enabled(&self, enabled: bool) -> io::Result<AgentInfo> {
        self.change(|settings| settings.enabled = enabled).await
    }

    // `port` must be at least MIN_PORT; the caller checks.
    pub async fn set_port(&self, port: u16) -> io::Result<AgentInfo> {
        self.change(|settings| settings.port = port).await
    }

    // A new token; the old one stops working at once. Its store may wait on the OS. `Err`
    // when the store still holds the old token, which would work again after a restart.
    pub async fn renew_token(&self) -> Result<AgentInfo, OldTokenKept> {
        let endpoint = self.endpoint.lock().await;
        let (token, store) = (self.token.clone(), Arc::clone(&self.store));
        match tokio::task::spawn_blocking(move || token.renew(store.as_ref())).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                eprintln!("Couldn't forget the old agent token in the credential store: {error}");
                return Err(OldTokenKept);
            }
            Err(error) => eprintln!("Couldn't make a new agent token: {error}"),
        }
        Ok(self.info_of(&endpoint))
    }

    // A client config for Claude Code and other MCP clients, with the URL and header.
    pub async fn mcp_config(&self) -> String {
        let port = self.endpoint.lock().await.settings.port;
        mcp_config(port, &self.token.value())
    }

    pub(crate) async fn claude_token(&self) -> Option<ClaudeToken> {
        self.endpoint.lock().await.settings.claude_token.clone()
    }

    pub(crate) async fn set_claude_token(&self, token: ClaudeToken) -> io::Result<()> {
        let mut endpoint = self.endpoint.lock().await;
        endpoint.settings.claude_token = Some(token);
        endpoint.settings.save(&self.data_dir)
    }

    // Saves the changed settings and restarts the endpoint to match them.
    async fn change(&self, edit: impl FnOnce(&mut AgentSettings)) -> io::Result<AgentInfo> {
        let mut endpoint = self.endpoint.lock().await;
        let mut settings = endpoint.settings.clone();
        edit(&mut settings);
        settings.save(&self.data_dir)?;
        endpoint.settings = settings;
        self.apply(&mut endpoint).await;
        Ok(self.info_of(&endpoint))
    }

    async fn apply(&self, endpoint: &mut Endpoint) {
        if let Some(running) = endpoint.running.take() {
            running.stop().await;
        }
        let AgentSettings { enabled, port, .. } = endpoint.settings;
        endpoint.status = if !enabled {
            EndpointStatus::Off
        } else {
            match self.serve(port).await {
                Ok(running) => {
                    endpoint.running = Some(running);
                    EndpointStatus::Running
                }
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    eprintln!("Agent access is off: port {port} is in use by another app.");
                    EndpointStatus::PortInUse
                }
                Err(error) => {
                    eprintln!("Agent access couldn't listen on port {port}: {error}");
                    EndpointStatus::Failed
                }
            }
        };
    }

    async fn serve(&self, port: u16) -> io::Result<Running> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let stop = CancellationToken::new();
        let app = router(self.mcp.clone(), port, self.token.clone(), stop.clone());
        let until = stop.clone().cancelled_owned();
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, app)
                .with_graceful_shutdown(until)
                .await
            {
                eprintln!("Agent access stopped: {error}");
            }
        });
        Ok(Running { stop, task })
    }

    fn info_of(&self, endpoint: &Endpoint) -> AgentInfo {
        AgentInfo {
            enabled: endpoint.settings.enabled,
            port: endpoint.settings.port,
            status: endpoint.status,
            token_saved: self.token.saved(),
        }
    }
}

// cortex-mcp's tools at `/mcp`, behind the Host, Origin and token checks. rmcp checks the
// Host and refuses any Origin as well. `stop` ends its open streams and sessions.
pub fn router(mcp: CortexMcp, port: u16, token: AgentToken, stop: CancellationToken) -> Router {
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(Guard::allowed_hosts(port))
        .enforce_origin_validation()
        .with_cancellation_token(stop);
    Router::new()
        .route_service("/mcp", streamable_http_service(mcp, config))
        .layer(axum::middleware::from_fn_with_state(
            Guard::new(port, token),
            guard,
        ))
}

fn mcp_config(port: u16, token: &str) -> String {
    serde_json::json!({
        "mcpServers": {
            (SERVER_NAME): mcp_server(&format!("http://127.0.0.1:{port}/mcp"), token),
        },
    })
    .to_string()
}

// One MCP server over HTTP, as clients' configs describe it.
pub(crate) fn mcp_server(url: &str, token: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "http",
        "url": url,
        "headers": { "Authorization": format!("Bearer {token}") },
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex as StdMutex;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use cortex_mcp::{AgentIdentity, SystemClock};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use vault_core::{Vault, VaultService};

    use super::*;
    use crate::agent_host::AppVaultHost;
    use crate::agent_token::tests::MemoryStore;
    use crate::sides::tests::{opened, space};
    use crate::sides::{Side, SyncedRoots};
    use crate::spaces::{AgentRoot, Space};

    // The tools over the Local and Server sides' vault threads, with what they told the window.
    fn tools(
        local: &VaultService,
        server: &VaultService,
    ) -> (CortexMcp, Arc<StdMutex<Vec<Vec<String>>>>) {
        tools_with_spaces(local, server, Arc::default(), Vec::new())
    }

    // As `tools`, with the roots in `roots` open and listed as `listed`.
    fn tools_with_spaces(
        local: &VaultService,
        server: &VaultService,
        roots: Arc<SyncedRoots>,
        listed: Vec<AgentRoot>,
    ) -> (CortexMcp, Arc<StdMutex<Vec<Vec<String>>>>) {
        let heard = Arc::new(StdMutex::new(Vec::new()));
        let told = Arc::clone(&heard);
        let host = AppVaultHost::new(
            (local.queue(), server.queue()),
            (roots, Arc::new(move || listed.clone())),
            Arc::new(move |paths| told.lock().unwrap().push(paths)),
        );
        let identity = AgentIdentity {
            user: "local".to_owned(),
            device_id: "laptop".to_owned(),
        };
        let mcp = CortexMcp::new(Arc::new(host), identity, Arc::new(SystemClock));
        (mcp, heard)
    }

    // An MCP client speaking Streamable HTTP to the router, as Claude Code does.
    struct Client {
        router: Router,
        token: String,
        session: Option<String>,
        next_id: u64,
    }

    impl Client {
        async fn connect(mcp: CortexMcp) -> Self {
            let token = AgentToken::default();
            token.load(&MemoryStore::new(true));
            let router = router(mcp, DEFAULT_PORT, token.clone(), CancellationToken::new());
            let mut client = Self {
                router,
                token: token.value(),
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
            let (status, _) = client.post(done).await;
            assert_eq!(status, StatusCode::ACCEPTED);
            client
        }

        // Sends `body`, keeping the session id the server gives; the status and response body.
        async fn post(&mut self, body: Value) -> (StatusCode, axum::body::Body) {
            let mut request = Request::post("/mcp")
                .header("host", format!("127.0.0.1:{DEFAULT_PORT}"))
                .header("authorization", format!("Bearer {}", self.token))
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream");
            if let Some(session) = &self.session {
                request = request.header("mcp-session-id", session);
            }
            let request = request.body(Body::from(body.to_string())).unwrap();
            let response = self.router.clone().oneshot(request).await.unwrap();
            if let Some(session) = response.headers().get("mcp-session-id") {
                self.session = Some(session.to_str().unwrap().to_owned());
            }
            (response.status(), response.into_body())
        }

        // The result of one JSON-RPC request, read from the event stream it answers on.
        async fn request(&mut self, method: &str, params: Value) -> Value {
            let id = self.next_id;
            self.next_id += 1;
            let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
            let (status, mut stream) = self.post(body).await;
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

        // A tool's reply: whether it is an error, and its JSON text.
        async fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
            let params = json!({ "name": tool, "arguments": arguments });
            let result = self.request("tools/call", params).await;
            let text = result["content"][0]["text"].as_str().unwrap();
            (
                result["isError"] == true,
                serde_json::from_str(text).unwrap(),
            )
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_agent_write_goes_through_the_apps_vault_and_tells_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), cache.path()).unwrap();
        let service = VaultService::start(Some(vault)).unwrap();
        let no_server = VaultService::start(None).unwrap();
        let (mcp, heard) = tools(&service, &no_server);
        let mut client = Client::connect(mcp).await;

        let note = json!({ "path": "agent-plan", "title": "Agent plan", "body": "Steps.\n" });
        let (failed, reply) = client.call("kb_create_note", note).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply["path"], "agent-plan.md");
        assert_eq!(*heard.lock().unwrap(), [vec!["agent-plan.md".to_owned()]]);
        // The UI's vault holder sees it at once: same index, same writer.
        let listed = service
            .run(|vault| vault.notes().unwrap().into_iter().map(|note| note.path))
            .await
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(listed, ["agent-plan.md"]);
        let (bytes, _) = service
            .run(|vault| vault.read(&vault_core::VaultPath::parse("agent-plan.md").unwrap()))
            .await
            .unwrap()
            .unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("author: agent"));

        // Reads tell the window nothing.
        let (failed, _) = client.call("kb_search", json!({ "query": "steps" })).await;
        assert!(!failed);
        assert_eq!(heard.lock().unwrap().len(), 1);

        // A page binned leaves the window too, and one put back returns to it.
        let bin = json!({ "path": "agent-plan", "rev_hash": reply["rev_hash"] });
        let (failed, binned) = client.call("kb_bin_note", bin).await;
        assert!(!failed, "{binned}");
        let left = service.run(|vault| vault.notes()).await.unwrap().unwrap();
        assert!(left.is_empty());
        let restore = json!({ "path": "agent-plan", "bin_id": binned["bin_id"] });
        let (failed, restored) = client.call("kb_restore_note", restore).await;
        assert!(!failed, "{restored}");
        let heard = heard.lock().unwrap();
        assert_eq!(heard[1..], [["agent-plan.md"], ["agent-plan.md"]]);
    }

    // The notes listed on `service`'s vault.
    async fn listed(service: &VaultService) -> Vec<String> {
        let notes = service.run(|vault| vault.notes()).await.unwrap().unwrap();
        notes.into_iter().map(|note| note.path).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_the_server_side_open_plain_paths_go_there_and_local_ones_carry_a_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let open = |name: &str| {
            let root = dir.path().join(name);
            std::fs::create_dir(&root).unwrap();
            let vault = Vault::open(&root, &cache.path().join(name)).unwrap();
            VaultService::start(Some(vault)).unwrap()
        };
        let (local, server) = (open("local"), open("server"));
        let (mcp, heard) = tools(&local, &server);
        let mut client = Client::connect(mcp).await;

        let note = json!({ "path": "trip", "title": "Trip", "body": "Plans.\n" });
        let (failed, reply) = client.call("kb_create_note", note).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply["path"], "trip.md");
        let note = json!({ "path": "@local/diary", "title": "Diary", "body": "Plans.\n" });
        let (failed, reply) = client.call("kb_create_note", note).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply["path"], "@local/diary.md");

        assert_eq!(listed(&server).await, ["trip.md"]);
        assert_eq!(listed(&local).await, ["diary.md"]);
        // The window hears each page by the name it gives it.
        assert_eq!(
            *heard.lock().unwrap(),
            [
                vec!["server:trip.md".to_owned()],
                vec!["diary.md".to_owned()]
            ],
        );
    }

    fn space_entry(slug: &str, role: &str, agents: &str, archived: bool) -> Space {
        Space {
            slug: slug.to_owned(),
            name: slug.to_owned(),
            role: role.to_owned(),
            agents: agents.to_owned(),
            archived,
            members: 2,
            repos: Vec::new(),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_open_space_is_served_under_its_slug_as_its_role_and_access_allow() {
        let dir = tempfile::tempdir().unwrap();
        let (local, server) = (opened(&dir, "local"), opened(&dir, "server"));
        let roots = Arc::new(SyncedRoots::default());
        let cases = [
            ("team", "editor", "read_write", false),
            ("shown", "viewer", "read_write", false),
            ("quiet", "owner", "read_only", false),
            ("old", "owner", "read_write", true),
            ("hidden", "editor", "none", false),
        ];
        for (slug, role, ..) in cases {
            let writable = role != "viewer";
            let side = Side::Space(slug.to_owned());
            roots.insert(side, space(opened(&dir, slug), writable));
        }
        let mut spaces: Vec<Space> = cases
            .iter()
            .map(|(slug, role, agents, archived)| space_entry(slug, role, agents, *archived))
            .collect();
        // Listed but not open here: not served.
        spaces.push(space_entry("elsewhere", "editor", "read_write", false));
        let listed = spaces
            .into_iter()
            .filter_map(|space| {
                let writable = space.for_agents()?;
                let side = Side::Space(space.slug);
                Some(AgentRoot { side, writable })
            })
            .collect();
        let (mcp, heard) = tools_with_spaces(&local, &server, Arc::clone(&roots), listed);
        let mut client = Client::connect(mcp).await;

        let note = |path: &str| json!({ "path": path, "title": "Plan", "body": "Steps.\n" });
        let (failed, reply) = client.call("kb_create_note", note("@team/plan")).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply["path"], "@team/plan.md");
        let team = Side::Space("team".to_owned());
        assert_eq!(listed_notes(&roots, &team).await, ["plan.md"]);
        assert_eq!(
            heard.lock().unwrap().last().unwrap(),
            &vec!["space:team:plan.md".to_owned()]
        );

        for refused in ["@shown/plan", "@quiet/plan", "@old/plan"] {
            let (failed, reply) = client.call("kb_create_note", note(refused)).await;
            assert!(failed, "{refused}");
            assert_eq!(reply["code"], "POLICY_DENIED", "{refused}");
        }
        for unserved in ["@hidden/plan", "@elsewhere/plan"] {
            let (failed, reply) = client.call("kb_read", json!({ "path": unserved })).await;
            assert!(failed, "{unserved}");
            assert_eq!(reply["code"], "PATH_INVALID", "{unserved}");
        }
        // Read-only spaces are still read and searched.
        let (failed, reply) = client.call("kb_search", json!({ "query": "steps" })).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply[0]["path"], "@team/plan.md");
        let (failed, reply) = client
            .call("kb_search", json!({ "query": "steps", "space": "shown" }))
            .await;
        assert!(!failed, "{reply}");
        assert_eq!(reply, json!([]));
    }

    async fn listed_notes(roots: &SyncedRoots, side: &Side) -> Vec<String> {
        listed(&roots.get(side).unwrap().service).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_open_share_root_is_served_under_shared_at_its_level() {
        let dir = tempfile::tempdir().unwrap();
        let (local, server) = (opened(&dir, "local"), opened(&dir, "server"));
        let roots = Arc::new(SyncedRoots::default());
        let (acme, plan) = (
            Side::Shared("acme".to_owned()),
            Side::Shared("plan".to_owned()),
        );
        roots.insert(acme.clone(), space(opened(&dir, "acme"), true));
        roots.insert(plan.clone(), space(opened(&dir, "plan"), false));
        // A space named `shared` would hide the share roots: it isn't served.
        let named_shared = Side::Space("shared".to_owned());
        roots.insert(named_shared.clone(), space(opened(&dir, "s"), true));
        let listed = vec![
            AgentRoot {
                side: acme.clone(),
                writable: true,
            },
            AgentRoot {
                side: plan,
                writable: false,
            },
            AgentRoot {
                side: named_shared,
                writable: true,
            },
        ];
        let (mcp, heard) = tools_with_spaces(&local, &server, Arc::clone(&roots), listed);
        let mut client = Client::connect(mcp).await;

        let note = |path: &str| json!({ "path": path, "title": "Plan", "body": "Steps.\n" });
        let (failed, reply) = client
            .call("kb_create_note", note("@shared/acme/acme/plan"))
            .await;
        assert!(!failed, "{reply}");
        assert_eq!(reply["path"], "@shared/acme/acme/plan.md");
        assert_eq!(listed_notes(&roots, &acme).await, ["acme/plan.md"]);
        assert_eq!(
            heard.lock().unwrap().last().unwrap(),
            &vec!["shared:acme:acme/plan.md".to_owned()]
        );
        let (failed, reply) = client
            .call("kb_create_note", note("@shared/plan/plan/x"))
            .await;
        assert!(failed);
        assert_eq!(reply["code"], "POLICY_DENIED");
        let (failed, reply) = client.call("kb_search", json!({ "query": "steps" })).await;
        assert!(!failed, "{reply}");
        assert_eq!(reply[0]["path"], "@shared/acme/acme/plan.md");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_vault_open_a_tool_call_says_so() {
        let service = VaultService::start(None).unwrap();
        let no_server = VaultService::start(None).unwrap();
        let (mcp, heard) = tools(&service, &no_server);
        let mut client = Client::connect(mcp).await;
        let (failed, reply) = client.call("kb_search", json!({ "query": "x" })).await;
        assert!(failed);
        assert_eq!(reply["code"], "NO_VAULT");
        assert!(heard.lock().unwrap().is_empty());
    }

    fn access(data_dir: &Path, port: u16) -> AgentAccess {
        AgentSettings {
            port,
            ..AgentSettings::default()
        }
        .save(data_dir)
        .unwrap();
        idle_access(data_dir)
    }

    // Agent access as saved in `data_dir`, with no vault and its endpoint not started.
    pub(crate) fn idle_access(data_dir: &Path) -> AgentAccess {
        let service = VaultService::start(None).unwrap();
        let (mcp, _) = tools(&service, &service);
        AgentAccess::new(
            data_dir.to_path_buf(),
            mcp,
            Arc::new(MemoryStore::new(false)),
        )
    }

    // A port nothing listens on now.
    fn free_port() -> u16 {
        std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_token_reports_an_old_one_the_store_still_holds() {
        let dir = tempfile::tempdir().unwrap();
        let service = VaultService::start(None).unwrap();
        let (mcp, _) = tools(&service, &service);
        let store = Arc::new(MemoryStore::new(true));
        let agents = AgentAccess::new(dir.path().to_path_buf(), mcp, Arc::clone(&store) as _);
        agents.token.load(store.as_ref());
        let old = agents.token.value();
        store
            .available
            .store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(agents.renew_token().await.is_err());
        assert!(!agents.token.matches(&old));
        assert!(!agents.info().await.token_saved);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_endpoint_turns_off_and_on_and_moves_ports() {
        let dir = tempfile::tempdir().unwrap();
        let port = free_port();
        let agents = access(dir.path(), port);
        {
            let mut endpoint = agents.endpoint.lock().await;
            agents.apply(&mut endpoint).await;
        }
        let info = agents.info().await;
        assert_eq!(info.status, EndpointStatus::Running);
        assert!(!info.token_saved);
        assert!(std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err());

        let info = agents.set_enabled(false).await.unwrap();
        assert_eq!(info.status, EndpointStatus::Off);
        // The port is free again once off.
        drop(std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
        assert!(!AgentSettings::load(dir.path()).enabled);

        let info = agents.set_enabled(true).await.unwrap();
        assert_eq!(info.status, EndpointStatus::Running);
        let moved = free_port();
        let info = agents.set_port(moved).await.unwrap();
        assert_eq!((info.port, info.status), (moved, EndpointStatus::Running));
        assert_eq!(AgentSettings::load(dir.path()).port, moved);
        drop(std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_port_in_use_is_reported_without_failing() {
        let dir = tempfile::tempdir().unwrap();
        let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let agents = access(dir.path(), port);
        let info = agents.set_enabled(true).await.unwrap();
        assert_eq!(info.status, EndpointStatus::PortInUse);
        drop(taken);
        let info = agents.set_port(port).await.unwrap();
        assert_eq!(info.status, EndpointStatus::Running);
    }

    #[test]
    fn settings_default_to_on_at_47700_and_survive_damage() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            AgentSettings::load(dir.path()),
            AgentSettings {
                enabled: true,
                port: 47700,
                claude_token: None,
            },
        );
        // A file from before Claude Code could be connected still loads.
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            "{\"enabled\":false,\"port\":5000}",
        )
        .unwrap();
        let old = AgentSettings::load(dir.path());
        assert_eq!(
            (old.enabled, old.port, old.claude_token),
            (false, 5000, None)
        );
        std::fs::write(dir.path().join(SETTINGS_FILE), "{\"enabled\":false").unwrap();
        assert_eq!(AgentSettings::load(dir.path()), AgentSettings::default());
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            "{\"enabled\":false,\"port\":80}",
        )
        .unwrap();
        assert_eq!(AgentSettings::load(dir.path()), AgentSettings::default());
    }

    #[test]
    fn the_mcp_config_names_the_url_and_the_bearer_header() {
        let config: Value = serde_json::from_str(&mcp_config(47700, "abc")).unwrap();
        assert_eq!(
            config,
            json!({ "mcpServers": { "cortexmd": {
                "type": "http",
                "url": "http://127.0.0.1:47700/mcp",
                "headers": { "Authorization": "Bearer abc" },
            } } }),
        );
    }
}
