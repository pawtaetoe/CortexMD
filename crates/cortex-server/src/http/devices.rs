// `/api/v1/devices` (docs/06 §3, More Devices): the caller's own live devices, revoking one
// (this one too, which signs it out), and a 10-minute code to pair another.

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    code: String,
    expires_at: i64,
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

pub async fn code(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Json<PairingCode>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let issued = blocking(move || Ok(directory.issue_pairing_code(&session.user.name)?)).await?;
    Ok(Json(PairingCode {
        code: issued.code,
        expires_at: issued.expires_at,
    }))
}
