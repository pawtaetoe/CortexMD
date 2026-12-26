// `/s/<link>/api/*` (docs/02 §1, Public Link Surface; docs/06 §10, Web View): the link's
// subtree at root-relative paths with links projected, through the same share view a
// guest's share root uses. Each route runs its checks on the owner's vault thread with
// the work they guard. A path outside the visible set answers as a missing one does.
// Saves, creates, bins and uploads need a write link and stay within its write limits.
// Comments are in `comments.rs`, live updates in `events.rs`.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::body::{Bytes, HttpBody};
use axum::extract::{FromRequest, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use vault_core::{
    Actor, ActorKind, ErrorCode, FileKind, NoteDraft, NoteFacts, RevHash, SearchFilter, VaultError,
    VaultPath, embed_line,
};

use super::{Asking, Linked, Use, linked};
use crate::domain::links::{LinkLevel, link_writer, upload_fits};
use crate::domain::secrets::random_hex;
use crate::domain::shares::Level;
use crate::http::share_root::{
    ATTACHMENTS_DIR, Pushing, UPLOAD_ID_BYTES, guest_error, hidden, holds_tokens, link_text, need,
    owner_note, save_projected, text,
};
use crate::http::{ApiError, AppState, blocking};

// Hits a search answers with.
const SEARCH_LIMIT: usize = 20;
const FILE_NAME_HEADER: &str = "x-file-name";

#[derive(Deserialize)]
pub struct PathQuery {
    pub(super) path: String,
}

#[derive(Deserialize)]
pub struct PageQuery {
    page: String,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tree {
    owner: String,
    level: String,
    root_path: String,
    pages: Vec<TreePage>,
}

#[derive(Serialize)]
pub struct TreePage {
    path: String,
    title: String,
    icon: Option<String>,
    parent: Option<String>,
}

#[derive(Serialize)]
pub struct PageBody {
    path: String,
    text: String,
    rev: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Save {
    text: String,
    rev: String,
    display_name: Option<String>,
}

#[derive(Serialize)]
pub struct Saved {
    text: String,
    rev: String,
}

#[derive(Serialize)]
pub struct Conflict {
    code: &'static str,
    text: String,
    rev: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Create {
    parent: String,
    title: String,
    display_name: Option<String>,
}

#[derive(Serialize)]
pub struct Created {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bin {
    path: String,
    display_name: Option<String>,
}

#[derive(Serialize)]
pub struct Uploaded {
    embed: String,
}

#[derive(Serialize)]
pub struct Hit {
    path: String,
    title: String,
    snippet: String,
}

pub(super) fn actor(writer: &str) -> Actor {
    Actor::new(writer, ActorKind::Sync)
}

pub(super) fn path_of(path: &str) -> Result<VaultPath, Response> {
    VaultPath::parse(path).map_err(|_| hidden().into_response())
}

pub(super) fn answer<T: Serialize>(result: Result<T, Response>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(answer) => answer,
    }
}

// POLICY_DENIED unless the link may write, before any write limit is counted.
fn write_link(linked: &Linked) -> Result<(), Response> {
    match LinkLevel::parse(&linked.link().level) {
        Some(LinkLevel::Write) => Ok(()),
        Some(LinkLevel::Comment) => {
            Err(ApiError::denied("You can comment on this page but not edit it.").into_response())
        }
        _ => Err(ApiError::denied("You can only view this page.").into_response()),
    }
}

// The guest path of the page above guest note `path`.
fn parent_of(path: &str) -> Option<String> {
    let slug = path.strip_suffix(".md")?;
    let (parent, _) = slug.rsplit_once('/')?;
    Some(format!("{parent}.md"))
}

// `GET api/tree`: the subtree's pages, with the owner's name and the link's level.
pub async fn tree(State(state): State<AppState>, asking: Asking) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            let (root_path, pages) = linked
                .run(&state, |vault, view| {
                    let files = vault
                        .shared_notes(&view.scope)
                        .map_err(|error| guest_error(error, ""))?;
                    let known: HashSet<String> =
                        files.iter().map(|file| file.guest.clone()).collect();
                    let projection = view.projection();
                    let mut pages = Vec::new();
                    for file in files {
                        let bytes = match vault.read(&file.owner) {
                            Ok((bytes, _)) => bytes,
                            Err(VaultError::NotFound(_)) => continue,
                            Err(error) => return Err(guest_error(error, &file.guest)),
                        };
                        let seen = projection.project(&text(&bytes));
                        let facts = NoteFacts::extract(&file.owner, &seen);
                        pages.push(TreePage {
                            parent: parent_of(&file.guest).filter(|up| known.contains(up)),
                            path: file.guest,
                            title: facts.title,
                            icon: facts.icon,
                        });
                    }
                    pages.sort_by(|a, b| a.path.cmp(&b.path));
                    let root = view.guest_path(&view.scope.root()).unwrap_or_default();
                    Ok((root, pages))
                })
                .await?;
            Ok(Tree {
                owner: linked.owner().to_owned(),
                level: linked.link().level.clone(),
                root_path,
                pages,
            })
        }
        .await,
    )
}

// `GET api/page?path=`: the page's projected Markdown and its rev.
pub async fn page(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            let path = path_of(&query.path)?;
            let (body, raw) = linked
                .run(&state, move |vault, view| {
                    if !path.is_note() {
                        return Err(hidden());
                    }
                    let owner = owner_note(view, &path)?;
                    let (bytes, raw) = vault
                        .read(&owner)
                        .map_err(|error| guest_error(error, path.as_str()))?;
                    let seen = view.projection().project(&link_text(&bytes));
                    let rev = RevHash::of(seen.as_bytes()).as_str().to_owned();
                    let body = PageBody {
                        path: path.as_str().to_owned(),
                        text: seen,
                        rev,
                    };
                    Ok((body, raw))
                })
                .await?;
            record_base(&state, &linked, &body.rev, &raw).await;
            Ok(body)
        }
        .await,
    )
}

