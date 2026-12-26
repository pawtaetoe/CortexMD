// `/s/<link>/api/*` (docs/02 §1, Public Link Surface; docs/06 §10, Web View): the link's
// subtree at root-relative paths with links projected, through the same share view a
// guest's share root uses. Each route runs its checks on the owner's vault thread with
// the work they guard. A path outside the visible set answers as a missing one does.
// Saves, creates, bins and uploads need a write link and stay within its write limits;
// link holders' comments carry a browser key, kept only as a hash, that deleting needs.

use std::collections::HashSet;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::{Bytes, HttpBody};
use axum::extract::{ConnectInfo, FromRequest, OriginalUri, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, StreamExt};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use vault_core::{
    Actor, ActorKind, CommentOp, Commented, Envelope, ErrorCode, FileKind, NoteDraft, NoteFacts,
    RevHash, SearchFilter, Thread, VaultError, VaultPath, embed_line, is_derived_comment_id,
    review_threads,
};

use super::{Asking, Linked, Use, for_anyone, linked};
use crate::domain::events::ServerEvent;
use crate::domain::links::{LinkLevel, is_link_writer, link_writer, upload_fits};
use crate::domain::secrets::random_hex;
use crate::domain::shares::Level;
use crate::http::comments::{CommentRequest, operation, thread_json};
use crate::http::share_root::{
    ATTACHMENTS_DIR, Pushing, UPLOAD_ID_BYTES, guest_error, hidden, holds_tokens, link_text, need,
    owner_note, save_projected, text,
};
use crate::http::{ApiError, AppState, blocking};

// Hits a search answers with.
const SEARCH_LIMIT: usize = 20;
// Hex characters in a browser's author key for a link: 128 bits.
const AUTHOR_KEY_CHARS: usize = 32;
const FILE_NAME_HEADER: &str = "x-file-name";

#[derive(Deserialize)]
pub struct PathQuery {
    path: String,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkComment {
    #[serde(flatten)]
    request: CommentRequest,
    author_key: Option<String>,
    display_name: Option<String>,
}

fn asking<'a>(
    segment: &'a str,
    headers: &'a HeaderMap,
    socket: SocketAddr,
    uri: &'a Uri,
) -> Asking<'a> {
    Asking {
        segment,
        headers,
        socket,
        uri,
    }
}

fn actor(writer: &str) -> Actor {
    Actor::new(writer, ActorKind::Sync)
}

fn path_of(path: &str) -> Result<VaultPath, Response> {
    VaultPath::parse(path).map_err(|_| hidden().into_response())
}

