// The `/mcp` route (docs/02 §1, §3): `cortex-mcp`'s Streamable-HTTP service behind the
// agent-token check, one per user, so an MCP session never crosses users.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Extension;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use cortex_mcp::{
    AgentIdentity, CortexMcp, GitHubHost, StreamableHttpServerConfig, SystemClock,
    streamable_http_service,
};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use crate::db::users::UserRow;
use crate::domain::agent_host::AgentVaults;
use crate::http::AppState;
use crate::http::auth::{require_agent, require_agent_once_received};

// Names the server's session handoffs (docs/02 §3, kb_log_session).
const DEVICE_ID: &str = "server";

type McpService = cortex_mcp::McpHttpService;

// Who an agent request acts as, put in the request's extensions by the agent-token check
// for the MCP service to read. Tool calls write as `user` with `ActorKind::Agent`.
#[derive(Clone)]
pub struct AgentContext {
    // The token's user.
    pub user: UserRow,
}

// Each user's MCP service with its sessions, made on the user's first request.
pub struct McpServices {
    services: Mutex<HashMap<String, Served>>,
    // Ends open MCP streams at shutdown, which would otherwise hold it open.
    stop: CancellationToken,
}

// A user's service and the account row it was made for.
struct Served {
    account: UserRow,
    service: McpService,
    // Ends this service's open streams once it is replaced.
    stop: CancellationToken,
}

// Whether `row` is the account `kept` was made for, as it stands. A promoted user gets a
// personal vault, and a removed name re-added is a new account (ids can be reused).
fn same_account(kept: &UserRow, row: &UserRow) -> bool {
    kept.id == row.id
        && kept.created_at == row.created_at
        && kept.vault_id == row.vault_id
        && kept.guest == row.guest
}

impl McpServices {
    pub fn new(stop: CancellationToken) -> Self {
        Self {
            services: Mutex::new(HashMap::new()),
            stop,
        }
    }

    // The admin's agents also get the GitHub mirror (docs/04 §4); others get none.
    fn for_agent(&self, context: &AgentContext, state: &AppState) -> McpService {
        let user = &context.user.name;
        let mut services = self.services.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(served) = services.get(user)
            && same_account(&served.account, &context.user)
        {
            return served.service.clone();
        }
        // A changed account starts afresh; its agents' open sessions end with the old one.
        if let Some(stale) = services.remove(user) {
            stale.stop.cancel();
        }
        let stop = self.stop.child_token();
        let service = {
            let identity = AgentIdentity {
                user: user.clone(),
                device_id: DEVICE_ID.to_owned(),
            };
            let host = AgentVaults::new(
                context.user.clone(),
                Arc::clone(&state.directory),
                Arc::clone(&state.vaults),
            );
            let mut tools = CortexMcp::new(Arc::new(host), identity, Arc::new(SystemClock));
            let github = state.github.as_ref();
            if let Some(github) = github.filter(|github| github.serves(user)) {
                tools = tools.with_github(Arc::clone(github) as Arc<dyn GitHubHost>);
            }
            // Behind a proxy the Host is the server's own name, and the bearer token, not
            // the Host, guards the route; browsers are still refused by Origin.
            let config = StreamableHttpServerConfig::default()
                .disable_allowed_hosts()
                .enforce_origin_validation()
                .with_cancellation_token(stop.clone());
            streamable_http_service(tools, config)
        };
        let served = Served {
            account: context.user.clone(),
            service: service.clone(),
            stop,
        };
        services.insert(user.clone(), served);
        service
    }
}

pub fn routes(state: AppState) -> Router<AppState> {
    // As much as the MCP service itself takes.
    let limit = StreamableHttpServerConfig::default().max_request_body_bytes;
    Router::new()
        .route("/mcp", any(serve))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_agent_once_received,
        ))
        .route_layer(middleware::from_fn_with_state(state, require_agent))
        .route_layer(DefaultBodyLimit::max(limit))
}

async fn serve(
    State(state): State<AppState>,
    Extension(context): Extension<AgentContext>,
    request: Request,
) -> Response {
    let service = state.mcp.for_agent(&context, &state);
    match service.oneshot(request).await {
        Ok(response) => response.into_response(),
        Err(never) => match never {},
    }
}
