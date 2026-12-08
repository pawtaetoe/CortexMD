// `/api/v1/peers` (docs/06 §11): the caller's own Peers. Another user's peer answers
// `NOT_FOUND`, like a missing one.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize};

use crate::db::peers::PeerRow;
use crate::domain::directory::DeviceSession;
use crate::domain::peers::{PeerEdit, PeerFields};
use crate::http::{ApiError, AppState, blocking};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    id: String,
    name: String,
    email: String,
    // The server user with this email, if any.
    user: Option<String>,
    github_login: Option<String>,
}

impl From<PeerRow> for Peer {
    fn from(peer: PeerRow) -> Self {
        Self {
            id: peer.id,
            name: peer.name,
            email: peer.email,
            user: peer.user,
            github_login: peer.github_login,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPeer {
    name: String,
    email: String,
    #[serde(default)]
    github_login: Option<String>,
}

impl From<NewPeer> for PeerFields {
    fn from(peer: NewPeer) -> Self {
        Self {
            name: peer.name,
            email: peer.email,
            github_login: peer.github_login,
        }
    }
}

// Any of the fields; `githubLogin: null` (or blank) clears it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPeer {
    name: Option<String>,
    email: Option<String>,
    #[serde(default, deserialize_with = "present")]
    github_login: Option<Option<String>>,
}

// A field that is present, even as `null`, is `Some`.
fn present<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

fn peers(rows: Vec<PeerRow>) -> Json<Vec<Peer>> {
    Json(rows.into_iter().map(Peer::from).collect())
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Json<Vec<Peer>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let rows = blocking(move || Ok(directory.peers(session.user.id)?)).await?;
    Ok(peers(rows))
}

pub async fn add(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Json(peer): Json<NewPeer>,
) -> Result<Json<Peer>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let row = blocking(move || Ok(directory.add_peer(session.user.id, &peer.into())?)).await?;
    Ok(Json(row.into()))
}

pub async fn edit(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(id): Path<String>,
    Json(edit): Json<EditPeer>,
) -> Result<Json<Peer>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let edit = PeerEdit {
        name: edit.name,
        email: edit.email,
        github_login: edit.github_login,
    };
    let row = blocking(move || Ok(directory.edit_peer(session.user.id, &id, &edit)?)).await?;
    Ok(Json(row.into()))
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.remove_peer(session.user.id, &id)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// Uploads device-kept peers, merged by email; answers the whole list.
pub async fn import(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Json(given): Json<Vec<NewPeer>>,
) -> Result<Json<Vec<Peer>>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let given: Vec<PeerFields> = given.into_iter().map(PeerFields::from).collect();
    let rows = blocking(move || Ok(directory.import_peers(session.user.id, &given)?)).await?;
    Ok(peers(rows))
}
