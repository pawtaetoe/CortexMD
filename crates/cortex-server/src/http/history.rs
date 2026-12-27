// `GET /api/v1/vaults/{vault_id}/history?path=&before=` and `.../history/blob?path=&commit=`:
// a note's Git history, 50 commits a page, and its bytes at one commit (docs/02 §1).

use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use vault_core::{VaultError, VaultPath, VaultService};

use crate::domain::directory::{DeviceSession, Role};
use crate::domain::git::{Git, is_commit_id};
use crate::domain::history::{self, HistoryPage, HistoryView};
use crate::domain::shares::{ShareView, is_share_root};
use crate::http::share_root;
use crate::http::sync::on_vault;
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

// What both routes check first: access to the vault, and a valid note path. With how the
// caller sees the history, unless they are the vault's owner, who sees all of it. On a share
// root, the repository and path are the owner's.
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
    let (vault, access) = accessible(state, session, vault_id).await?;
    let seen = match access.role {
        Role::Owner => None,
        Role::Editor | Role::Viewer => Some(HistoryView {
            projected: None,
            earlier: only_earlier(&vault.service, path.clone()).await?,
        }),
    };
    Ok((Arc::clone(&state.git), vault.root.clone(), path, seen))
}

// Whether Git's whole history of `path` is an earlier file's.
async fn only_earlier(service: &VaultService, path: VaultPath) -> Result<bool, ApiError> {
    on_vault(service, move |vault| match vault.read(&path) {
        Ok(_) => Ok(vault.uncommitted_deletions()?.contains(path.as_str())),
        Err(VaultError::NotFound(_)) => Ok(true),
        Err(error) => Err(error),
    })
    .await
}

// `bytes` as `view` shows them, or as they are without one.
fn projected(view: Option<&ShareView>, bytes: Vec<u8>) -> Vec<u8> {
    match view {
        Some(view) => view
            .projection()
            .project(&String::from_utf8_lossy(&bytes))
            .into_bytes(),
        None => bytes,
    }
}

pub async fn page(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<Json<PageResponse>, ApiError> {
    let (git, root, path, seen) = target(&state, &session, &vault_id, &query.path).await?;
    if let Some(before) = &query.before
        && !is_commit_id(before)
    {
        return Err(ApiError::not_found("commit"));
    }
    let page = blocking(move || {
        let before = query.before.as_deref();
        Ok(match seen {
            None => history::page(&git, &root, &path, before)?,
            Some(seen) if seen.earlier => HistoryPage::default(),
            Some(seen) => history::page_since_missing(&git, &root, &path, before, |bytes| {
                projected(seen.projected.as_ref(), bytes)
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
    let (git, root, path, seen) = target(&state, &session, &vault_id, &query.path).await?;
    if !is_commit_id(&query.commit) {
        return Err(ApiError::not_found("commit"));
    }
    let is_note = path.is_note();
    let bytes = blocking(move || {
        Ok(match seen {
            None => history::version(&git, &root, &path, &query.commit)?,
            Some(seen) if seen.earlier => None,
            Some(seen) => history::version_since_missing(&git, &root, &path, &query.commit)?
                .map(|bytes| projected(seen.projected.as_ref(), bytes)),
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
