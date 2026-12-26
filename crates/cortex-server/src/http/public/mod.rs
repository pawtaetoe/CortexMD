// The public listener (docs/02 §1, Two Listeners and Public Link Surface): only `/s/`,
// the web view's assets under `/s/_assets/` and `/robots.txt`, so no path trick reaches
// `/api/v1` or `/mcp` through it. Every `/s/<link>` request resolves its link first:
// - A wrong or old slug on a live code is a `308` to the current one.
// - A revoked, expired or unknown link gets one answer, byte for byte.
// - Lookups and requests are rate-limited per IP and per link (docs/05 §2).
// Responses carry the headers docs/02 §1 lists; the request log names route patterns
// only, so link codes never reach it.

mod api;
mod comments;
mod events;
mod picture;
mod shell;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, FromRequestParts, OriginalUri, Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, extract::DefaultBodyLimit};
use serde::Deserialize;
use vault_core::{MAX_ATTACHMENT_BYTES, Vault};

use crate::db::links::LinkRow;
use crate::domain::client_ip::IpKey;
use crate::domain::link_guard::Failed;
use crate::domain::links::{LinkScope, PublicLinks, SESSION_COOKIE_PREFIX, SESSION_SECS};
use crate::domain::passwords::PasswordError;
use crate::domain::shares::{self, Grant, ShareView};
use crate::domain::vault_host::HostedVault;
use crate::http::share_root::with_checked_view;
use crate::http::{ApiError, AppState, blocking, log_request};

// `wasm-unsafe-eval` lets the page compile md-codec's WASM module from its own origin, which
// browsers refuse under `script-src 'self'` alone; it allows no `eval` of JavaScript.
// Nothing a note holds may reach another website: pictures from one show in `picture.rs`'s
// own document, the only answer here that may be framed.
const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
     style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; \
     frame-ancestors 'none'; form-action 'self'";
// The one answer for a revoked, expired or unknown link's API routes.
const GONE: &str = r#"{"code":"NOT_FOUND"}"#;
const ROBOTS: &str = "User-agent: *\nDisallow: /\n";

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/tree", get(api::tree))
        .route("/page", get(api::page).put(api::save))
        .route("/page/create", post(api::create))
        .route("/page/bin", post(api::bin))
        .route(
            "/attachment",
            post(api::attachment).layer(DefaultBodyLimit::max(MAX_ATTACHMENT_BYTES)),
        )
        .route("/file", get(api::file))
        .route("/search", get(api::search))
        .route("/linked-from", get(api::linked_from))
        .route("/comments", post(comments::comment))
        .route("/comments/mine", post(comments::own_comments))
        .route("/events", get(events::events));
    Router::new()
        .route("/s/_assets/picture", get(picture::picture))
        .route("/s/_assets/{file}", get(shell::asset))
        .route("/s/{link}", get(shell::shell))
        .route("/s/{link}/", get(shell::shell))
        .route("/s/{link}/unlock", post(unlock))
        .nest("/s/{link}/api", api)
        .route("/robots.txt", get(|| async { ROBOTS }))
        .layer(middleware::from_fn(public_headers))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

// The headers every public response carries; a route may set its own cache and CSP.
async fn public_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // No lookups of the websites a note links to.
    headers.insert(
        header::X_DNS_PREFETCH_CONTROL,
        HeaderValue::from_static("off"),
    );
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(CSP));
    response
}

// How a request uses its link, for the rate limits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    // The shell, unlock and API routes: always counted.
    Counted,
    // Files and live updates: uncounted once the IP has opened the link.
    Quiet,
}

// A request's live link, found and counted.
struct Opened {
    links: Arc<PublicLinks>,
    link: LinkRow,
    ip: IpKey,
}

// The answer for a link that is revoked, expired, unknown or suspended.
fn gone() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "application/json")],
        GONE,
    )
        .into_response()
}

fn public_links(state: &AppState) -> Result<Arc<PublicLinks>, Response> {
    state.links.clone().ok_or_else(gone)
}

