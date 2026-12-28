// `/api/v1/vaults/{vault_id}/sync/...` (docs/02 §4): the manifest, file transfers, deletes
// and moves. Each parses, checks access and hands over to `vault-core` on the vault thread.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use vault_core::{
    Actor, ActorKind, BASE_HASH_HEADER, Base, CONTENT_SHA256_HEADER, ErrorCode, Manifest,
    MoveRequest, PushReply, RevHash, SEQ_HEADER, Vault, VaultError, VaultPath, VaultService,
    sync_upload_dir,
};

use crate::domain::directory::{DeviceSession, Role};
use crate::domain::shares::is_share_root;
use crate::http::share_root;
use crate::http::spaces::joined;
use crate::http::vaults::{accessible, change, writable};
use crate::http::{ApiError, AppState, blocking};

// The largest upload `PUT .../sync/file` takes: a 100 MB attachment with room to spare.
pub const UPLOAD_LIMIT: usize = 110 * 1024 * 1024;

#[derive(Deserialize)]
pub struct ManifestQuery {
    since: i64,
    epoch: Option<String>,
    // `1` from an app that follows renames only in case as moves.
    #[serde(default)]
    case_moves: u8,
    // The newest versions an app synced, as `<seq>-<hash>.<seq>-<hash>`, to hear whether the log
    // lost one (`base_lost`).
    newest: Option<String>,
}

impl ManifestQuery {
    fn newest(&self) -> Result<Vec<Base>, ApiError> {
        let parse = |base: &str| {
            let (seq, hash) = base.split_once('-')?;
            Some(Base {
                hash: RevHash::parse(hash)?,
                seq: seq.parse().ok()?,
            })
        };
        let newest = self.newest.iter().flat_map(|newest| newest.split('.'));
        newest
            .map(|base| parse(base).ok_or_else(|| bad_request("newest isn't a list of versions")))
            .collect()
    }
}

#[derive(Deserialize)]
pub struct FileQuery {
    path: String,
}

// Runs `work` on the vault thread; `change` is for work that changes the vault.
pub(super) async fn on_vault<T: Send + 'static>(
    service: &VaultService,
    work: impl FnOnce(&mut Vault) -> Result<T, VaultError> + Send + 'static,
) -> Result<T, ApiError> {
    service
        .run(work)
        .await
        .map_err(|_| ApiError::Internal("the vault thread stopped".to_owned()))?
        .map_err(ApiError::from)
}

pub async fn manifest(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<ManifestQuery>,
) -> Result<Json<Manifest>, ApiError> {
    // A guest isn't told of `base_lost`: their hashes aren't the log's.
    if is_share_root(&vault_id) {
        return Ok(Json(
            share_root::manifest(&state, &session.user, &vault_id).await?,
        ));
    }
    let (vault, access) = accessible(&state, &session, &vault_id).await?;
    let newest = query.newest()?;
    // Only the owner is told the names of pages gone before they joined.
    let joined_at = match access.role {
        Role::Owner => None,
        Role::Editor | Role::Viewer => {
            let joined_at = joined(&state, &session, &vault_id).await?;
            Some(joined_at.ok_or_else(|| ApiError::not_found("vault"))?)
        }
    };
    let mut manifest = on_vault(&vault.service, move |vault| {
        let (since, epoch) = (query.since, query.epoch.as_deref());
        match joined_at {
            Some(at) => vault.sync_manifest_joined(since, epoch, &newest, at),
            None => vault.sync_manifest_after(since, epoch, &newest),
        }
    })
    .await?;
    if query.case_moves != 1 {
        manifest.drop_case_moves();
    }
    Ok(Json(manifest))
}

pub async fn get_file(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<FileQuery>,
) -> Result<Response, ApiError> {
    let file = match is_share_root(&vault_id) {
        true => {
            let path = VaultPath::parse(&query.path)?;
            share_root::get_file(&state, &session.user, &vault_id, path).await?
        }
        false => {
            let (vault, _) = accessible(&state, &session, &vault_id).await?;
            let path = VaultPath::parse(&query.path)?;
            on_vault(&vault.service, move |vault| vault.sync_file(&path)).await?
        }
    };
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            HeaderName::from_static(CONTENT_SHA256_HEADER),
            value(file.hash.as_str())?,
        ),
        (
            HeaderName::from_static(SEQ_HEADER),
            value(&file.seq.to_string())?,
        ),
    ];
    Ok((headers, file.bytes).into_response())
}

