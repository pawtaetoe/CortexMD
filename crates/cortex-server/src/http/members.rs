// A space's members (docs/06 §2, §3): any member lists them; the owner adds, changes a
// role and removes. Adding an email with no account makes a guest with an invite.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::db::spaces::MemberRow;
use crate::domain::directory::{DeviceSession, DirectoryError, LoginCode};
use crate::domain::spaces::NewMember;
use crate::http::people::send_invite;
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
pub struct Member {
    user: String,
    name: String,
    email: String,
    role: String,
    guest: bool,
}

impl From<MemberRow> for Member {
    fn from(member: MemberRow) -> Self {
        Self {
            user: member.user,
            name: member.name,
            email: member.email,
            role: member.role,
            guest: member.guest,
        }
    }
}

#[derive(Deserialize)]
pub struct AddMember {
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    role: String,
}

#[derive(Serialize)]
pub struct Added {
    member: Member,
    // Only for a guest account made by this add.
    invite: Option<MemberInvite>,
}

#[derive(Serialize)]
pub struct MemberInvite {
    code: String,
    // Whether it went out by email; if not, the app shows the link to copy.
    emailed: bool,
}

#[derive(Deserialize)]
pub struct RoleChange {
    role: String,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
) -> Result<Json<Vec<Member>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let members = blocking(move || Ok(directory.members(&session.user, &vault_id)?)).await?;
    Ok(Json(members.into_iter().map(Member::from).collect()))
}

pub async fn add(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(add): Json<AddMember>,
) -> Result<Json<Added>, ApiError> {
    let new = match (add.user, add.email) {
        (Some(user), _) => NewMember::User(user),
        (None, Some(email)) => NewMember::Email {
            email,
            name: add.name,
        },
        (None, None) => return Err(DirectoryError::NoMemberGiven.into()),
    };
    let directory = Arc::clone(&state.directory);
    let owner = session.user.clone();
    let id = vault_id.clone();
    let (added, space) = blocking(move || {
        let added = directory.add_member(&owner, &id, &new, &add.role)?;
        let space = directory.space(&id)?;
        Ok((added, space))
    })
    .await?;
    tracing::info!(%vault_id, user = %added.user.name, "Member added");
    let invite = match added.invite {
        Some(code) => {
            let login = LoginCode {
                user: added.user,
                code,
            };
            let invite = send_invite(&state, login).await;
            Some(MemberInvite {
                code: invite.code,
                emailed: invite.emailed,
            })
        }
        None => {
            tell_added(&state, &added.user, &space.name, &session.user.display_name).await;
            None
        }
    };
    Ok(Json(Added {
        member: added.member.into(),
        invite,
    }))
}

pub async fn set_role(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path((vault_id, user)): Path<(String, String)>,
    Json(change): Json<RoleChange>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || {
        Ok(directory.set_member_role(&session.user, &vault_id, &user, &change.role)?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path((vault_id, user)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.remove_member(&session.user, &vault_id, &user)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// With SMTP, a short email to someone who already had an account; a failure is only logged.
async fn tell_added(state: &AppState, user: &crate::db::users::UserRow, space: &str, by: &str) {
    let Some(mail) = &state.mail else {
        return;
    };
    if let Err(error) = mail.added_to_space(user, space, by).await {
        tracing::warn!(user = %user.name, %error, "Added-to-space email failed");
    }
}
