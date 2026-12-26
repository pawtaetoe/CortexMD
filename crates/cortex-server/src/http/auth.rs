// Bearer-token checks (docs/02 §1, Authentication): device tokens for `/api/v1`, agent
// tokens for `/mcp`. A token of the other kind fails like a wrong one.

use std::sync::Arc;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{FromRequest, Request, State};
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::domain::directory::DeviceSession;
use crate::http::mcp::AgentContext;
use crate::http::{ApiError, AppState, blocking};

// The bearer token, if the header holds one.
fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().to_owned())
}

// `request` with its whole body in memory, up to the route's `DefaultBodyLimit`.
async fn received(request: Request) -> Result<Request, Response> {
    let (parts, body) = request.into_parts();
    let bytes = Bytes::from_request(Request::from_parts(parts.clone(), body), &())
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Request::from_parts(parts, Body::from(bytes)))
}

// The session of the device whose token `headers` hold.
async fn device_session(state: &AppState, headers: &HeaderMap) -> Result<DeviceSession, ApiError> {
    let token = bearer(headers).ok_or(ApiError::Unauthorized)?;
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.authenticate_device(&token)?))
        .await?
        .ok_or(ApiError::Unauthorized)
}

// Lets a request through with its `DeviceSession`, or answers 401.
pub async fn require_device(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    match device_session(&state, request.headers()).await {
        Ok(session) => {
            request.extensions_mut().insert(session);
            next.run(request).await
        }
        Err(error) => error.into_response(),
    }
}

// Receives the body, then does as `require_device` again: a sender decides how long their
// body takes, and the sign-in must hold once the route starts. Runs inside `require_device`,
// so only a signed-in device's body is kept.
pub async fn require_device_once_received(
    state: State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if request.body().is_end_stream() {
        return next.run(request).await;
    }
    match received(request).await {
        Ok(request) => require_device(state, request, next).await,
        Err(refused) => refused,
    }
}

// Lets an admin's request through; anyone else is denied. Runs inside `require_device`.
pub async fn require_admin(request: Request, next: Next) -> Response {
    let admin = request
        .extensions()
        .get::<DeviceSession>()
        .is_some_and(|session| session.user.admin);
    if admin {
        next.run(request).await
    } else {
        ApiError::denied("Only the server's admin can manage people.").into_response()
    }
}

// `require_agent` again once the body is in, as `require_device_once_received`.
pub async fn require_agent_once_received(
    state: State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if request.body().is_end_stream() {
        return next.run(request).await;
    }
    match received(request).await {
        Ok(request) => require_agent(state, request, next).await,
        Err(refused) => refused,
    }
}

// Lets a request through with its `AgentContext`, or answers 401.
pub async fn require_agent(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(request.headers()) else {
        return ApiError::Unauthorized.into_response();
    };
    let directory = Arc::clone(&state.directory);
    let session = match blocking(move || Ok(directory.authenticate_agent(&token)?)).await {
        Ok(Some(session)) => session,
        Ok(None) => return ApiError::Unauthorized.into_response(),
        Err(error) => return error.into_response(),
    };
    // An agent token reaches its user's personal vault and spaces (docs/06 §4); a guest
    // with no space has nothing to reach.
    let directory = Arc::clone(&state.directory);
    let user = session.user.clone();
    match blocking(move || Ok(directory.vaults_of(&user)?)).await {
        Ok(vaults) if vaults.is_empty() => {
            return ApiError::denied("This account's agents have no vault to reach yet.")
                .into_response();
        }
        Ok(_) => {}
        Err(error) => return error.into_response(),
    }
    request
        .extensions_mut()
        .insert(AgentContext { user: session.user });
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn with_auth(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn bearer_tokens_are_read_case_insensitively_by_scheme() {
        assert_eq!(bearer(&with_auth("Bearer abc")), Some("abc".to_owned()));
        assert_eq!(bearer(&with_auth("bearer abc")), Some("abc".to_owned()));
        assert_eq!(bearer(&with_auth("Basic abc")), None);
        assert_eq!(bearer(&with_auth("Bearer")), None);
        assert_eq!(bearer(&HeaderMap::new()), None);
    }
}
