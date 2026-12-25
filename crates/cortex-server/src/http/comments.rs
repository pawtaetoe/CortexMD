// `POST /api/v1/vaults/{vault_id}/comments?path=` (docs/01 §4; docs/06 §10): start a thread
// on a quote, reply, delete one's own comment, or resolve a thread, as one compare-and-swap
// write through the vault's writer. Open to whoever may comment there: a personal vault's
// owner, a space's owner and editors, and comment or edit shares (resolving needs edit).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vault_core::{Actor, ActorKind, CommentOp, Commented, ErrorCode, Place, Thread, VaultPath};

use crate::domain::directory::{DeviceSession, Role};
use crate::domain::shares::is_share_root;
use crate::http::share_root;
use crate::http::sync::on_vault;
use crate::http::vaults::accessible;
use crate::http::{ApiError, AppState, blocking};

#[derive(Deserialize)]
pub struct CommentQuery {
    path: String,
}

// Answers a delete that names a comment by its place in the thread, as clients from before
// comments had ids do: another delete may have moved it, so nothing is guessed. A
// `POLICY_DENIED`, whose words those clients show as they are.
const OLD_CLIENT_DELETE: &str = "Nothing was deleted, because this version is out of date. Update the app, or refresh the page, then try again.";
// Longest client-made operation id kept.
const MAX_OP_ID_CHARS: usize = 64;
// Longest comment text and quoted anchor taken. Link holders reach this too, so each
// request can only add so much to the owner's note.
const MAX_COMMENT_CHARS: usize = 20_000;
const MAX_ANCHOR_CHARS: usize = 5_000;

#[derive(Deserialize)]
pub struct CommentRequest {
    pub(crate) op: String,
    // The quoted passage a new thread is anchored on.
    pub(crate) anchor: Option<String>,
    // Which of the places showing that passage was chosen; older clients leave it out.
    pub(crate) place: Option<Place>,
    pub(crate) thread: Option<String>,
    #[serde(rename = "commentId")]
    pub(crate) comment_id: Option<String>,
    // A comment's place in its thread, which older clients send in place of its id.
    pub(crate) comment: Option<Value>,
    pub(crate) text: Option<String>,
    // The client's id for this operation, so a resend is answered as already done.
    #[serde(rename = "opId")]
    op_id: Option<String>,
}

#[derive(Serialize)]
pub struct ThreadBody {
    id: String,
    title: String,
    comments: Vec<CommentBody>,
}

#[derive(Serialize)]
pub struct CommentBody {
    id: String,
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
                    id: comment.id,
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

// `value` as given, or refused when longer than `max` characters.
fn capped(field: &str, value: Option<&String>, max: usize) -> Result<String, ApiError> {
    let value = value.ok_or_else(|| missing(field))?;
    if value.chars().count() > max {
        return Err(ApiError::Code(
            ErrorCode::PathInvalid,
            Some(format!("{field} is at most {max} characters")),
        ));
    }
    Ok(value.clone())
}

pub(crate) fn operation(request: &CommentRequest) -> Result<CommentOp, ApiError> {
    let thread = || request.thread.clone().ok_or_else(|| missing("thread"));
    let text = || capped("text", request.text.as_ref(), MAX_COMMENT_CHARS);
    Ok(match request.op.as_str() {
        "start" => CommentOp::Start {
            quote: capped("anchor", request.anchor.as_ref(), MAX_ANCHOR_CHARS)?,
            place: request.place,
            text: text()?,
        },
        "reply" => CommentOp::Reply {
            thread: thread()?,
            text: text()?,
        },
        "delete" => CommentOp::Delete {
            thread: thread()?,
            comment: match (&request.comment_id, &request.comment) {
                (Some(id), _) => id.clone(),
                (None, Some(_)) => return Err(ApiError::denied(OLD_CLIENT_DELETE)),
                (None, None) => return Err(missing("commentId")),
            },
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

// The thread as it is after the operation; `null` once it is gone. An operation sent again
// with the same `opId` isn't applied twice: it gets the answer it got the first time.
pub async fn post(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<CommentQuery>,
    Json(request): Json<CommentRequest>,
) -> Result<Json<Value>, ApiError> {
    let op = operation(&request);
    let path = VaultPath::parse(&query.path)?;
    let op_id = match request.op_id {
        Some(id) if id.is_empty() || id.chars().count() > MAX_OP_ID_CHARS => {
            return Err(ApiError::Code(
                ErrorCode::PathInvalid,
                Some(format!("opId is 1 to {MAX_OP_ID_CHARS} characters")),
            ));
        }
        id => id,
    };
    if let Some(op_id) = op_id.clone() {
        // A caller who lost access gets no cached answer either.
        reachable(&state, &session, &vault_id).await?;
        let directory = Arc::clone(&state.directory);
        let (user_id, vault) = (session.user.id, vault_id.clone());
        let done = blocking(move || Ok(directory.comment_reply(user_id, &vault, &op_id)?)).await?;
        if let Some(reply) = done {
            let reply = serde_json::from_str(&reply)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
            return Ok(Json(reply));
        }
    }
    // Refused only now, so an old client's delete that did land before still reads as done.
    let reply = apply(&state, &session, &vault_id, path, op?).await?;
    if let Some(op_id) = op_id {
        let directory = Arc::clone(&state.directory);
        let (user_id, kept) = (session.user.id, reply.to_string());
        blocking(move || Ok(directory.record_comment_reply(user_id, &vault_id, &op_id, &kept)?))
            .await?;
    }
    Ok(Json(reply))
}

// NOT_FOUND unless the caller can still open `vault_id`, as a member or through a share.
async fn reachable(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<(), ApiError> {
    match is_share_root(vault_id) {
        true => share_root::open(state, &session.user, vault_id)
            .await
            .map(drop),
        false => accessible(state, session, vault_id).await.map(drop),
    }
}

async fn apply(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
    path: VaultPath,
    op: CommentOp,
) -> Result<Value, ApiError> {
    let commented = match is_share_root(vault_id) {
        true => share_root::comment(state, &session.user, vault_id, path, op).await?,
        false => {
            let (vault, access) = accessible(state, session, vault_id).await?;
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
        Commented::Thread(thread) => thread_json(thread),
        Commented::NotYours => Err(ApiError::denied("You can only delete your own comments.")),
    }
}

// A thread as comment routes answer it; `null` once it is gone.
pub(crate) fn thread_json(thread: Option<Thread>) -> Result<Value, ApiError> {
    serde_json::to_value(thread.map(ThreadBody::from))
        .map_err(|error| ApiError::Internal(error.to_string()))
}
