// `GET /api/v1/me`: who the device token belongs to, and whether the server can email.

use axum::Json;
use axum::extract::{Extension, State};
use serde::Serialize;

use crate::domain::directory::DeviceSession;
use crate::http::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    user: String,
    name: String,
    email: String,
    admin: bool,
    guest: bool,
    device_id: String,
    can_email: bool,
}

pub async fn get(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Json<Me> {
    let user = session.user;
    Json(Me {
        user: user.name,
        name: user.display_name,
        email: user.email,
        admin: user.admin,
        guest: user.guest,
        device_id: session.device_id,
        can_email: state.mail.is_some(),
    })
}
