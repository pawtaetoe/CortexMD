// `GET /api/v1/vaults`, and the access check every vault-scoped route makes.

use axum::Json;
use axum::extract::{Extension, State};
use serde::Serialize;

use crate::domain::directory::DeviceSession;
use crate::domain::vault_host::HostedVault;
use crate::http::{ApiError, AppState};

#[derive(Serialize)]
pub struct VaultsResponse {
    vaults: Vec<VaultEntry>,
}

#[derive(Serialize)]
struct VaultEntry {
    vault_id: String,
    role: &'static str,
    agent_access: &'static str,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Json<VaultsResponse> {
    let vaults = state
        .directory
        .vaults_of(&session.user)
        .into_iter()
        .map(|access| VaultEntry {
            vault_id: access.vault_id,
            role: access.role.as_str(),
            agent_access: access.agent_access.as_str(),
        })
        .collect();
    Json(VaultsResponse { vaults })
}

// The hosted vault `vault_id` if the session's user may open it. Any other vault answers
// `NOT_FOUND`, the same as one that doesn't exist.
pub fn accessible<'a>(
    state: &'a AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<&'a HostedVault, ApiError> {
    state
        .directory
        .access(&session.user, vault_id)
        .and_then(|_| state.vaults.get(vault_id))
        .ok_or_else(|| ApiError::not_found("vault"))
}
