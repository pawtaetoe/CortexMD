// The `/mcp` mount point (docs/02 §1, §3). `cortex-mcp`'s Streamable-HTTP service goes
// here, behind the agent-token check; until then it answers 501.

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::any;
use vault_core::{Actor, VaultService};

use crate::http::AppState;
use crate::http::auth::require_agent;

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

pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        // Mount `cortex-mcp` here: replace `any(not_implemented)` with its service.
        .route("/mcp", any(not_implemented))
        .route_layer(middleware::from_fn_with_state(state, require_agent))
}

async fn not_implemented() -> StatusCode {
    StatusCode::NOT_IMPLEMENTED
}
