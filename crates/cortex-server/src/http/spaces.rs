// Shared spaces (docs/06 §2, §6, §8): `POST /api/v1/spaces`, and on `/vaults/{vault_id}`
// the owner's rename, agent access, archive, delete, transfer and repository links, plus
// presence and Recent Changes for any member, the owner's with deleted pages' history too.
// Recent Changes also serve the user's own vault and, filtered to the caller's visible set, a share
// root. New routes speak camelCase.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use vault_core::{ErrorCode, VaultPath, VaultService};

use crate::domain::directory::{DeviceSession, Role};
use crate::domain::git::is_commit_id;
use crate::domain::history::{self, VisibleFiles};
use crate::domain::shares::is_share_root;
use crate::http::share_root;
use crate::http::sync::on_vault;
use crate::http::vaults::accessible;
use crate::http::{ApiError, AppState, blocking};

#[derive(Deserialize)]
pub struct NewSpace {
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    vault_id: String,
    slug: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceEdit {
    name: Option<String>,
    agent_access: Option<String>,
}

#[derive(Deserialize)]
pub struct Transfer {
    user: String,
}

// The space's linked GitHub repositories, `owner/name`; a link's body and its answer.
#[derive(Deserialize, Serialize)]
pub struct Repos {
    repos: Vec<String>,
}

#[derive(Deserialize)]
pub struct Heartbeat {
    // `null` clears it.
    path: Option<String>,
}

// `under`: a note path; only changes to it and its sub-pages.
#[derive(Deserialize)]
pub struct ChangesQuery {
    before: Option<String>,
    under: Option<String>,
    // List deletions to a member too. Apps up to 0.5.1 don't ask, as they'd call one a new page.
    #[serde(default)]
    deletions: bool,
}

#[derive(Serialize)]
pub struct Change {
    commit: String,
    at: i64,
    path: String,
    user: String,
    // The user's display name, or their user name once they have left the server.
    name: String,
    actor: String,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Json(new): Json<NewSpace>,
) -> Result<Json<Space>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let vaults = Arc::clone(&state.vaults);
    let space = blocking(move || {
        Ok(
            directory.create_space(&session.user, &new.name, |vault_id| {
                vaults.create_vault(vault_id)
            })?,
        )
    })
    .await?;
    tracing::info!(vault_id = %space.vault_id, "Space created");
    Ok(Json(Space {
        vault_id: space.vault_id,
        slug: space.slug,
        name: space.name,
    }))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(edit): Json<SpaceEdit>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || {
        directory.update_space(
            &session.user,
            &vault_id,
            edit.name.as_deref(),
            edit.agent_access.as_deref(),
        )?;
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn archive(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.archive_space(&session.user, &vault_id)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    let id = vault_id.clone();
    blocking(move || Ok(directory.delete_space(&session.user, &id)?)).await?;
    tracing::info!(%vault_id, "Space deleted; its folder is kept 30 days");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn transfer(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(transfer): Json<Transfer>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.transfer_space(&session.user, &vault_id, &transfer.user)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn link_repos(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(link): Json<Repos>,
) -> Result<Json<Repos>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let repos =
        blocking(move || Ok(directory.link_space_repos(&session.user, &vault_id, &link.repos)?))
            .await?;
    Ok(Json(Repos { repos }))
}

pub async fn unlink_repo(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path((vault_id, owner, name)): Path<(String, String, String)>,
) -> Result<Json<Repos>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let repo = format!("{owner}/{name}");
    let repos =
        blocking(move || Ok(directory.unlink_space_repo(&session.user, &vault_id, &repo)?)).await?;
    Ok(Json(Repos { repos }))
}

pub async fn presence(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(heartbeat): Json<Heartbeat>,
) -> Result<StatusCode, ApiError> {
    let path = heartbeat
        .path
        .map(|path| VaultPath::parse(&path))
        .transpose()?;
    if is_share_root(&vault_id) {
        share_root::presence(&state, &session.user, &vault_id, path).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    accessible(&state, &session, &vault_id).await?;
    state.presence.heartbeat(
        &vault_id,
        &session.user,
        path.as_ref().map(VaultPath::as_str),
    );
    Ok(StatusCode::NO_CONTENT)
}

// The files whose changes a space's member sees, each shown at its own path: those there now
// and not new at their path since the last Git commit, and the pages deleted after `joined`.
async fn visible_files(
    service: &VaultService,
    joined: Option<i64>,
) -> Result<VisibleFiles, ApiError> {
    on_vault(service, move |vault| {
        let remade = vault.uncommitted_deletions()?;
        let files = vault.sync_manifest(0, None)?.entries;
        let present = files
            .into_iter()
            .filter(|file| !file.deleted && !remade.contains(&file.path))
            .map(|file| (file.path.clone(), file.path))
            .collect();
        let mut departures = HashMap::new();
        if let Some(joined) = joined {
            departures = vault.departures()?;
            departures.retain(|path, _| VaultPath::parse(path).is_ok_and(|path| path.is_note()));
            for left in departures.values_mut().flatten() {
                // One in the second they joined may have come first.
                left.deleted &= left.at > joined;
            }
        }
        Ok(VisibleFiles {
            present,
            departures,
        })
    })
    .await
}

// When the session's user joined the space, if they are still in it.
pub(super) async fn joined(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<Option<i64>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let (user, vault_id) = (session.user.clone(), vault_id.to_owned());
    blocking(move || Ok(directory.joined(&user, &vault_id)?)).await
}

// The vault's owner sees every change; anyone else none from before a file was last missing,
// but, if asked for, that a page they could see was deleted.
pub async fn changes(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<ChangesQuery>,
) -> Result<Json<Vec<Change>>, ApiError> {
    if let Some(before) = &query.before
        && !is_commit_id(before)
    {
        return Err(ApiError::not_found("commit"));
    }
    let under = query.under.as_deref().map(VaultPath::parse).transpose()?;
    if under.as_ref().is_some_and(|path| !path.is_note()) {
        return Err(ApiError::Code(
            ErrorCode::PathInvalid,
            Some("under is a note path".to_owned()),
        ));
    }
    let changes = match is_share_root(&vault_id) {
        true => share_root::changes(&state, &session.user, &vault_id, under, query.before).await?,
        false => {
            let (vault, access) = accessible(&state, &session, &vault_id).await?;
            let visible = match access.role {
                Role::Owner => None,
                Role::Editor | Role::Viewer => {
                    let joined = match query.deletions {
                        true => joined(&state, &session, &vault_id).await?,
                        false => None,
                    };
                    Some(visible_files(&vault.service, joined).await?)
                }
            };
            let (git, root) = (Arc::clone(&state.git), vault.root.clone());
            blocking(move || {
                let under = under.as_ref().map(history::page_and_below);
                let under = under.unwrap_or_default();
                let before = query.before;
                Ok(match visible {
                    None => history::recent_changes(&git, &root, before.as_deref(), &under)?,
                    Some(visible) => {
                        history::changes_since_missing(&git, &root, before, &under, &visible)?
                    }
                })
            })
            .await?
        }
    };
    let directory = Arc::clone(&state.directory);
    let names: HashMap<String, String> = blocking(move || {
        Ok(directory
            .users()?
            .into_iter()
            .map(|user| (user.name, user.display_name))
            .collect())
    })
    .await?;
    Ok(Json(
        changes
            .into_iter()
            .map(|change| Change {
                name: names
                    .get(&change.user)
                    .cloned()
                    .unwrap_or_else(|| change.user.clone()),
                commit: change.commit,
                at: change.time,
                path: change.path,
                user: change.user,
                actor: change.actor,
            })
            .collect(),
    ))
}
