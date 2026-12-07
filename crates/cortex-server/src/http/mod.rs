// The main listener's routes (docs/02 §1): `/api/v1` for paired devices and `/mcp` for
// agents. Handlers parse, check access and delegate; they hold no vault logic.

mod auth;
mod error;
mod events;
mod history;
pub mod mcp;
mod pair;
mod sync;
mod vaults;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use tokio_util::sync::CancellationToken;

use crate::domain::client_ip::TrustedProxy;
use crate::domain::directory::Directory;
use crate::domain::events::EventBus;
use crate::domain::git::Git;
use crate::domain::github::ServerGitHub;
use crate::domain::rate_limit::RateLimiter;
use crate::domain::vault_host::VaultHost;

pub use error::{ApiError, status_for};
pub use mcp::{AgentContext, McpServices};

// Pairing attempts per client IP per window (docs/05 §2, Rate Limits).
const PAIR_ATTEMPTS: u32 = 10;
const PAIR_WINDOW: Duration = Duration::from_secs(60);
// How often an open event stream checks its device is still paired.
const DEVICE_RECHECK: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct AppState {
    pub directory: Arc<Directory>,
    pub vaults: Arc<VaultHost>,
    pub events: EventBus,
    pub git: Arc<Git>,
    pub proxy: TrustedProxy,
    pub pair_limit: Arc<RateLimiter>,
    pub mcp: Arc<McpServices>,
    // The admin's GitHub mirror, with GITHUB_SERVER_TOKEN; only their agents reach it.
    pub github: Option<Arc<ServerGitHub>>,
    // An open event stream ends within this long of its device's revocation.
    pub device_recheck: Duration,
}

impl AppState {
    // `stop` ends open MCP streams at shutdown.
    pub fn new(
        directory: Arc<Directory>,
        vaults: Arc<VaultHost>,
        events: EventBus,
        git: Arc<Git>,
        proxy: TrustedProxy,
        stop: CancellationToken,
    ) -> Self {
        Self {
            directory,
            vaults,
            events,
            git,
            proxy,
            pair_limit: Arc::new(RateLimiter::new(PAIR_ATTEMPTS, PAIR_WINDOW)),
            mcp: Arc::new(McpServices::new(stop)),
            github: None,
            device_recheck: DEVICE_RECHECK,
        }
    }
}

pub fn router(state: AppState) -> Router {
    let device_routes = Router::new()
        .route("/vaults", get(vaults::list))
        .route("/events", get(events::stream))
        .route("/vaults/{vault_id}/history", get(history::page))
        .route("/vaults/{vault_id}/history/blob", get(history::blob))
        .route("/vaults/{vault_id}/sync/manifest", get(sync::manifest))
        .route(
            "/vaults/{vault_id}/sync/file",
            get(sync::get_file)
                .put(sync::put_file)
                .delete(sync::delete_file),
        )
        .route("/vaults/{vault_id}/sync/move", post(sync::move_file))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_device,
        ));
    let api = Router::new()
        .route("/pair", post(pair::pair))
        .merge(device_routes);
    Router::new()
        .nest("/api/v1", api)
        .merge(mcp::routes(state.clone()))
        .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

// Runs blocking `work` (SQLite, git) off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?
}

// Logs each request by its route pattern, so query strings and ids stay out of the log.
async fn log_request(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |path| path.as_str().to_owned());
    let started = Instant::now();
    let response = next.run(request).await;
    tracing::info!(
        %method,
        route,
        status = response.status().as_u16(),
        ms = started.elapsed().as_millis() as u64,
        "Request",
    );
    response
}
