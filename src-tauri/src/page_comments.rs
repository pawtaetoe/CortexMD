// Review threads on a page in a space or shared with the user (docs/06 §8, §10; docs/01 §4):
// answered through the server's comments route as comment operations, never as file
// pushes, so someone who may comment but not edit still can. The page then comes back with
// a sync of its root.

use serde_json::{Value, json};
use vault_core::{ErrorCode, VaultPath};

use crate::AppState;
use crate::account_commands::{failed, segment, session};
use crate::commands::{CommandError, CommandResult};
use crate::server_api::{ApiError, ApiResult, ServerApi};
use crate::server_link::Session;
use crate::sides::Side;

const NOT_OPEN: &str = "That page isn’t on this device anymore.";
const CANT_COMMENT: &str = "You can’t comment on this page.";
const GONE: &str = "That comment or page isn’t there anymore. Close it and open it again.";

// One comment operation on a review thread.
#[derive(Debug, PartialEq, Eq)]
pub enum CommentOp<'a> {
    Reply { thread: &'a str, text: &'a str },
    Resolve { thread: &'a str },
}

impl CommentOp<'_> {
    fn body(&self) -> Value {
        match self {
            CommentOp::Reply { thread, text } => {
                json!({ "op": "reply", "thread": thread, "text": text })
            }
            CommentOp::Resolve { thread } => json!({ "op": "resolve", "thread": thread }),
        }
    }
}

fn comment_failed(error: ApiError) -> CommandError {
    match error {
        ApiError::Code(ErrorCode::PolicyDenied, said) => CommandError::new(
            ErrorCode::PolicyDenied,
            said.unwrap_or_else(|| CANT_COMMENT.to_owned()),
        ),
        ApiError::Code(ErrorCode::NotFound, _) => CommandError::new(ErrorCode::NotFound, GONE),
        other => failed(other),
    }
}

// `POST /api/v1/vaults/<vault_id>/comments?path=<page> { op, ... }`; the thread it answers
// with is read back by sync.
async fn send(
    api: &ServerApi,
    session: &Session,
    vault_id: &str,
    page: &VaultPath,
    op: &CommentOp<'_>,
) -> ApiResult<()> {
    let (vault, page) = (segment(vault_id), segment(page.as_str()));
    let route = format!("/api/v1/vaults/{vault}/comments?path={page}");
    api.post_done_with(session, &route, &op.body()).await
}

// Sends `op` on the page `page` of the space or share root `side`, then syncs that root so
// the page reads as the server left it.
pub async fn answer(
    state: &AppState,
    side: &Side,
    page: &VaultPath,
    op: CommentOp<'_>,
) -> CommandResult<()> {
    let vault_id = state
        .spaces
        .vault_of(side)
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_OPEN))?;
    let session = session(&state.server).await?;
    send(state.server.api(), &session, &vault_id, page, &op)
        .await
        .map_err(comment_failed)?;
    if let Some(syncer) = state.spaces.syncer(side) {
        syncer.sync_and_wait().await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::{Path, RawQuery};
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::post;

    use super::*;
    use crate::lock;
    use crate::server_api::tests::{serve, session};

    type Heard = Arc<Mutex<Vec<(String, String, Value)>>>;

    // A stand-in server taking comment operations, refusing them on `p-view`.
    async fn fake() -> (String, Heard) {
        let heard: Heard = Arc::default();
        let into = Arc::clone(&heard);
        let comments = post(
            move |Path(vault): Path<String>,
                  RawQuery(query): RawQuery,
                  axum::Json(body): axum::Json<Value>| {
                lock(&into).push((vault.clone(), query.unwrap_or_default(), body));
                async move {
                    if vault == "p-view" {
                        let body = json!({ "code": "POLICY_DENIED" });
                        return (StatusCode::FORBIDDEN, axum::Json(body)).into_response();
                    }
                    axum::Json(json!({ "id": "c1", "comments": [] })).into_response()
                }
            },
        );
        let app = Router::new().route("/api/v1/vaults/{vault}/comments", comments);
        (serve(app).await.0, heard)
    }

    #[tokio::test]
    async fn a_reply_and_a_resolve_go_as_comment_operations_on_the_page() {
        let (url, heard) = fake().await;
        let api = ServerApi::new();
        let at = session(&url);
        let page = VaultPath::parse("acme/plan.md").unwrap();
        let reply = CommentOp::Reply {
            thread: "c1",
            text: "Agreed.",
        };
        send(&api, &at, "p-0123456789ab", &page, &reply)
            .await
            .unwrap();
        send(
            &api,
            &at,
            "s-team",
            &page,
            &CommentOp::Resolve { thread: "c1" },
        )
        .await
        .unwrap();
        let heard = lock(&heard);
        assert_eq!(
            heard[0],
            (
                "p-0123456789ab".to_owned(),
                "path=acme%2Fplan%2Emd".to_owned(),
                json!({ "op": "reply", "thread": "c1", "text": "Agreed." }),
            )
        );
        assert_eq!(heard[1].2, json!({ "op": "resolve", "thread": "c1" }));
    }

    #[tokio::test]
    async fn a_page_shared_only_to_view_refuses_comments_in_words() {
        let (url, _) = fake().await;
        let page = VaultPath::parse("acme.md").unwrap();
        let op = CommentOp::Resolve { thread: "c1" };
        let error = send(&ServerApi::new(), &session(&url), "p-view", &page, &op)
            .await
            .unwrap_err();
        let said = serde_json::to_value(comment_failed(error)).unwrap();
        assert_eq!(
            said,
            json!({ "code": "POLICY_DENIED", "message": CANT_COMMENT })
        );
    }
}
