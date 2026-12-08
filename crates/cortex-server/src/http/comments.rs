// `POST /api/v1/vaults/{vault_id}/comments?path=` (docs/01 §4; docs/06 §10): start a thread
// on a quote, reply, delete one's own comment, or resolve a thread, as one compare-and-swap
// write through the vault's writer. Open to whoever may comment there: a personal vault's
// owner, a space's owner and editors, and comment or edit shares (resolving needs edit).

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use serde::{Deserialize, Serialize};
use vault_core::{Actor, ActorKind, CommentOp, Commented, ErrorCode, Thread, VaultPath};

use crate::domain::directory::{DeviceSession, Role};
use crate::domain::shares::is_share_root;
use crate::http::share_root;
use crate::http::sync::on_vault;
use crate::http::vaults::accessible;
use crate::http::{ApiError, AppState};

#[derive(Deserialize)]
pub struct CommentQuery {
    path: String,
}

#[derive(Deserialize)]
pub struct CommentRequest {
    op: String,
    // The quoted passage a new thread is anchored on.
    anchor: Option<String>,
    thread: Option<String>,
    // A comment's index in its thread, from 0.
    comment: Option<usize>,
    text: Option<String>,
}

#[derive(Serialize)]
pub struct ThreadBody {
    id: String,
    title: String,
    comments: Vec<CommentBody>,
}

#[derive(Serialize)]
pub struct CommentBody {
    writer: String,
    text: String,
}

impl From<Thread> for ThreadBody {
    fn from(thread: Thread) -> Self {
        Self {
            id: thread.id,
            title: thread.title,
            comments: thread
                .comments
                .into_iter()
                .map(|comment| CommentBody {
                    writer: comment.writer,
                    text: comment.text,
                })
                .collect(),
        }
    }
}

fn missing(field: &str) -> ApiError {
    ApiError::Code(ErrorCode::PathInvalid, Some(format!("{field} is missing")))
}

fn operation(request: CommentRequest) -> Result<CommentOp, ApiError> {
    let thread = || request.thread.clone().ok_or_else(|| missing("thread"));
    let text = || request.text.clone().ok_or_else(|| missing("text"));
    Ok(match request.op.as_str() {
        "start" => CommentOp::Start {
            quote: request.anchor.clone().ok_or_else(|| missing("anchor"))?,
            text: text()?,
        },
        "reply" => CommentOp::Reply {
            thread: thread()?,
            text: text()?,
        },
        "delete" => CommentOp::Delete {
            thread: thread()?,
            index: request.comment.ok_or_else(|| missing("comment"))?,
        },
        "resolve" => CommentOp::Resolve { thread: thread()? },
        _ => {
            return Err(ApiError::Code(
                ErrorCode::PathInvalid,
                Some("op is start, reply, delete or resolve".to_owned()),
            ));
        }
    })
}

// The thread as it is after the operation; `null` once it is gone.
pub async fn post(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<CommentQuery>,
    Json(request): Json<CommentRequest>,
) -> Result<Json<Option<ThreadBody>>, ApiError> {
    let op = operation(request)?;
    let path = VaultPath::parse(&query.path)?;
    let commented = match is_share_root(&vault_id) {
        true => share_root::comment(&state, &session.user, &vault_id, path, op).await?,
        false => {
            let (vault, access) = accessible(&state, &session, &vault_id).await?;
            if access.archived {
                return Err(ApiError::denied(
                    "This space is archived, so it's read-only.",
                ));
            }
            if access.role == Role::Viewer {
                return Err(ApiError::denied("You can only view this space."));
            }
            let actor = Actor::new(&session.user.name, ActorKind::Sync);
            let writer = session.user.name.clone();
            on_vault(&vault.service, move |vault| {
                vault.comment(&path, &op, &writer, None, &actor)
            })
            .await?
        }
    };
    match commented {
        Commented::Thread(thread) => Ok(Json(thread.map(ThreadBody::from))),
        Commented::NotYours => Err(ApiError::denied("You can only delete your own comments.")),
    }
}
