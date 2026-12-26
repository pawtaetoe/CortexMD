// `/s/<link>/api/comments*`: link holders' comments, and which of them a browser's author
// key may delete.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use vault_core::{
    CommentOp, Commented, Envelope, ErrorCode, Thread, VaultPath, is_derived_comment_id,
    review_threads,
};

use super::api::{PathQuery, actor, answer, path_of};
use super::{Asking, Linked, Use, linked};
use crate::domain::links::{is_link_writer, link_writer};
use crate::domain::shares::Level;
use crate::http::comments::{CommentRequest, operation, thread_json};
use crate::http::share_root::{guest_error, link_text, need, owner_note};
use crate::http::{ApiError, AppState, blocking};

// Hex characters in a browser's author key for a link: 128 bits.
const AUTHOR_KEY_CHARS: usize = 32;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkComment {
    #[serde(flatten)]
    request: CommentRequest,
    author_key: Option<String>,
    display_name: Option<String>,
}

// A browser's author key, lower-cased: 32 hex characters.
fn author_key(key: Option<&str>) -> Result<String, Response> {
    match key {
        Some(key)
            if key.len() == AUTHOR_KEY_CHARS && key.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Ok(key.to_ascii_lowercase())
        }
        _ => Err(ApiError::Code(
            ErrorCode::PathInvalid,
            Some(format!("authorKey is {AUTHOR_KEY_CHARS} hex characters")),
        )
        .into_response()),
    }
}

// Comments from before ids were kept against their words alone, and a removed link took its
// keys with it, so a match can't rule out another guest who said the same.
const UNPROVED_COMMENT: &str = "Nothing was deleted, because this comment is too old to tell who wrote it. Ask the page's owner to resolve its thread.";

fn not_yours() -> Response {
    ApiError::denied("You can only delete your own comments.").into_response()
}

// `POST api/comments?path=`: a comment operation, as the device route, by a link holder.
// Commenting needs a comment or write link, resolving a write link. A new comment's
// author key is kept as a hash against it, and only that key may delete it.
pub async fn comment(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
    Json(posted): Json<LinkComment>,
) -> Response {
    let thread = async {
        let linked = linked(&state, &asking, Use::Counted).await?;
        let op = operation(&posted.request).map_err(IntoResponse::into_response)?;
        let path = path_of(&query.path)?;
        let writer = link_writer(posted.display_name.as_deref());
        let link_id = linked.link().link_id.clone();
        match op {
            CommentOp::Resolve { .. } => {
                let commented = apply(&state, &linked, path, op, writer, Level::Edit).await?;
                Ok(commented)
            }
            CommentOp::Start { .. } | CommentOp::Reply { .. } => {
                let key = author_key(posted.author_key.as_deref())?;
                let last = matches!(op, CommentOp::Reply { .. });
                let thread = apply(&state, &linked, path, op, writer, Level::Comment).await?;
                let made = thread.as_ref().and_then(|thread| {
                    let comment = match last {
                        true => thread.comments.last(),
                        false => thread.comments.first(),
                    }?;
                    Some(comment.id.clone())
                });
                if let Some(made) = made {
                    let directory = Arc::clone(&state.directory);
                    blocking(move || Ok(directory.keep_comment_key(&link_id, &made, &key)?))
                        .await
                        .map_err(IntoResponse::into_response)?;
                }
                Ok(thread)
            }
            CommentOp::Delete { thread, comment } => {
                let key = author_key(posted.author_key.as_deref())?;
                delete(&state, &linked, path, (thread, comment), key).await
            }
        }
    }
    .await;
    match thread {
        Ok(thread) => match thread_json(thread) {
            Ok(thread) => Json(thread).into_response(),
            Err(error) => error.into_response(),
        },
        Err(answer) => answer,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asker {
    author_key: Option<String>,
}

#[derive(Serialize)]
pub struct OwnComments {
    ids: Vec<String>,
}

// `POST api/comments/mine?path= { authorKey }`: the ids of the page's comments that key may
// delete through this link. A POST, as the key is a secret and must stay out of addresses.
pub async fn own_comments(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
    Json(asker): Json<Asker>,
) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            let key = author_key(asker.author_key.as_deref())?;
            let path = path_of(&query.path)?;
            let provable = linked
                .run(&state, move |vault, view| {
                    let owner = owner_note(view, &path)?;
                    need(view, owner.as_str(), Level::Comment)?;
                    let (bytes, _) = vault
                        .read(&owner)
                        .map_err(|error| guest_error(error, path.as_str()))?;
                    let text = link_text(&bytes);
                    let threads = Envelope::split(&text).review.map(review_threads);
                    Ok(provable_ids(&threads.unwrap_or_default()))
                })
                .await?;
            let directory = Arc::clone(&state.directory);
            let link_id = linked.link().link_id.clone();
            let ids = blocking(move || Ok(directory.own_comments(&link_id, provable, &key)?))
                .await
                .map_err(IntoResponse::into_response)?;
            Ok(OwnComments { ids })
        }
        .await,
    )
}

