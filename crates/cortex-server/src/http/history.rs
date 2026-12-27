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
use crate::domain::history::{self, HistoryPage};
use crate::domain::shares::{ShareView, is_share_root};
use crate::http::share_root::{self, HistoryView};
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

// What both routes check first: access to the vault, and a valid note path. On a share
// root, the owner's repository and path, and how the guest sees the history.
async fn target(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: &str,
) -> Result<(Arc<Git>, PathBuf, VaultPath, Option<HistoryView>), ApiError> {
    let path = VaultPath::parse(path)?;
    if is_share_root(vault_id) {
        let (git, root, owner, guest) =
            share_root::history_target(state, &session.user, vault_id, path).await?;
        return Ok((git, root, owner, Some(guest)));
    }
    let (vault, _) = accessible(state, session, vault_id).await?;
    Ok((Arc::clone(&state.git), vault.root.clone(), path, None))
}

// `bytes` as `view` shows them.
fn projected(view: &ShareView, bytes: &[u8]) -> Vec<u8> {
    view.projection()
        .project(&String::from_utf8_lossy(bytes))
        .into_bytes()
}

pub async fn page(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<Json<PageResponse>, ApiError> {
    let (git, root, path, guest) = target(&state, &session, &vault_id, &query.path).await?;
    if let Some(before) = &query.before
        && !is_commit_id(before)
    {
        return Err(ApiError::not_found("commit"));
    }
    let page = blocking(move || {
        let before = query.before.as_deref();
        Ok(match guest {
            None => history::page(&git, &root, &path, before)?,
            Some(guest) if guest.remade => HistoryPage::default(),
            Some(guest) => history::guest_page(&git, &root, &path, before, |bytes| {
                projected(&guest.view, &bytes)
            })?,
        })
    })
    .await?;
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
    let (git, root, path, guest) = target(&state, &session, &vault_id, &query.path).await?;
    if !is_commit_id(&query.commit) {
        return Err(ApiError::not_found("commit"));
    }
    let is_note = path.is_note();
    let bytes = blocking(move || {
        Ok(match guest {
            None => history::version(&git, &root, &path, &query.commit)?,
            Some(guest) if guest.remade => None,
            Some(guest) => history::guest_version(&git, &root, &path, &query.commit)?
                .map(|bytes| projected(&guest.view, &bytes)),
        })
    })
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