// Notes the owner's hash `raw` a projected rev was served from, for merging later saves.
async fn record_base(state: &AppState, linked: &Linked, projected: &str, raw: &RevHash) {
    let directory = Arc::clone(&state.directory);
    let (link_id, projected, raw) = (
        linked.link().link_id.clone(),
        projected.to_owned(),
        raw.as_str().to_owned(),
    );
    let recorded = blocking(move || Ok(directory.record_link_base(&link_id, &projected, &raw)?));
    if let Err(error) = recorded.await {
        tracing::error!(?error, "Couldn't record a served base");
    }
}

// What a save through a link came to.
enum Outcome {
    Saved(PageBody, RevHash),
    Conflict(PageBody),
}

// `PUT api/page?path= { text, rev }`: merged with changes made since `rev`, or `409` with the
// server's text when the merge can't settle. The page is marked as edited through a link.
// The review block sent is ignored: comments change only by `comment`.
pub async fn save(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
    Json(save): Json<Save>,
) -> Response {
    let outcome = async {
        let linked = linked(&state, &asking, Use::Counted).await?;
        write_link(&linked)?;
        let path = path_of(&query.path)?;
        let base = RevHash::parse(&save.rev).ok_or_else(|| {
            ApiError::Code(ErrorCode::PathInvalid, Some("rev is not a rev".to_owned()))
                .into_response()
        })?;
        let directory = Arc::clone(&state.directory);
        let (link_id, served) = (linked.link().link_id.clone(), base.as_str().to_owned());
        let holds_tokens = holds_tokens(&save.text);
        let (raw_base, earlier) = blocking(move || {
            let earlier = match holds_tokens {
                true => directory.recent_link_bases(&link_id)?,
                false => Vec::new(),
            };
            Ok((directory.link_raw_base(&link_id, &served)?, earlier))
        })
        .await
        .map_err(IntoResponse::into_response)?;
        let raw_base = raw_base.and_then(|raw| RevHash::parse(&raw));
        let actor = actor(&link_writer(save.display_name.as_deref()));
        let guest = path.as_str().to_owned();
        let outcome = linked
            .run_checked(&state, &guest, move |vault, view| {
                let owner = owner_note(view, &path)?;
                if !path.is_note() || vault.read(&owner).is_err() {
                    return Err(hidden());
                }
                need(view, owner.as_str(), Level::Edit)?;
                let guest = path.as_str();
                let pushing = Pushing {
                    base: Some(&base),
                    raw_base: raw_base.as_ref(),
                    earlier: &earlier,
                    actor: &actor,
                    keep_comments: true,
                };
                let conflicted =
                    match save_projected(vault, view, &owner, guest, &save.text, pushing) {
                        Ok(_) => false,
                        Err(ApiError::Vault(VaultError::Conflict { .. })) => true,
                        Err(error) => return Err(error),
                    };
                if !conflicted {
                    vault
                        .mark_external(&owner, &actor)
                        .map_err(|error| guest_error(error, guest))?;
                }
                let (bytes, raw) = vault
                    .read(&owner)
                    .map_err(|error| guest_error(error, guest))?;
                let seen = view.projection().project(&link_text(&bytes));
                let body = PageBody {
                    path: guest.to_owned(),
                    rev: RevHash::of(seen.as_bytes()).as_str().to_owned(),
                    text: seen,
                };
                Ok(match conflicted {
                    true => Outcome::Conflict(body),
                    false => Outcome::Saved(body, raw),
                })
            })
            .await?;
        if let Outcome::Saved(body, raw) = &outcome {
            record_base(&state, &linked, &body.rev, raw).await;
        }
        Ok::<_, Response>(outcome)
    }
    .await;
    match outcome {
        Ok(Outcome::Saved(body, _)) => Json(Saved {
            text: body.text,
            rev: body.rev,
        })
        .into_response(),
        Ok(Outcome::Conflict(body)) => (
            StatusCode::CONFLICT,
            Json(Conflict {
                code: "CONFLICT",
                text: body.text,
                rev: body.rev,
            }),
        )
            .into_response(),
        Err(answer) => answer,
    }
}

