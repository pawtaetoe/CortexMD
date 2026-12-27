// `GET /api/v1/vaults`, and the access checks every vault-scoped route makes.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Query, State};
use serde::{Deserialize, Serialize};
use vault_core::{Vault, VaultError};

use crate::domain::directory::{AgentAccess, DeviceSession, Role, VaultAccess, VaultKind};
use crate::domain::shares::{self, Level};
use crate::domain::vault_host::HostedVault;
use crate::http::{ApiError, AppState, blocking};

// The kind `/vaults` gives a page shared with the caller.
const SHARED_KIND: &str = "shared";

// `marker`: the one that came with the caller's last list.
#[derive(Deserialize)]
pub struct ListQuery {
    marker: Option<String>,
}

// `marker` is sent back with the next request. `marker_known` false says this server may have
// lost what the caller's last list had and this one lacks.
#[derive(Serialize)]
pub struct VaultsResponse {
    vaults: Vec<VaultEntry>,
    marker: Option<String>,
    marker_known: bool,
}

// Snake_case like the rest of `/vaults` and sync.
#[derive(Serialize)]
struct VaultEntry {
    vault_id: String,
    kind: &'static str,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    slug: Option<String>,
    role: &'static str,
    agent_access: &'static str,
    archived: bool,
    // Who shared a share root, by the name people see.
    #[serde(skip_serializing_if = "Option::is_none")]
    sharer: Option<String>,
    // A space's linked GitHub repositories, `owner/name`, in the order they were linked.
    #[serde(skip_serializing_if = "Option::is_none")]
    repos: Option<Vec<String>>,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Query(query): Query<ListQuery>,
) -> Result<Json<VaultsResponse>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user = session.user.clone();
    let (vaults, mut repos) = blocking(move || {
        Ok((
            directory.vaults_of(&user)?,
            directory.space_repos_of(&user)?,
        ))
    })
    .await?;
    let mut vaults: Vec<VaultEntry> = vaults
        .into_iter()
        .map(|access| VaultEntry {
            repos: (access.kind == VaultKind::Space)
                .then(|| repos.remove(&access.vault_id).unwrap_or_default()),
            vault_id: access.vault_id,
            kind: access.kind.as_str(),
            name: access.name,
            slug: access.slug,
            role: access.role.as_str(),
            agent_access: access.agent_access.as_str(),
            archived: access.archived,
            sharer: None,
        })
        .collect();
    let roots = shares::roots_of(&state.directory, &state.vaults, &session.user).await?;
    vaults.extend(roots.into_iter().map(|root| VaultEntry {
        vault_id: root.grant.share_vault_id(),
        kind: SHARED_KIND,
        name: root.title,
        slug: Some(root.slug),
        role: root.level.as_str(),
        agent_access: match root.level {
            Level::Edit => AgentAccess::ReadWrite.as_str(),
            Level::View | Level::Comment => AgentAccess::ReadOnly.as_str(),
        },
        archived: false,
        sharer: Some(root.grant.owner.display_name),
        repos: None,
    }));
    // Read last, so it is never older than a vault in the list.
    let directory = Arc::clone(&state.directory);
    let (marker, marker_known) =
        blocking(move || Ok(directory.list_marker(query.marker.as_deref())?)).await?;
    Ok(Json(VaultsResponse {
        vaults,
        marker,
        marker_known,
    }))
}

// Every vault the session's user can open.
pub async fn vaults_of(
    state: &AppState,
    session: &DeviceSession,
) -> Result<Vec<VaultAccess>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let user = session.user.clone();
    blocking(move || Ok(directory.vaults_of(&user)?)).await
}

// The hosted vault `vault_id` and the session user's access, if they may open it. Any
// other vault answers `NOT_FOUND`, the same as one that doesn't exist.
pub async fn accessible(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<(Arc<HostedVault>, VaultAccess), ApiError> {
    let directory = Arc::clone(&state.directory);
    let user = session.user.clone();
    let id = vault_id.to_owned();
    let access = blocking(move || Ok(directory.access(&user, &id)?))
        .await?
        .ok_or_else(|| ApiError::not_found("vault"))?;
    let vault = state
        .vaults
        .get_or_open(vault_id)
        .await
        .ok_or_else(|| ApiError::not_found("vault"))?;
    Ok((vault, access))
}

// `accessible`, for a change to the vault: refused to a viewer and in an archived space.
pub async fn writable(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<Arc<HostedVault>, ApiError> {
    let (vault, access) = accessible(state, session, vault_id).await?;
    check_writable(&access)?;
    Ok(vault)
}

fn check_writable(access: &VaultAccess) -> Result<(), ApiError> {
    if access.archived {
        return Err(ApiError::denied(
            "This space is archived, so it's read-only.",
        ));
    }
    if access.role == Role::Viewer {
        return Err(ApiError::denied("You can only view this space."));
    }
    Ok(())
}

// `work`, a change to `vault`, on its thread. The sign-in and access are checked there, right
// before it, as either may have ended while the request was received or waited its turn.
pub async fn change<T: Send + 'static>(
    state: &AppState,
    session: &DeviceSession,
    vault: &HostedVault,
    work: impl FnOnce(&mut Vault) -> Result<T, VaultError> + Send + 'static,
) -> Result<T, ApiError> {
    let directory = Arc::clone(&state.directory);
    let (session, vault_id) = (session.clone(), vault.vault_id.clone());
    vault
        .service
        .run(move |vault| {
            directory.check_signed_in(&session)?;
            let access = directory
                .access(&session.user, &vault_id)?
                .ok_or_else(|| ApiError::not_found("vault"))?;
            check_writable(&access)?;
            Ok(work(vault)?)
        })
        .await
        .map_err(|_| ApiError::Internal("the vault thread stopped".to_owned()))?
}
