// `GET /api/v1/vaults/{vault_id}/history?path=&before=` and `.../history/blob?path=&commit=`:
// a note's Git history, 50 commits a page, and its bytes at one commit (docs/02 §1).

use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use vault_core::VaultPath;

use crate::domain::directory::DeviceSession;
use crate::domain::git::{Git, is_commit_id};
use crate::domain::history;
use crate::http::vaults::accessible;
use crate::http::{ApiError, AppState, blocking};

#[derive(Deserialize)]
pub struct PageQuery {
    path: String,
    before: Option<String>,
}

#[derive(Deserialize)]
pub struct BlobQuery {
    path: String,
    commit: String,
}

#[derive(Serialize)]
pub struct PageResponse {
    entries: Vec<Entry>,
    next_before: Option<String>,
}

#[derive(Serialize)]
struct Entry {
    commit: String,
    time: i64,
    author: String,
    // The note's `rev_hash` at that commit; `null` where the commit deleted it.
    hash: Option<String>,
}

// What both routes check first: access to the vault, and a valid note path.
async fn target(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: &str,
) -> Result<(Arc<Git>, PathBuf, VaultPath), ApiError> {
    let (vault, _) = accessible(state, session, vault_id).await?;
    let path = VaultPath::parse(path)?;
    Ok((Arc::clone(&state.git), vault.root.clone(), path))
}

pub async fn page(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<Json<PageResponse>, ApiError> {
    let (git, root, path) = target(&state, &session, &vault_id, &query.path).await?;
    if let Some(before) = &query.before
        && !is_commit_id(before)
    {
        return Err(ApiError::not_found("commit"));
    }
    let page =
        blocking(move || Ok(history::page(&git, &root, &path, query.before.as_deref())?)).await?;
    Ok(Json(PageResponse {
        entries: page
            .entries
            .into_iter()
            .map(|version| Entry {
                commit: version.commit,
                time: version.time,
                author: version.author,
                hash: version.hash.map(|hash| hash.as_str().to_owned()),
            })
            .collect(),
        next_before: page.next_before,
    }))
}

pub async fn blob(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<BlobQuery>,
) -> Result<Response, ApiError> {
    let (git, root, path) = target(&state, &session, &vault_id, &query.path).await?;
    if !is_commit_id(&query.commit) {
        return Err(ApiError::not_found("commit"));
    }
    let is_note = path.is_note();
    let bytes = blocking(move || Ok(history::version(&git, &root, &path, &query.commit)?))
        .await?
        .ok_or_else(|| ApiError::not_found("that version"))?;
    let content_type = if is_note {
        "text/markdown; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        bytes,
    )
        .into_response())
}
