// Review threads on a Server page, a space's or one shared with the user (docs/06 §8, §10;
// docs/01 §4): answered through the server's comments route as comment operations, never
// as file pushes, so someone who may comment but not edit still can. Operations queue while the
// server doesn't answer (`CommentQueue`); a delivered one's page comes back with a sync of
// its root.

use std::sync::Arc;

use vault_core::{ErrorCode, VaultPath};

use crate::App;
use crate::account_commands::{failed, session};
use crate::commands::{CommandError, CommandResult};
use crate::comment_queue::{CommentOp, Sent};
use crate::server_api::ApiError;
use crate::share_commands::own_vault;
use crate::sides::Side;

const NOT_OPEN: &str = "That page isn’t on this device anymore.";
const CANT_COMMENT: &str = "You can’t comment on this page.";
const GONE: &str = "That comment or page isn’t there anymore. Close it and open it again.";
const OLD_SERVER: &str = "Nothing was deleted, because your server is an older version. Update CortexMD on the server, then try again.";
// What a server from before comments had ids says to a delete, which it can't carry out.
const OLD_SERVER_SAYS: &str = "comment is missing";
const NOT_SHARED: &str = "Comments work once the page is on Server.";
const EMPTY: &str = "Write something first.";

fn comment_failed(error: ApiError) -> CommandError {
    match error {
        ApiError::Code(ErrorCode::PolicyDenied, said) => CommandError::new(
            ErrorCode::PolicyDenied,
            said.unwrap_or_else(|| CANT_COMMENT.to_owned()),
        ),
        ApiError::Code(ErrorCode::NotFound, _) => CommandError::new(ErrorCode::NotFound, GONE),
        ApiError::Code(ErrorCode::PathInvalid, Some(said)) if said == OLD_SERVER_SAYS => {
            CommandError::new(ErrorCode::PathInvalid, OLD_SERVER)
        }
        other => failed(other),
    }
}

// Refuses, before anything is queued, an operation the server would: on Local, on no space
// or share root, on one only viewed, or with nothing to say. Server is the user's own vault.
fn check(state: &App, side: &Side, op: &CommentOp) -> CommandResult<()> {
    let may_comment = match side {
        Side::Server => Some(true),
        Side::Space(slug) => state.spaces.space(slug).map(|space| space.writable()),
        Side::Shared(slug) => {
            let shared = state.spaces.shared().into_iter();
            shared
                .filter(|root| root.slug == *slug)
                .map(|root| root.level != "view")
                .next()
        }
        Side::Local => {
            return Err(CommandError::new(ErrorCode::PathInvalid, NOT_SHARED));
        }
    };
    match may_comment {
        None => Err(CommandError::new(ErrorCode::NotFound, NOT_OPEN)),
        Some(false) => Err(CommandError::new(ErrorCode::PolicyDenied, CANT_COMMENT)),
        // A blank anchor starts a thread on the whole page.
        Some(true) => match op {
            CommentOp::Start { text, .. } | CommentOp::Reply { text, .. }
                if text.trim().is_empty() =>
            {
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
    state: &App,
    side: &Side,
    page: &VaultPath,
    op: CommentOp,
) -> CommandResult<Sent> {
    check(state, side, &op)?;
    let (session, vault_id) = match side {
        Side::Server => own_vault(state).await?,
        _ => {
            let vault_id = state
                .spaces
                .vault_of(side)
                .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_OPEN))?;
            (session(&state.server).await?, vault_id)
        }
    };
    let sent = state
        .comments
        .send(&session, &vault_id, page, op)
        .await
        .map_err(comment_failed)?;
    let syncer = match side {
        Side::Server => Some(Arc::clone(&state.syncer)),
        _ => state.spaces.syncer(side),
    };
    if sent == Sent::Delivered
        && let Some(syncer) = syncer
    {
        syncer.sync_and_wait().await;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{AppPaths, EventSink, Platform, StartOptions, Stores};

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

    #[test]
    fn a_server_too_old_to_delete_by_id_is_named_as_the_problem() {
        let error = ApiError::Code(
            ErrorCode::PathInvalid,
            Some("comment is missing".to_owned()),
        );
        let said = serde_json::to_value(comment_failed(error)).unwrap();
        assert_eq!(
            said,
            json!({ "code": "PATH_INVALID", "message": OLD_SERVER })
        );
    }

    struct NoWindow;

    impl EventSink for NoWindow {
        fn emit(&self, _event: &str, _payload: serde_json::Value) {}
    }

    #[test]
    fn the_owner_may_comment_on_a_server_page_but_not_on_a_local_one() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            data_dir: dir.path().join("data"),
            cache_dir: dir.path().join("cache"),
            home: Some(dir.path().to_path_buf()),
            default_vault: dir.path().join("CortexMD"),
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let stores = Stores::in_files(&dir.path().join("data"));
        let app = App::start_with(
            paths,
            (Platform::Mobile, stores),
            Arc::new(NoWindow),
            runtime.handle().clone(),
            StartOptions::default(),
        )
        .unwrap();
        let start = |text: &str| CommentOp::Start {
            anchor: String::new(),
            text: text.to_owned(),
        };
        let refused = |side: &Side, text: &str| {
            serde_json::to_value(check(&app, side, &start(text)).unwrap_err()).unwrap()
        };

        assert!(check(&app, &Side::Server, &start("Bring chairs")).is_ok());
        assert_eq!(
            refused(&Side::Local, "Bring chairs"),
            json!({ "code": "PATH_INVALID", "message": NOT_SHARED })
        );
        assert_eq!(
            refused(&Side::Server, "  "),
            json!({ "code": "PATH_INVALID", "message": EMPTY })
        );
    }
}
