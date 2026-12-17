// Password sign-in routes (docs/02 §1, Device Tokens; docs/06 §3), each answering with a
// device token as `{ user, device_id, token }`:
// - `GET /setup`: whether the server still needs its first admin.
// - `POST /setup { name, email, password, deviceName }`: makes that admin, once.
// - `POST /login { email, password, deviceName }`: one 401 for every wrong sign-in.
// - `POST /join { code, password, deviceName }`: an invite or reset code sets the password.
// - `POST /device-codes/redeem { code, deviceName }`: a device code from another of the
//   user's devices signs this one in, leaving the password as it is.
// Rate-limited per client IP, and sign-in per address too. Passwords and codes are never
// logged.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::domain::accounts::{self, AdminSignUp};
use crate::domain::client_ip::IpKey;
use crate::domain::directory::Paired;
use crate::http::sign_in::address_key;
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    needs_admin: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupRequest {
    name: String,
    email: String,
    password: String,
    #[serde(alias = "device_name")]
    device_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    email: String,
    password: String,
    #[serde(alias = "device_name")]
    device_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequest {
    code: String,
    password: String,
    #[serde(alias = "device_name")]
    device_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedeemRequest {
    code: String,
    #[serde(alias = "device_name")]
    device_name: String,
}

// Snake case, as `/pair` answered before it.
#[derive(Serialize)]
pub struct DeviceGrant {
    user: String,
    device_id: String,
    token: String,
}

impl From<Paired> for DeviceGrant {
    fn from(paired: Paired) -> Self {
        Self {
            user: paired.user,
            device_id: paired.device_id,
            token: paired.token,
        }
    }
}

pub async fn setup_status(State(state): State<AppState>) -> Result<Json<SetupStatus>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let needs_admin = blocking(move || Ok(directory.needs_admin()?)).await?;
    Ok(Json(SetupStatus { needs_admin }))
}

pub async fn set_up(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<SetupRequest>,
) -> Result<Json<DeviceGrant>, ApiError> {
    limit_ip(&state, &headers, socket)?;
    let vaults = Arc::clone(&state.vaults);
    let admin = AdminSignUp {
        name: request.name,
        email: request.email,
        password: request.password,
        device_name: request.device_name,
    };
    let paired = accounts::set_up(
        Arc::clone(&state.directory),
        &state.passwords,
        admin,
        move |vault_id| vaults.create_vault(vault_id),
    )
    .await?;
    tracing::info!(device_id = %paired.device_id, "Admin set up from the app");
    Ok(Json(paired.into()))
}

pub async fn log_in(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Json<DeviceGrant>, ApiError> {
    let now = Instant::now();
    let ip = IpKey::of(state.proxy.client_ip(&headers, socket));
    state
        .login_ip_limit
        .check(ip, now)
        .map_err(ApiError::RateLimited)?;
    // An address too long for mail has no account; it is answered without being counted.
    if let Some(address) = address_key(&request.email) {
        state
            .login_address_limit
            .check(address, now)
            .map_err(ApiError::RateLimited)?;
    }
    let paired = accounts::log_in(
        Arc::clone(&state.directory),
        &state.passwords,
        request.email,
        request.password,
        request.device_name,
    )
    .await
    .inspect_err(|_| tracing::info!("Sign-in refused"))?;
    tracing::info!(device_id = %paired.device_id, "Signed in");
    Ok(Json(paired.into()))
}

pub async fn join(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<JoinRequest>,
) -> Result<Json<DeviceGrant>, ApiError> {
    limit_ip(&state, &headers, socket)?;
    let paired = accounts::join(
        Arc::clone(&state.directory),
        &state.passwords,
        request.code,
        request.password,
        request.device_name,
    )
    .await?;
    tracing::info!(device_id = %paired.device_id, "Joined with a code; password set");
    Ok(Json(paired.into()))
}

// Shares `/join`'s per-IP limit, so guessing codes on either route counts against one budget.
pub async fn redeem_device_code(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<RedeemRequest>,
) -> Result<Json<DeviceGrant>, ApiError> {
    limit_ip(&state, &headers, socket)?;
    let directory = Arc::clone(&state.directory);
    let paired =
        blocking(move || Ok(directory.redeem_device_code(&request.code, &request.device_name)?))
            .await
            .inspect_err(|_| tracing::info!("Device code refused"))?;
    tracing::info!(device_id = %paired.device_id, "Device added with a code");
    Ok(Json(paired.into()))
}

// Setup, join and device-code attempts per client IP.
fn limit_ip(state: &AppState, headers: &HeaderMap, socket: SocketAddr) -> Result<(), ApiError> {
    let key = IpKey::of(state.proxy.client_ip(headers, socket));
    state
        .join_limit
        .check(key, Instant::now())
        .map_err(ApiError::RateLimited)
}