// The ids of link holders' comments an author key can prove, as `delete` judges them: not one
// from before ids, nor one repeated in its thread by a hand edit.
fn provable_ids(threads: &[Thread]) -> Vec<String> {
    let mut ids = Vec::new();
    for Thread { comments, .. } in threads {
        for said in comments {
            let alone = comments.iter().filter(|other| other.id == said.id).count() == 1;
            if alone && is_link_writer(&said.writer) && !is_derived_comment_id(&said.id) {
                ids.push(said.id.clone());
            }
        }
    }
    ids
}

// Applies comment operation `op` on guest note `path` as `writer`, at `needed` or above.
async fn apply(
    state: &AppState,
    linked: &Linked,
    path: VaultPath,
    op: CommentOp,
    writer: String,
    needed: Level,
) -> Result<Option<Thread>, Response> {
    let guest = path.as_str().to_owned();
    let commented = linked
        .run_checked(state, &guest, move |vault, view| {
            let owner = owner_note(view, &path)?;
            need(view, owner.as_str(), needed)?;
            vault
                .comment(
                    &owner,
                    &op,
                    &writer,
                    Some(&view.projection()),
                    &actor(&writer),
                )
                .map_err(|error| guest_error(error, path.as_str()))
        })
        .await?;
    match commented {
        Commented::Thread(thread) => Ok(thread),
        Commented::NotYours => Err(not_yours()),
    }
}

// Deletes comment `comment` (its id) of thread `thread` when it was made through this link
// with `key`; the thread as it is when the comment is already gone.
async fn delete(
    state: &AppState,
    linked: &Linked,
    path: VaultPath,
    (thread, comment): (String, String),
    key: String,
) -> Result<Option<Thread>, Response> {
    let (asked, id) = (path.clone(), thread.clone());
    let found = linked
        .run(state, move |vault, view| {
            let owner = owner_note(view, &asked)?;
            need(view, owner.as_str(), Level::Comment)?;
            vault
                .comment_thread(&owner, &id, Some(&view.projection()))
                .map_err(|error| guest_error(error, asked.as_str()))
        })
        .await?;
    let mut said = found.iter().flat_map(|thread| &thread.comments);
    let Some(target) = said.find(|said| said.id == comment).cloned() else {
        return Ok(found);
    };
    if !is_link_writer(&target.writer) {
        return Err(not_yours());
    }
    if is_derived_comment_id(&comment) {
        return Err(ApiError::denied(UNPROVED_COMMENT).into_response());
    }
    let directory = Arc::clone(&state.directory);
    let (link_id, kept, presented) = (linked.link().link_id.clone(), comment.clone(), key.clone());
    let matches = blocking(move || Ok(directory.comment_key_matches(&link_id, &kept, &presented)?))
        .await
        .map_err(IntoResponse::into_response)?;
    if !matches {
        return Err(not_yours());
    }
    let kept = comment.clone();
    let op = CommentOp::Delete { thread, comment };
    let left = apply(state, linked, path, op, target.writer, Level::Comment).await?;
    let directory = Arc::clone(&state.directory);
    let link_id = linked.link().link_id.clone();
    blocking(move || Ok(directory.forget_comment_key(&link_id, &kept, &key)?))
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_author_key_is_128_bits_of_hex() {
        assert_eq!(author_key(Some(&"AB".repeat(16))).unwrap(), "ab".repeat(16));
        assert!(author_key(Some("ab")).is_err());
        assert!(author_key(Some(&"zz".repeat(16))).is_err());
        assert!(author_key(None).is_err());
    }
}