// The body goes to a file under `.cortex/uploads` first, so a broken upload leaves nothing
// in the vault, and is only taken when it matches `X-Content-Sha256`.
pub async fn put_file(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<FileQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<PushReply>, ApiError> {
    // Checked first, so a stranger's upload is refused before it is received.
    let vault = match is_share_root(&vault_id) {
        true => share_root::open(&state, &session.user, &vault_id)
            .await?
            .into_hosted(),
        false => writable(&state, &session, &vault_id).await?,
    };
    let path = VaultPath::parse(&query.path)?;
    let expected = hash_header(&headers, CONTENT_SHA256_HEADER)?
        .ok_or_else(|| bad_request("X-Content-Sha256 is missing"))?;
    let base = hash_header(&headers, BASE_HASH_HEADER)?;
    let upload = Upload::receive(&vault.root, body).await?;
    let bytes = blocking(move || upload.verified(&expected)).await?;
    // Both ways of storing it check the sender again, as receiving may have taken long.
    if is_share_root(&vault_id) {
        let reply = share_root::put_file(&state, &session, &vault_id, path, bytes, base).await?;
        return Ok(Json(reply));
    }
    let directory = Arc::clone(&state.directory);
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let pushed = change(&state, &session, &vault, move |vault| {
        match vault.sync_push(&path, &bytes, base.as_ref(), &actor) {
            // No guest can see what it would put in code.
            Err(VaultError::Conflict { .. })
                if path.is_note() && !directory.guests_see(&vault_id, vault, &path) =>
            {
                vault.sync_push_unshared(&path, &bytes, base.as_ref(), &actor)
            }
            pushed => pushed,
        }
    })
    .await?;
    Ok(Json(PushReply::from(&pushed)))
}

pub async fn delete_file(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<FileQuery>,
    headers: HeaderMap,
) -> Result<Json<PushReply>, ApiError> {
    if is_share_root(&vault_id) {
        let path = VaultPath::parse(&query.path)?;
        let base = hash_header(&headers, BASE_HASH_HEADER)?
            .ok_or_else(|| bad_request("X-Base-Hash is missing"))?;
        let reply = share_root::delete_file(&state, &session, &vault_id, path, base).await?;
        return Ok(Json(reply));
    }
    let vault = writable(&state, &session, &vault_id).await?;
    let path = VaultPath::parse(&query.path)?;
    let base = hash_header(&headers, BASE_HASH_HEADER)?
        .ok_or_else(|| bad_request("X-Base-Hash is missing"))?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let pushed = change(&state, &session, &vault, move |vault| {
        vault.sync_delete(&path, &base, &actor)
    })
    .await?;
    Ok(Json(PushReply::from(&pushed)))
}

pub async fn move_file(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(request): Json<MoveRequest>,
) -> Result<Json<PushReply>, ApiError> {
    if is_share_root(&vault_id) {
        let from = VaultPath::parse(&request.from)?;
        let to = VaultPath::parse(&request.to)?;
        let reply = share_root::move_file(&state, &session, &vault_id, from, to).await?;
        return Ok(Json(reply));
    }
    let vault = writable(&state, &session, &vault_id).await?;
    let from = VaultPath::parse(&request.from)?;
    let to = VaultPath::parse(&request.to)?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let pushed = change(&state, &session, &vault, move |vault| {
        vault.sync_move(&from, &to, &actor)
    })
    .await?;
    Ok(Json(PushReply::from(&pushed)))
}

// An upload in `.cortex/uploads`, removed however the request ends.
struct Upload(PathBuf);

impl Upload {
    // Streams `body` to disk, refusing it past `UPLOAD_LIMIT`.
    async fn receive(root: &std::path::Path, body: Body) -> Result<Self, ApiError> {
        let dir = sync_upload_dir(root);
        let mut name = [0u8; 16];
        getrandom::fill(&mut name).map_err(|error| ApiError::Internal(error.to_string()))?;
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let upload = Self(dir.join(name));
        let file = {
            let path = upload.0.clone();
            blocking(move || {
                fs::create_dir_all(&dir).map_err(io_error)?;
                fs::File::create(&path).map_err(io_error)
            })
            .await?
        };
        let mut file = Some(file);
        let mut received = 0usize;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| bad_request(&error.to_string()))?;
            received += chunk.len();
            if received > UPLOAD_LIMIT {
                return Err(ApiError::Code(
                    ErrorCode::TooLarge,
                    Some("uploads are limited to 110 MB".to_owned()),
                ));
            }
            let mut open = file
                .take()
                .ok_or_else(|| ApiError::Internal("upload closed".to_owned()))?;
            file = Some(
                blocking(move || {
                    open.write_all(&chunk).map_err(io_error)?;
                    Ok(open)
                })
                .await?,
            );
        }
        Ok(upload)
    }

    // The upload's bytes, if their SHA-256 is `expected`.
    fn verified(self, expected: &RevHash) -> Result<Vec<u8>, ApiError> {
        let bytes = fs::read(&self.0).map_err(io_error)?;
        if &RevHash::of(&bytes) != expected {
            return Err(bad_request("the body doesn't match X-Content-Sha256"));
        }
        Ok(bytes)
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn hash_header(headers: &HeaderMap, name: &str) -> Result<Option<RevHash>, ApiError> {
    let Some(value) = headers.get(name) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        .and_then(RevHash::parse)
        .map(Some)
        .ok_or_else(|| bad_request(&format!("{name} isn't a SHA-256")))
}

fn value(text: &str) -> Result<HeaderValue, ApiError> {
    HeaderValue::from_str(text).map_err(|error| ApiError::Internal(error.to_string()))
}

fn bad_request(message: &str) -> ApiError {
    ApiError::Code(ErrorCode::PathInvalid, Some(message.to_owned()))
}

fn io_error(error: std::io::Error) -> ApiError {
    ApiError::Vault(VaultError::Io(error))
}
