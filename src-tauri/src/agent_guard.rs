// Checks every request to the local MCP endpoint before rmcp sees it (docs/02 §6):
// - DNS rebinding: the `Host` must be this endpoint's loopback address, and no browser
//   `Origin` may be present (403).
// - The bearer token must match, in constant time (401).

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::agent_token::AgentToken;

#[derive(Clone)]
pub struct Guard {
    port: u16,
    token: AgentToken,
}

impl Guard {
    pub fn new(port: u16, token: AgentToken) -> Self {
        Self { port, token }
    }

    // The `Host` values the endpoint answers to, also given to rmcp's own check.
    pub fn allowed_hosts(port: u16) -> [String; 2] {
        [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
    }

    fn host_allowed(&self, request: &Request) -> bool {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .or_else(|| {
                request
                    .uri()
                    .authority()
                    .map(|authority| authority.as_str())
            });
        host.is_some_and(|host| {
            Self::allowed_hosts(self.port)
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(host))
        })
    }

    fn authorized(&self, headers: &HeaderMap) -> bool {
        let Some(value) = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
        else {
            return false;
        };
        match value.split_once(' ') {
            Some((scheme, token)) if scheme.eq_ignore_ascii_case("bearer") => {
                self.token.matches(token.trim())
            }
            _ => false,
        }
    }
}

pub async fn guard(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    if !guard.host_allowed(&request) || request.headers().contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !guard.authorized(request.headers()) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::routing::post;
    use tower::ServiceExt;

    use super::*;
    use crate::agent_token::tests::MemoryStore;

    const PORT: u16 = 47700;

    fn app() -> (Router, String) {
        let token = AgentToken::default();
        token.load(&MemoryStore::new(true));
        let value = token.value();
        let router = Router::new()
            .route("/mcp", post(|| async { "through" }))
            .layer(axum::middleware::from_fn_with_state(
                Guard::new(PORT, token),
                guard,
            ));
        (router, value)
    }

    async fn status(router: Router, headers: &[(&str, &str)]) -> StatusCode {
        let mut request = Request::post("/mcp");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = router
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        response.status()
    }

    #[tokio::test]
    async fn the_right_token_on_a_loopback_host_goes_through() {
        let (router, token) = app();
        let bearer = format!("Bearer {token}");
        for host in ["127.0.0.1:47700", "localhost:47700", "LOCALHOST:47700"] {
            let headers = [("host", host), ("authorization", &*bearer)];
            assert_eq!(status(router.clone(), &headers).await, StatusCode::OK);
        }
        let lower = format!("bearer {token}");
        let headers = [("host", "127.0.0.1:47700"), ("authorization", &*lower)];
        assert_eq!(status(router, &headers).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_missing_or_wrong_token_is_unauthorized() {
        let (router, token) = app();
        let host = ("host", "127.0.0.1:47700");
        assert_eq!(
            status(router.clone(), &[host]).await,
            StatusCode::UNAUTHORIZED
        );
        let mut wrong = token.into_bytes();
        wrong[0] = if wrong[0] == b'0' { b'1' } else { b'0' };
        let wrong = format!("Bearer {}", String::from_utf8(wrong).unwrap());
        for value in [&*wrong, "Bearer ", "Basic abc", "Bearer"] {
            let headers = [host, ("authorization", value)];
            assert_eq!(
                status(router.clone(), &headers).await,
                StatusCode::UNAUTHORIZED,
                "{value}",
            );
        }
    }

    #[tokio::test]
    async fn a_foreign_host_is_refused_even_with_the_token() {
        let (router, token) = app();
        let bearer = format!("Bearer {token}");
        for host in [
            "evil.example:47700",
            "127.0.0.1:47701",
            "127.0.0.1",
            "localhost",
            "[::1]:47700",
            "0.0.0.0:47700",
        ] {
            let headers = [("host", host), ("authorization", &*bearer)];
            assert_eq!(
                status(router.clone(), &headers).await,
                StatusCode::FORBIDDEN,
                "{host}",
            );
        }
        let headers = [("authorization", &*bearer)];
        assert_eq!(status(router, &headers).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn any_browser_origin_is_refused_even_with_the_token() {
        let (router, token) = app();
        let bearer = format!("Bearer {token}");
        for origin in ["http://127.0.0.1:47700", "https://evil.example", "null"] {
            let headers = [
                ("host", "127.0.0.1:47700"),
                ("authorization", &*bearer),
                ("origin", origin),
            ];
            assert_eq!(
                status(router.clone(), &headers).await,
                StatusCode::FORBIDDEN,
                "{origin}",
            );
        }
    }
}
