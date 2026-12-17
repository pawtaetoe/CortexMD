// `/api/v1/devices` (docs/06 §3, More Devices): the caller's own live devices, and revoking
// one (this one too, which signs it out). Another device is added by signing in on it, or
// with a code from `POST /api/v1/device-codes`, which `/device-codes/redeem` takes. The code
// shows once and is never logged.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use serde::Serialize;

use crate::domain::directory::DeviceSession;
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    device_id: String,
    name: String,
    created_at: i64,
    last_seen_at: Option<i64>,
    // The device making this request.
    current: bool,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Json<Vec<Device>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let devices = blocking(move || Ok(directory.devices_of(user_id)?)).await?;
    Ok(Json(
        devices
            .into_iter()
            .map(|device| Device {
                current: device.device_id == session.device_id,
                device_id: device.device_id,
                name: device.name,
                created_at: device.created_at,
                last_seen_at: device.last_seen_at,
            })
            .collect(),
    ))
}

// A new device code; `expires_at` in unix seconds.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDeviceCode {
    code: String,
    expires_at: i64,
}

// Makes a one-time code that signs another of the caller's devices in, replacing any open one.
pub async fn add_code(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Json<NewDeviceCode>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let made = blocking(move || Ok(directory.device_code(user_id)?)).await?;
    tracing::info!(device_id = %session.device_id, "Device code made");
    Ok(Json(NewDeviceCode {
        code: made.code,
        expires_at: made.expires_at,
    }))
}

pub async fn revoke(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(device_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let id = device_id.clone();
    blocking(move || Ok(directory.revoke_own_device(user_id, &id)?)).await?;
    tracing::info!(%device_id, "Device revoked");
    Ok(StatusCode::NO_CONTENT)
}