fn answer<T: Serialize>(result: Result<T, Response>) -> Response {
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
pub async fn tree(
    State(state): State<AppState>,
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
    Json(save): Json<Save>,
) -> Response {
    let outcome = async {
        let linked = linked(
            &state,
            asking(&segment, &headers, socket, &uri),
            Use::Counted,
        )
        .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Json(create): Json<Create>,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
pub async fn bin(
    State(state): State<AppState>,
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Json(bin): Json<Bin>,
) -> Response {
    let binned = async {
        let linked = linked(
            &state,
            asking(&segment, &headers, socket, &uri),
            Use::Counted,
        )
        .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PageQuery>,
    request: Request,
) -> Response {
    answer(
        async {
            // Checked first, so an upload the link doesn't allow is refused before it is
            // received. A body of unknown length counts as one byte.
            let before = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
            let linked =
                linked(&state, asking(&segment, &headers, socket, &uri), Use::Quiet).await?;
            write_link(&linked)?;
            let name = headers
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
) -> Response {
    let found = async {
        let linked = linked(&state, asking(&segment, &headers, socket, &uri), Use::Quiet).await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<SearchQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
    Json(posted): Json<LinkComment>,
) -> Response {
    let thread = async {
        let linked = linked(
            &state,
            asking(&segment, &headers, socket, &uri),
            Use::Counted,
        )
        .await?;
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
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<PathQuery>,
    Json(asker): Json<Asker>,
) -> Response {
    answer(
        async {
            let linked = linked(
                &state,
                asking(&segment, &headers, socket, &uri),
                Use::Counted,
            )
            .await?;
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

// `GET api/events`: `change { paths }` for the subtree, `{}` meaning reload everything.
// Ends when the link stops working or its session ends, checked every `device_recheck`.
pub async fn events(
    State(state): State<AppState>,
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let linked = match linked(&state, asking(&segment, &headers, socket, &uri), Use::Quiet).await {
        Ok(linked) => Arc::new(linked),
        Err(answer) => return answer,
    };
    let session = super::session_cookie(&headers, &linked.link().link_id).map(str::to_owned);
    let receiver = state.events.subscribe();
    let live = stream::unfold(receiver, |mut receiver| async move {
        match receiver.recv().await {
            Ok(event) => Some((Some(event), receiver)),
            Err(RecvError::Lagged(_)) => Some((None, receiver)),
            Err(RecvError::Closed) => None,
        }
    });
    let (routing, seeing) = (state.clone(), Arc::clone(&linked));
    let changes = live
        .then(move |event| {
            let (state, linked) = (routing.clone(), Arc::clone(&seeing));
            async move { visible(&state, &linked, event).await }
        })
        .filter_map(|paths| async move { paths })
        .map(|paths| {
            let data = match paths {
                Some(paths) => serde_json::json!({ "paths": paths }),
                None => serde_json::json!({}),
            };
            Ok::<_, Infallible>(
                Event::default()
                    .event("change")
                    .json_data(data)
                    .unwrap_or_else(|_| Event::default().event("change")),
            )
        })
        .take_until(ended(&state, linked.link().link_id.clone(), session));
    Sse::new(changes)
        .keep_alive(KeepAlive::default())
        .into_response()
}

// What a link holder is sent for `event` (`None`: events were missed): `Some(None)` to
// reload everything, the visible changed paths, or nothing.
async fn visible(
    state: &AppState,
    linked: &Linked,
    event: Option<ServerEvent>,
) -> Option<Option<Vec<String>>> {
    let Some(event) = event else {
        return Some(None);
    };
    let ServerEvent::Change { vault_id, paths } = event else {
        return None;
    };
    if vault_id != linked.link().vault_id {
        return None;
    }
    let everything = paths.is_empty();
    let seen = linked
        .run(state, move |_, view| {
            Ok(paths
                .iter()
                .filter_map(|path| view.guest_path(path))
                .collect::<Vec<_>>())
        })
        .await
        .ok()?;
    match (everything, seen.is_empty()) {
        (true, _) => Some(None),
        (false, false) => Some(Some(seen)),
        (false, true) => None,
    }
}

// Resolves when the server stops, or the link or its session no longer works.
fn ended(
    state: &AppState,
    link_id: String,
    session: Option<String>,
) -> impl Future<Output = ()> + Send + use<> {
    let closed = state.events.closed();
    let directory = Arc::clone(&state.directory);
    let mut checks = tokio::time::interval(state.device_recheck);
    let gone = async move {
        checks.tick().await;
        loop {
            checks.tick().await;
            let directory = Arc::clone(&directory);
            let (link_id, session) = (link_id.clone(), session.clone());
            let live = blocking(move || {
                let Some(link) = directory.live_link(&link_id)? else {
                    return Ok(false);
                };
                if !for_anyone(&link) {
                    return Ok(false);
                }
                match (link.password_hash, session) {
                    (None, _) => Ok(true),
                    (Some(_), Some(session)) => {
                        Ok(directory.link_session_live(&link_id, &session)?)
                    }
                    (Some(_), None) => Ok(false),
                }
            })
            .await;
            match live {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    tracing::error!(?error, "Can't check a link's event stream");
                    return;
                }
            }
        }
    };
    async move {
        tokio::select! {
            () = closed => {}
            () = gone => {}
        }
    }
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

    #[test]
    fn an_author_key_is_128_bits_of_hex() {
        assert_eq!(author_key(Some(&"AB".repeat(16))).unwrap(), "ab".repeat(16));
        assert!(author_key(Some("ab")).is_err());
        assert!(author_key(Some(&"zz".repeat(16))).is_err());
        assert!(author_key(None).is_err());
    }
}