// Resolves `segment` for a request from `socket`: the live link, or the answer to send.
async fn open(
    state: &AppState,
    segment: &str,
    request: (&HeaderMap, SocketAddr, &Uri),
    used: Use,
) -> Result<Opened, Response> {
    let (headers, socket, uri) = request;
    let links = public_links(state)?;
    let ip = IpKey::of(links.proxy.client_ip(headers, socket));
    let directory = Arc::clone(&state.directory);
    let looking = Arc::clone(&links);
    let wanted = segment.to_owned();
    let found = blocking(move || Ok(directory.find_link(&looking.key, &wanted)?))
        .await
        .map_err(IntoResponse::into_response)?;
    let Some(found) = found else {
        return Err(not_found(&links, ip).await);
    };
    let link_id = found.link.link_id.clone();
    let quiet = used == Use::Quiet && links.guard.has_opened(ip, &link_id);
    links
        .guard
        .found(ip, &link_id)
        .map_err(|wait| ApiError::RateLimited(wait).into_response())?;
    if !quiet {
        links
            .guard
            .request(ip, &link_id)
            .map_err(|wait| ApiError::RateLimited(wait).into_response())?;
    }
    if let Some(current) = found.redirect {
        return Err(redirect(uri, segment, &current));
    }
    Ok(Opened {
        links,
        link: found.link,
        ip,
    })
}

// A failed lookup's answer, after any wait the guard imposes.
async fn not_found(links: &PublicLinks, ip: IpKey) -> Response {
    match links.guard.failed(ip) {
        Failed::Answer => gone(),
        Failed::Wait(wait) => {
            tokio::time::sleep(wait).await;
            gone()
        }
        Failed::Refused(wait) => ApiError::RateLimited(wait).into_response(),
    }
}

// `308` to the same route under the link's current `<slug>-<code>`.
fn redirect(uri: &Uri, segment: &str, current: &str) -> Response {
    let path = uri.path();
    let rest = path
        .strip_prefix("/s/")
        .and_then(|rest| rest.strip_prefix(segment))
        .unwrap_or_default();
    let query = uri
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let location = format!("/s/{current}{rest}{query}");
    match HeaderValue::from_str(&location) {
        Ok(location) => (
            StatusCode::PERMANENT_REDIRECT,
            [(header::LOCATION, location)],
        )
            .into_response(),
        Err(_) => gone(),
    }
}

// The link's session cookie value, when the request carries one.
fn session_cookie<'a>(headers: &'a HeaderMap, link_id: &str) -> Option<&'a str> {
    let name = format!("{SESSION_COOKIE_PREFIX}{link_id}");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

// A link an API route may serve: open to anyone, and unlocked when it has a password.
pub(super) struct Linked {
    opened: Opened,
    hosted: Arc<HostedVault>,
    grant: Grant,
}

impl Linked {
    pub(super) fn link(&self) -> &LinkRow {
        &self.opened.link
    }

    // The name the page's owner is shown by.
    pub(super) fn owner(&self) -> &str {
        &self.grant.owner.display_name
    }

    // `work` on the owner's vault thread with the link's page as it is now; the gone
    // answer when no page holds it.
    pub(super) async fn run<T: Send + 'static>(
        &self,
        state: &AppState,
        work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, Response> {
        let grant = self.grant.clone();
        match shares::with_view(&state.directory, &self.hosted, grant, work).await {
            Ok(Some(done)) => done.map_err(IntoResponse::into_response),
            Ok(None) => Err(gone()),
            Err(error) => Err(ApiError::from(error).into_response()),
        }
    }

    // `run` for work that stores text the link's holder wrote to their note `guest`.
    async fn run_checked<T: Send + 'static>(
        &self,
        state: &AppState,
        guest: &str,
        work: impl FnOnce(&mut Vault, &ShareView) -> Result<T, ApiError> + Clone + Send + 'static,
    ) -> Result<T, Response> {
        // No user's name holds a colon.
        let asker = format!("link:{}", self.link().link_id);
        with_checked_view(state, &self.hosted, &self.grant, &asker, guest, work)
            .await
            .map_err(IntoResponse::into_response)?
            .ok_or_else(gone)
    }
}

