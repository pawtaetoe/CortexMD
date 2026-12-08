// `/api/v1/agent-tokens` (docs/06 §4): the caller's own agent tokens for `/mcp`. A new
// token's secret is in the create answer only.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::domain::directory::DeviceSession;
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToken {
    id: String,
    name: String,
    created_at: i64,
    last_used_at: Option<i64>,
}

#[derive(Serialize)]
pub struct CreatedToken {
    id: String,
    name: String,
    token: String,
}

#[derive(Deserialize)]
pub struct NewToken {
    name: String,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Json<Vec<AgentToken>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let tokens = blocking(move || Ok(directory.live_agent_tokens(user_id)?)).await?;
    Ok(Json(
        tokens
            .into_iter()
            .map(|token| AgentToken {
                id: token.id,
                name: token.name,
                created_at: token.created_at,
                last_used_at: token.last_used_at,
            })
            .collect(),
    ))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Json(new): Json<NewToken>,
) -> Result<Json<CreatedToken>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let created =
        blocking(move || Ok(directory.create_agent_token(&session.user.name, &new.name)?)).await?;
    tracing::info!(token_id = %created.id, "Agent token created");
    Ok(Json(CreatedToken {
        id: created.id,
        name: created.name,
        token: created.token,
    }))
}

pub async fn revoke(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let token_id = id.clone();
    blocking(move || Ok(directory.revoke_own_agent_token(user_id, &token_id)?)).await?;
    tracing::info!(token_id = %id, "Agent token revoked");
    Ok(StatusCode::NO_CONTENT)
}
