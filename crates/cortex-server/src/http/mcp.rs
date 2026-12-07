// The `/mcp` route (docs/02 §1, §3): `cortex-mcp`'s Streamable-HTTP service behind the
// agent-token check, one per user, so an MCP session never crosses users.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Extension;
use axum::Router;
use axum::extract::{Request, State};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use cortex_mcp::{
    AgentIdentity, CortexMcp, GitHubHost, StreamableHttpServerConfig, SystemClock,
    streamable_http_service,
};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use vault_core::{Actor, VaultService};

use crate::domain::github::ServerGitHub;
use crate::http::AppState;
use crate::http::auth::require_agent;

// Names the server's session handoffs (docs/02 §3, kb_log_session).
const DEVICE_ID: &str = "server";

type McpService = cortex_mcp::McpHttpService;

// Who an agent request acts as and the vault it reaches, put in the request's extensions
// by the agent-token check for the MCP service to read.
#[derive(Clone)]
pub struct AgentContext {
    // The token's user.
    pub user: String,
    pub vault_id: String,
    // The vault's single writer thread; every tool call goes through it.
    pub vault: Arc<VaultService>,
    // `user` with `ActorKind::Agent`, for writes and history (docs/06 §4).
    pub actor: Actor,
}

// Each user's MCP service with its sessions, made on the user's first request.
pub struct McpServices {
    services: Mutex<HashMap<String, McpService>>,
    // Ends open MCP streams at shutdown, which would otherwise hold it open.
    stop: CancellationToken,
}

impl McpServices {
    pub fn new(stop: CancellationToken) -> Self {
        Self {
            services: Mutex::new(HashMap::new()),
            stop,
        }
    }

    // The admin's agents also get the GitHub mirror (docs/04 §4); others get none.
    fn for_agent(&self, context: &AgentContext, github: Option<&Arc<ServerGitHub>>) -> McpService {
        let mut services = self.services.lock().unwrap_or_else(PoisonError::into_inner);
        let service = services.entry(context.user.clone()).or_insert_with(|| {
            let identity = AgentIdentity {
                user: context.user.clone(),
                device_id: DEVICE_ID.to_owned(),
            };
            let mut tools = CortexMcp::new(
                Arc::new(context.vault.queue()),
                identity,
                Arc::new(SystemClock),
            );
            if let Some(github) = github.filter(|github| github.serves(&context.user)) {
                tools = tools.with_github(Arc::clone(github) as Arc<dyn GitHubHost>);
            }
            // Behind a proxy the Host is the server's own name, and the bearer token, not
            // the Host, guards the route; browsers are still refused by Origin.
            let config = StreamableHttpServerConfig::default()
                .disable_allowed_hosts()
                .enforce_origin_validation()
                .with_cancellation_token(self.stop.child_token());
            streamable_http_service(tools, config)
        });
        service.clone()
    }
}

pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/mcp", any(serve))
        .route_layer(middleware::from_fn_with_state(state, require_agent))
}

async fn serve(
    State(state): State<AppState>,
    Extension(context): Extension<AgentContext>,
    request: Request,
) -> Response {
    let service = state.mcp.for_agent(&context, state.github.as_ref());
    match service.oneshot(request).await {
        Ok(response) => response.into_response(),
        Err(never) => match never {},
    }
}
