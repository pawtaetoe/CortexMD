// `/api/v1/admin/people` (docs/06 §3), the admin's only: list, invite, re-invite, make a
// guest a full user, and remove. An invite is emailed when SMTP is set; its code is always
// returned too, so the app can offer the link to copy.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::db::users::PersonRow;
use crate::domain::directory::LoginCode;
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    user: String,
    name: String,
    email: String,
    admin: bool,
    guest: bool,
    devices: i64,
    invite_pending: bool,
    created_at: i64,
}

impl From<PersonRow> for Person {
    fn from(person: PersonRow) -> Self {
        let user = person.user;
        Self {
            user: user.name,
            name: user.display_name,
            email: user.email,
            admin: user.admin,
            guest: user.guest,
            devices: person.devices,
            invite_pending: person.invite_pending,
            created_at: user.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct Invite {
    user: String,
    pub(super) code: String,
    // Whether the invite went out by email; if not, the app shows the link to copy.
    pub(super) emailed: bool,
}

#[derive(Deserialize)]
pub struct NewPerson {
    name: String,
    email: String,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Person>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let people = blocking(move || Ok(directory.people()?)).await?;
    Ok(Json(people.into_iter().map(Person::from).collect()))
}

pub async fn add(
    State(state): State<AppState>,
    Json(person): Json<NewPerson>,
) -> Result<Json<Invite>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let vaults = Arc::clone(&state.vaults);
    let login = blocking(move || {
        Ok(
            directory.add_person(&person.name, &person.email, |vault_id| {
                vaults.create_vault(vault_id)
            })?,
        )
    })
    .await?;
    tracing::info!(user = %login.user.name, "Person invited");
    Ok(Json(send_invite(&state, login).await))
}

pub async fn invite(
    State(state): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<Invite>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let login = blocking(move || Ok(directory.invite(&user)?)).await?;
    tracing::info!(user = %login.user.name, "New invite issued");
    Ok(Json(send_invite(&state, login).await))
}

pub async fn promote(
    State(state): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<Person>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let vaults = Arc::clone(&state.vaults);
    let person = blocking(move || {
        let user = directory.promote(&user, |vault_id| vaults.create_vault(vault_id))?;
        directory
            .people()?
            .into_iter()
            .find(|person| person.user.id == user.id)
            .ok_or_else(|| ApiError::not_found("person"))
    })
    .await?;
    tracing::info!(user = %person.user.name, "Made a full user");
    Ok(Json(person.into()))
}

pub async fn remove(
    State(state): State<AppState>,
    Path(user): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    let removed = blocking(move || Ok(directory.remove_user(&user)?)).await?;
    tracing::info!(user = %removed.name, "Person removed; their vault folder is kept");
    Ok(StatusCode::NO_CONTENT)
}

// Emails the invite if the server can; a failure is logged and the link is shown instead.
pub(super) async fn send_invite(state: &AppState, login: LoginCode) -> Invite {
    let emailed = match &state.mail {
        Some(mail) => match mail.invite(&login.user, &login.code).await {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(user = %login.user.name, %error, "Invite email failed");
                false
            }
        },
        None => false,
    };
    Invite {
        user: login.user.name,
        code: login.code,
        emailed,
    }
}