// The request's parts an API route checks its link with. Reading them opens no link.
pub(super) struct Asking {
    pub segment: String,
    pub headers: HeaderMap,
    pub socket: SocketAddr,
    pub uri: Uri,
}

impl<S: Send + Sync> FromRequestParts<S> for Asking {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let Path(segment) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let ConnectInfo(socket) = ConnectInfo::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let Ok(OriginalUri(uri)) = OriginalUri::from_request_parts(parts, state).await;
        Ok(Self {
            segment,
            headers: parts.headers.clone(),
            socket,
            uri,
        })
    }
}

// Whether `link` opens for anyone holding it, not only the people it is shared with.
fn for_anyone(link: &LinkRow) -> bool {
    LinkScope::parse(&link.scope) == Some(LinkScope::Anyone)
}

// Opens the link for an API route: `401` with no body while a password link is locked, and
// POLICY_DENIED for a link only the people it is shared with may open.
async fn linked(state: &AppState, asking: &Asking, used: Use) -> Result<Linked, Response> {
    let opened = open(
        state,
        &asking.segment,
        (&asking.headers, asking.socket, &asking.uri),
        used,
    )
    .await?;
    if !for_anyone(&opened.link) {
        return Err(ApiError::denied("Open this page in the CortexMD app.").into_response());
    }
    if opened.link.password_hash.is_some() {
        let unlocked = match session_cookie(&asking.headers, &opened.link.link_id) {
            Some(session) => {
                let directory = Arc::clone(&state.directory);
                let (link_id, session) = (opened.link.link_id.clone(), session.to_owned());
                blocking(move || Ok(directory.link_session_live(&link_id, &session)?))
                    .await
                    .map_err(IntoResponse::into_response)?
            }
            None => false,
        };
        if !unlocked {
            return Err(StatusCode::UNAUTHORIZED.into_response());
        }
    }
    let directory = Arc::clone(&state.directory);
    let link = opened.link.clone();
    let grant = blocking(move || Ok(directory.link_grant(&link)?))
        .await
        .map_err(IntoResponse::into_response)?;
    let hosted = state
        .vaults
        .get_or_open(&opened.link.vault_id)
        .await
        .ok_or_else(gone)?;
    Ok(Linked {
        opened,
        hosted,
        grant,
    })
}

#[derive(Deserialize)]
pub struct Unlock {
    password: String,
}

// `POST /s/<link>/unlock { password }`: `204` with the session cookie, or `401`.
async fn unlock(
    State(state): State<AppState>,
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    Json(unlock): Json<Unlock>,
) -> Response {
    let opened = match open(&state, &segment, (&headers, socket, &uri), Use::Counted).await {
        Ok(opened) => opened,
        Err(answer) => return answer,
    };
    let Some(stored) = opened.link.password_hash.clone() else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let (links, link_id, ip) = (&opened.links, opened.link.link_id.clone(), opened.ip);
    if let Err(wait) = links.guard.may_try_password(ip, &link_id) {
        return ApiError::RateLimited(wait).into_response();
    }
    match links
        .check_password(ip, &link_id, unlock.password, stored.clone())
        .await
    {
        Ok(true) => {}
        Ok(false) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(PasswordError::Busy) => {
            return ApiError::RateLimited(std::time::Duration::from_secs(1)).into_response();
        }
        Err(PasswordError::Failed(error)) => return ApiError::Internal(error).into_response(),
    }
    let directory = Arc::clone(&state.directory);
    let starting = link_id.clone();
    let started = blocking(move || Ok(directory.start_link_session(&starting, &stored)?)).await;
    let session = match started {
        Ok(Some(session)) => session,
        // The owner changed the password while this one was checked.
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(error) => return error.into_response(),
    };
    let cookie = format!(
        "{SESSION_COOKIE_PREFIX}{link_id}={session}; Path=/s/; Max-Age={SESSION_SECS}; \
         HttpOnly; Secure; SameSite=Strict"
    );
    match HeaderValue::from_str(&cookie) {
        Ok(cookie) => (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response(),
        Err(error) => ApiError::Internal(error.to_string()).into_response(),
    }
}
