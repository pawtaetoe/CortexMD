// Review threads on a page in a space or shared with the user (docs/06 §8, §10; docs/01 §4):
// answered through the server's comments route as comment operations, never as file
// pushes, so someone who may comment but not edit still can. Operations queue while the
// server doesn't answer (`CommentQueue`); a delivered one's page comes back with a sync of
// its root.

use vault_core::{ErrorCode, VaultPath};

use crate::AppState;
use crate::account_commands::{failed, session};
use crate::commands::{CommandError, CommandResult};
use crate::comment_queue::{CommentOp, Sent};
use crate::server_api::ApiError;
use crate::sides::Side;

const NOT_OPEN: &str = "That page isn’t on this device anymore.";
const CANT_COMMENT: &str = "You can’t comment on this page.";
const GONE: &str = "That comment or page isn’t there anymore. Close it and open it again.";
const NOT_SHARED: &str = "Only pages in a space or shared with you take comments this way.";
const EMPTY: &str = "Write something first.";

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

// Refuses, before anything is queued, an operation the server would: on no space or share
// root, on one only viewed, or with nothing to say.
fn check(state: &AppState, side: &Side, op: &CommentOp) -> CommandResult<()> {
    let may_comment = match side {
        Side::Space(slug) => state.spaces.space(slug).map(|space| space.writable()),
        Side::Shared(slug) => {
            let shared = state.spaces.shared().into_iter();
            shared
                .filter(|root| root.slug == *slug)
                .map(|root| root.level != "view")
                .next()
        }
        Side::Local | Side::Server => {
            return Err(CommandError::new(ErrorCode::PathInvalid, NOT_SHARED));
        }
    };
    match may_comment {
        None => Err(CommandError::new(ErrorCode::NotFound, NOT_OPEN)),
        Some(false) => Err(CommandError::new(ErrorCode::PolicyDenied, CANT_COMMENT)),
        Some(true) => match op {
            CommentOp::Start { anchor, text }
                if anchor.trim().is_empty() || text.trim().is_empty() =>
            {
                Err(CommandError::new(ErrorCode::PathInvalid, EMPTY))
            }
            CommentOp::Reply { text, .. } if text.trim().is_empty() => {
                Err(CommandError::new(ErrorCode::PathInvalid, EMPTY))
            }
            _ => Ok(()),
        },
    }
}

// Sends `op` on the page `page` of the space or share root `side`, or queues it while the
// server doesn't answer; once delivered, syncs that root so the page reads as the server
// left it.
pub async fn answer(
    state: &AppState,
    side: &Side,
    page: &VaultPath,
    op: CommentOp,
) -> CommandResult<Sent> {
    check(state, side, &op)?;
    let vault_id = state
        .spaces
        .vault_of(side)
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_OPEN))?;
    let session = session(&state.server).await?;
    let sent = state
        .comments
        .send(&session, &vault_id, page, op)
        .await
        .map_err(comment_failed)?;
    if sent == Sent::Delivered
        && let Some(syncer) = state.spaces.syncer(side)
    {
        syncer.sync_and_wait().await;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_page_shared_only_to_view_refuses_comments_in_words() {
        let error = ApiError::Code(ErrorCode::PolicyDenied, None);
        let said = serde_json::to_value(comment_failed(error)).unwrap();
        assert_eq!(
            said,
            json!({ "code": "POLICY_DENIED", "message": CANT_COMMENT })
        );
        let gone = ApiError::Code(ErrorCode::NotFound, Some("file".to_owned()));
        let said = serde_json::to_value(comment_failed(gone)).unwrap();
        assert_eq!(said, json!({ "code": "NOT_FOUND", "message": GONE }));
    }
}
