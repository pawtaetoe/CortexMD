// Bearer-token checks (docs/02 §1, Authentication): device tokens for `/api/v1`, agent
// tokens for `/mcp`. A token of the other kind fails like a wrong one.

use std::sync::Arc;

use axum::extract::{Request, State};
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

// Lets a request through with its `DeviceSession`, or answers 401.
pub async fn require_device(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(request.headers()) else {
        return ApiError::Unauthorized.into_response();
    };
    let directory = Arc::clone(&state.directory);
    match blocking(move || Ok(directory.authenticate_device(&token)?)).await {
        Ok(Some(session)) => {
            request.extensions_mut().insert(session);
            next.run(request).await
        }
        Ok(None) => ApiError::Unauthorized.into_response(),
        Err(error) => error.into_response(),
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