// `POST api/page/create { parent, title }`: a new page below `parent`, within the link's
// pages a day.
pub async fn create(
    State(state): State<AppState>,
    asking: Asking,
    Json(create): Json<Create>,
) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            write_link(&linked)?;
            let parent = path_of(&create.parent)?;
            let title = create.title.trim().to_owned();
            if title.is_empty() {
                return Err(ApiError::Code(
                    ErrorCode::PathInvalid,
                    Some("A page needs a title.".to_owned()),
                )
                .into_response());
            }
            let directory = Arc::clone(&state.directory);
            let link_id = linked.link().link_id.clone();
            let counted = blocking(move || Ok(directory.count_link_page(&link_id)?))
                .await
                .map_err(IntoResponse::into_response)?;
            if !counted {
                return Err(
                    ApiError::denied("This link has made as many pages as it may today.")
                        .into_response(),
                );
            }
            let actor = actor(&link_writer(create.display_name.as_deref()));
            linked
                .run(&state, move |vault, view| {
                    let owner = owner_note(view, &parent)?;
                    need(view, owner.as_str(), Level::Edit)?;
                    let draft = NoteDraft {
                        title,
                        note_type: None,
                        body: String::new(),
                        tags: Vec::new(),
                        properties: Default::default(),
                    };
                    let (made, _) = vault
                        .create_sub_page(&owner, &draft, &actor)
                        .map_err(|error| guest_error(error, parent.as_str()))?;
                    vault
                        .mark_external(&made, &actor)
                        .map_err(|error| guest_error(error, parent.as_str()))?;
                    let path = view.guest_path(made.as_str()).ok_or_else(hidden)?;
                    Ok(Created { path })
                })
                .await
        }
        .await,
    )
}

// `POST api/page/bin { path }`: moves a page below the root, with its sub-pages, to the
// owner's Bin.
pub async fn bin(State(state): State<AppState>, asking: Asking, Json(bin): Json<Bin>) -> Response {
    let binned = async {
        let linked = linked(&state, &asking, Use::Counted).await?;
        write_link(&linked)?;
        let path = path_of(&bin.path)?;
        let actor = actor(&link_writer(bin.display_name.as_deref()));
        linked
            .run(&state, move |vault, view| {
                let owner = owner_note(view, &path)?;
                if view.is_root(owner.as_str()) {
                    return Err(hidden());
                }
                need(view, owner.as_str(), Level::Edit)?;
                let (_, raw) = vault
                    .read(&owner)
                    .map_err(|error| guest_error(error, path.as_str()))?;
                vault
                    .bin_page(&owner, &raw, &actor)
                    .map_err(|error| guest_error(error, path.as_str()))
            })
            .await
    }
    .await;
    match binned {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(answer) => answer,
    }
}

