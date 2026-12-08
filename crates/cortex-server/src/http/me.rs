// `GET /api/v1/me`: who the device token belongs to, and whether the server can email.
// `PATCH /api/v1/me` renames them: only the name people see, never the user name.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, State};
use serde::{Deserialize, Serialize};

use crate::db::users::UserRow;
use crate::domain::directory::DeviceSession;
use crate::http::{ApiError, AppState, blocking};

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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditMe {
    name: String,
}

fn me(state: &AppState, user: UserRow, device_id: String) -> Json<Me> {
    Json(Me {
        user: user.name,
        name: user.display_name,
        email: user.email,
        admin: user.admin,
        guest: user.guest,
        device_id,
        can_email: state.mail.is_some(),
    })
}

pub async fn get(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Json<Me> {
    me(&state, session.user, session.device_id)
}

pub async fn edit(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Json(edit): Json<EditMe>,
) -> Result<Json<Me>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user_id = session.user.id;
    let user = blocking(move || Ok(directory.rename_user(user_id, &edit.name)?)).await?;
    Ok(me(&state, user, session.device_id))
}
