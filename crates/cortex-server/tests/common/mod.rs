// A server over a temp `/data`, driven in process. Each test file uses part of it.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use cortex_server::config::DataDir;
use cortex_server::db::ServerDb;
use cortex_server::db::users::{self, UserRow};
use cortex_server::domain::client_ip::TrustedProxy;
use cortex_server::domain::directory::Directory;
use cortex_server::domain::events::EventBus;
use cortex_server::domain::git::Git;
use cortex_server::domain::git_worker::WorkerSettings;
use cortex_server::domain::vault_host::{VaultHost, create_vault};
use cortex_server::http::{AppState, router};
use http_body_util::BodyExt;
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use vault_core::{Actor, ActorKind, NoteDraft, RevHash, VaultPath, YamlMapping};

pub const ADMIN: &str = "alice";

pub struct TestServer {
    pub data: DataDir,
    pub directory: Arc<Directory>,
    pub vaults: Arc<VaultHost>,
    pub events: EventBus,
    pub git: Arc<Git>,
    pub admin: UserRow,
    pub app: Router,
    _dir: tempfile::TempDir,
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
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let directory = Arc::new(Directory::open(&data.server_db()).unwrap());
        let admin = directory
            .init_admin(ADMIN, "alice@example.com", |vault_id| {
                create_vault(&data, vault_id)
            })
            .unwrap();
        let db = ServerDb::open(&data.server_db()).unwrap();
        for (n, name) in extra.iter().enumerate() {
            let vault_id = format!("{n:016x}");
            users::insert(
                db.conn(),
                name,
                &format!("{name}@example.com"),
                &vault_id,
                false,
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
        let socket: SocketAddr = "198.51.100.7:40000".parse().unwrap();
        let app = router(state).layer(MockConnectInfo(socket));
        Self {
            data,
            directory,
            vaults,
            events,
            git,
            admin,
            app,
            _dir: dir,
        }
    }

    pub async fn send(&self, request: Request<Body>) -> Response<Body> {
        self.app.clone().oneshot(request).await.unwrap()
    }

    pub async fn get(&self, uri: &str, token: Option<&str>) -> Response<Body> {
        let mut request = Request::get(uri);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        self.send(request.body(Body::empty()).unwrap()).await
    }

    pub async fn pair(&self, code: &str, device_name: &str) -> Response<Body> {
        let body = serde_json::json!({ "code": code, "device_name": device_name });
        self.send(
            Request::post("/api/v1/pair")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    // A device token for `user`, through the pairing route.
    pub async fn paired_token(&self, user: &str, device_name: &str) -> String {
        let code = self.directory.create_pairing_code(user).unwrap();
        let response = self.pair(&code, device_name).await;
        assert_eq!(response.status(), StatusCode::OK);
        json(response).await["token"].as_str().unwrap().to_owned()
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