// A file received from a link's holder for guest page `page`.
struct Upload {
    page: VaultPath,
    name: Option<String>,
    bytes: Bytes,
}

fn uploads_full() -> Response {
    ApiError::denied("This link can't upload more files.").into_response()
}

fn byte_count(bytes: impl TryInto<i64>) -> i64 {
    bytes.try_into().unwrap_or(i64::MAX)
}

// Stores `upload` through `linked`. It is counted first, so uploads sent together stay within
// the link's limit, and given back if it isn't stored.
async fn store(state: AppState, linked: Linked, upload: Upload) -> Result<Uploaded, Response> {
    let Upload { page, name, bytes } = upload;
    let size = byte_count(bytes.len());
    let fresh = random_hex(UPLOAD_ID_BYTES)
        .map_err(|error| ApiError::Internal(error.to_string()).into_response())?;
    let link_id = linked.link().link_id.clone();
    let (directory, counting) = (Arc::clone(&state.directory), link_id.clone());
    let counted = blocking(move || Ok(directory.reserve_link_upload(&counting, size)?))
        .await
        .map_err(IntoResponse::into_response)?;
    if !counted {
        return Err(uploads_full());
    }
    let actor = actor(&link_writer(None));
    let named = name.clone();
    let stored = linked
        .run(&state, move |vault, view| {
            let owner = owner_note(view, &page)?;
            if vault.read(&owner).is_err() {
                return Err(hidden());
            }
            need(view, owner.as_str(), Level::Edit)?;
            let ext = FileKind::sniff(&bytes).extension(named.as_deref());
            let stored = format!("{fresh}.{ext}");
            let path = VaultPath::parse(&format!("{ATTACHMENTS_DIR}{stored}"))?;
            vault
                .sync_push(&path, &bytes, None, &actor)
                .map_err(|error| guest_error(error, page.as_str()))?;
            Ok(stored)
        })
        .await;
    let directory = Arc::clone(&state.directory);
    let stored = match stored {
        Ok(stored) => stored,
        Err(answer) => {
            let released = blocking(move || Ok(directory.release_link_upload(&link_id, size)?));
            if let Err(error) = released.await {
                tracing::error!(?error, "Couldn't give back a link's upload bytes");
            }
            return Err(answer);
        }
    };
    let kept = stored.clone();
    blocking(move || Ok(directory.record_link_upload(&link_id, &kept)?))
        .await
        .map_err(IntoResponse::into_response)?;
    let embed = match name {
        Some(name) => embed_line(&stored, Some(&name)),
        None => stored,
    };
    Ok(Uploaded { embed })
}

// `POST api/attachment?page=` (raw body, `X-File-Name`): stored under a fresh id every
// time, never reusing a file with the same bytes, within the link's upload limit.
pub async fn attachment(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PageQuery>,
    request: Request,
) -> Response {
    answer(
        async {
            // Checked first, so an upload the link doesn't allow is refused before it is
            // received. A body of unknown length counts as one byte.
            let before = linked(&state, &asking, Use::Counted).await?;
            write_link(&before)?;
            let page = path_of(&query.page)?;
            let declared = byte_count(request.body().size_hint().lower()).max(1);
            if !upload_fits(before.link(), declared) {
                return Err(uploads_full());
            }
            let bytes = Bytes::from_request(request, &state)
                .await
                .map_err(IntoResponse::into_response)?;
            // Checked again, as receiving may have taken long; still the one request.
            let linked = linked(&state, &asking, Use::Quiet).await?;
            write_link(&linked)?;
            let name = asking
                .headers
                .get(FILE_NAME_HEADER)
                .and_then(|name| name.to_str().ok())
                .map(|name| percent_decode_str(name).decode_utf8_lossy().into_owned())
                .filter(|name| !name.trim().is_empty());
            // In a task of its own, so a client leaving early never stops it halfway.
            tokio::spawn(store(state.clone(), linked, Upload { page, name, bytes }))
                .await
                .map_err(|error| ApiError::Internal(error.to_string()).into_response())?
        }
        .await,
    )
}

