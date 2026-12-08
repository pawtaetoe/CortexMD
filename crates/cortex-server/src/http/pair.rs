// `POST /api/v1/pair`: a one-time pairing, invite or sign-in code and a device name for a
// device token (docs/02 §1, Device Tokens). Rate-limited per client IP.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::domain::client_ip::IpKey;
use crate::http::{ApiError, AppState, blocking};

#[derive(Deserialize)]
pub struct PairRequest {
    code: String,
    // Also taken as `deviceName`, the camelCase the Phase 7 routes use.
    #[serde(alias = "deviceName")]
    device_name: String,
}

#[derive(Serialize)]
pub struct PairResponse {
    user: String,
    device_id: String,
    token: String,
}

pub async fn pair(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<PairRequest>,
) -> Result<Json<PairResponse>, ApiError> {
    let key = IpKey::of(state.proxy.client_ip(&headers, socket));
    state
        .pair_limit
        .check(key, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let directory = Arc::clone(&state.directory);
    let paired = blocking(move || Ok(directory.pair(&request.code, &request.device_name)?)).await?;
    tracing::info!(device_id = %paired.device_id, "Device paired");
    Ok(Json(PairResponse {
        user: paired.user,
        device_id: paired.device_id,
        token: paired.token,
    }))
}