// `GET|HEAD api/file?path=.attachments/<file>`: a visible attachment, shown inline only
// when its bytes are PNG, JPEG, GIF, WebP or PDF; anything else downloads. An SVG carries
// its image type, as an `<img>` shows nothing else, yet still downloads when opened: as a
// document it could run script, and an `<img>` never does.
pub async fn file(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
) -> Response {
    let found = async {
        let linked = linked(&state, &asking, Use::Quiet).await?;
        let path = path_of(&query.path)?;
        if !path.as_str().starts_with(ATTACHMENTS_DIR) {
            return Err(hidden().into_response());
        }
        let name = path.as_str()[ATTACHMENTS_DIR.len()..].to_owned();
        let bytes = linked
            .run(&state, move |vault, view| {
                let owner = view.owner_path(&path).ok_or_else(hidden)?;
                let (bytes, _) = vault
                    .read(&owner)
                    .map_err(|error| guest_error(error, path.as_str()))?;
                Ok(bytes)
            })
            .await?;
        Ok::<_, Response>((name, bytes))
    }
    .await;
    let (name, bytes) = match found {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let download = format!("attachment; filename=\"{name}\"");
    let (content_type, disposition) = match FileKind::sniff(&bytes) {
        FileKind::Png => ("image/png", "inline".to_owned()),
        FileKind::Jpeg => ("image/jpeg", "inline".to_owned()),
        FileKind::Gif => ("image/gif", "inline".to_owned()),
        FileKind::Webp => ("image/webp", "inline".to_owned()),
        FileKind::Pdf => ("application/pdf", "inline".to_owned()),
        FileKind::Svg => ("image/svg+xml", download),
        _ => ("application/octet-stream", download),
    };
    (
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (header::CONTENT_DISPOSITION, disposition),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; frame-ancestors 'none'".to_owned(),
            ),
            (header::CONTENT_LENGTH, bytes.len().to_string()),
        ],
        bytes,
    )
        .into_response()
}

// `GET api/search?q=`: pages in the subtree whose projected text matches.
pub async fn search(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<SearchQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            let q = query.q.trim().to_owned();
            if q.is_empty() {
                return Ok(Vec::new());
            }
            linked
                .run(&state, move |vault, view| {
                    let hits = vault
                        .guest_search(
                            &q,
                            &SearchFilter::default(),
                            SEARCH_LIMIT,
                            &view.projection(),
                        )
                        .map_err(|error| guest_error(error, ""))?;
                    Ok(hits
                        .into_iter()
                        .map(|hit| Hit {
                            path: hit.path,
                            title: hit.title,
                            snippet: hit.snippet,
                        })
                        .collect())
                })
                .await
        }
        .await,
    )
}

// `GET api/linked-from?path=`: the visible pages linking to the page.
pub async fn linked_from(
    State(state): State<AppState>,
    asking: Asking,
    Query(query): Query<PathQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(&state, &asking, Use::Counted).await?;
            let path = path_of(&query.path)?;
            linked
                .run(&state, move |vault, view| {
                    let owner = owner_note(view, &path)?;
                    let outline = vault
                        .guest_outline(&owner, &view.projection())
                        .map_err(|error| guest_error(error, path.as_str()))?;
                    Ok(outline
                        .backlinks
                        .into_iter()
                        .map(|link| Hit {
                            path: link.path,
                            title: link.title,
                            snippet: link.snippet,
                        })
                        .collect::<Vec<_>>())
                })
                .await
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_parent_is_the_page_above_it() {
        assert_eq!(parent_of("acme/notes.md").as_deref(), Some("acme.md"));
        assert_eq!(parent_of("acme/a/b.md").as_deref(), Some("acme/a.md"));
        assert_eq!(parent_of("acme.md"), None);
    }
}
