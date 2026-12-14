// JSON calls to the server's account routes (docs/agent/phase7-plan.md, 7a Contract): who
// this device is, its devices, agent tokens, people and Peers, and sign-in by email. The
// device token goes only from here to the server; the webview never sees it.

use std::time::Duration;

use cortex_sync_client::install_tls;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use vault_core::ErrorCode;

use crate::server_link::Session;

// A server that slow counts as offline, as for signing in.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

// How a call failed.
#[derive(Debug, PartialEq, Eq)]
pub enum ApiError {
    // Nothing answered in time.
    Offline,
    // The device token was refused: revoked, so signing in again is needed.
    Refused,
    // Too many tries; the seconds to wait when the server said.
    RateLimited(Option<u64>),
    // The server's error body (`{ code, message? }`), or INTERNAL for one it didn't send.
    Code(ErrorCode, Option<String>),
    // The answer didn't read as this build expects.
    Unexpected(String),
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(serde::Deserialize)]
struct ErrorBody {
    code: ErrorCode,
    message: Option<String>,
}

pub struct ServerApi {
    http: reqwest::Client,
}

impl ServerApi {
    pub fn new() -> Self {
        install_tls();
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("the HTTP client's TLS setup is built in");
        Self { http }
    }

    // `GET <path>` with the device token, read as `T`.
    pub async fn get<T: DeserializeOwned>(&self, session: &Session, path: &str) -> ApiResult<T> {
        read(self.send(self.request(session, Method::GET, path)).await?).await
    }

    // `GET <path>` with the device token, its body as bytes.
    pub async fn get_bytes(&self, session: &Session, path: &str) -> ApiResult<Vec<u8>> {
        let response = self.send(self.request(session, Method::GET, path)).await?;
        let bytes = response.bytes().await.map_err(|error| {
            eprintln!("The server's answer didn't arrive whole: {error}");
            ApiError::Offline
        })?;
        Ok(bytes.to_vec())
    }

    // `POST <path>` with `body` and the device token, read as `T`.
    pub async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
        body: &B,
    ) -> ApiResult<T> {
        let request = self.request(session, Method::POST, path).json(body);
        read(self.send(request).await?).await
    }

    // `POST <path>` with no body, read as `T`.
    pub async fn post_empty<T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
    ) -> ApiResult<T> {
        read(self.send(self.request(session, Method::POST, path)).await?).await
    }

    // `POST <path>` with no body; any answer body is ignored.
    pub async fn post_done(&self, session: &Session, path: &str) -> ApiResult<()> {
        self.send(self.request(session, Method::POST, path))
            .await
            .map(drop)
    }

    // `POST <path>` with `body`; any answer body is ignored.
    pub async fn post_done_with<B: Serialize>(
        &self,
        session: &Session,
        path: &str,
        body: &B,
    ) -> ApiResult<()> {
        let request = self.request(session, Method::POST, path).json(body);
        self.send(request).await.map(drop)
    }

    // `PATCH <path>` with `body`; any answer body is ignored.
    pub async fn patch_done<B: Serialize>(
        &self,
        session: &Session,
        path: &str,
        body: &B,
    ) -> ApiResult<()> {
        let request = self.request(session, Method::PATCH, path).json(body);
        self.send(request).await.map(drop)
    }

    // `PATCH <path>` with `body`, read as `T`.
    pub async fn patch<B: Serialize, T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
        body: &B,
    ) -> ApiResult<T> {
        let request = self.request(session, Method::PATCH, path).json(body);
        read(self.send(request).await?).await
    }

    // `PUT <path>` with `body`, read as `T`.
    pub async fn put<B: Serialize, T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
        body: &B,
    ) -> ApiResult<T> {
        let request = self.request(session, Method::PUT, path).json(body);
        read(self.send(request).await?).await
    }

    // `DELETE <path>`; any answer body is ignored.
    pub async fn delete(&self, session: &Session, path: &str) -> ApiResult<()> {
        self.send(self.request(session, Method::DELETE, path))
            .await
            .map(drop)
    }

    // `DELETE <path>`, read as `T`.
    pub async fn delete_read<T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
    ) -> ApiResult<T> {
        read(
            self.send(self.request(session, Method::DELETE, path))
                .await?,
        )
        .await
    }

    // `POST /api/v1/signin { email }` with no token; the server answers alike whether or not
    // the address has an account.
    pub async fn sign_in(&self, url: &str, email: &str) -> ApiResult<()> {
        let body = serde_json::json!({ "email": email });
        let request = self.http.post(format!("{url}/api/v1/signin")).json(&body);
        self.send(request).await.map(drop)
    }

    fn request(&self, session: &Session, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", session.url))
            .bearer_auth(&session.token)
    }

    // The answer when it succeeded, else why not.
    async fn send(&self, request: RequestBuilder) -> ApiResult<Response> {
        let response = request.send().await.map_err(|error| {
            eprintln!("The server didn't answer: {error}");
            ApiError::Offline
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        match status {
            StatusCode::UNAUTHORIZED => Err(ApiError::Refused),
            StatusCode::TOO_MANY_REQUESTS => Err(ApiError::RateLimited(retry_after(&response))),
            _ => {
                let body = response.json::<ErrorBody>().await.ok();
                let (code, message) = body.map_or((ErrorCode::Internal, None), |body| {
                    (body.code, body.message)
                });
                if code == ErrorCode::Internal {
                    eprintln!("The server answered {status}");
                }
                Err(ApiError::Code(code, message))
            }
        }
    }
}

async fn read<T: DeserializeOwned>(response: Response) -> ApiResult<T> {
    response.json().await.map_err(|error| {
        eprintln!("The server's answer didn't read: {error}");
        ApiError::Unexpected(error.to_string())
    })
}

fn retry_after(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode as Status};
    use axum::response::IntoResponse;
    use axum::routing::{delete, get, post};

    use super::*;

    // A stand-in server on a local port, answering only what each test routes, until aborted.
    pub(crate) async fn serve(app: Router) -> (String, tokio::task::AbortHandle) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, task.abort_handle())
    }

    async fn fake(app: Router) -> String {
        serve(app).await.0
    }

    pub(crate) fn session(url: &str) -> Session {
        Session {
            url: url.to_owned(),
            user: "alice".to_owned(),
            token: "cxd_device_token".to_owned(),
        }
    }

    #[tokio::test]
    async fn the_device_token_goes_with_each_call_and_answers_read_as_asked() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        let app = Router::new().route(
            "/api/v1/me",
            get(move |headers: HeaderMap| async move {
                let auth = headers["authorization"].to_str().unwrap().to_owned();
                kept.lock().unwrap().push(auth);
                axum::Json(serde_json::json!({ "user": "alice" }))
            }),
        );
        let url = fake(app).await;
        let me: serde_json::Value = ServerApi::new()
            .get(&session(&url), "/api/v1/me")
            .await
            .unwrap();
        assert_eq!(me["user"], "alice");
        assert_eq!(*seen.lock().unwrap(), ["Bearer cxd_device_token"]);
    }

    #[tokio::test]
    async fn failures_say_what_the_server_meant() {
        let app = Router::new()
            .route("/refused", get(|| async { Status::UNAUTHORIZED }))
            .route(
                "/limited",
                post(|| async { (Status::TOO_MANY_REQUESTS, [("retry-after", "30")]) }),
            )
            .route(
                "/denied",
                delete(|| async {
                    let body = serde_json::json!({ "code": "POLICY_DENIED", "message": "No." });
                    (Status::FORBIDDEN, axum::Json(body)).into_response()
                }),
            )
            .route("/broken", get(|| async { Status::BAD_GATEWAY }))
            .route("/odd", get(|| async { "not json" }));
        let url = fake(app).await;
        let api = ServerApi::new();
        let at = session(&url);
        let get = |path: &'static str| {
            let (api, at) = (&api, &at);
            async move { api.get::<serde_json::Value>(at, path).await }
        };
        assert_eq!(get("/refused").await, Err(ApiError::Refused));
        assert_eq!(
            api.post_empty::<serde_json::Value>(&at, "/limited").await,
            Err(ApiError::RateLimited(Some(30)))
        );
        assert_eq!(
            api.delete(&at, "/denied").await,
            Err(ApiError::Code(ErrorCode::PolicyDenied, Some("No.".into())))
        );
        assert_eq!(
            get("/broken").await,
            Err(ApiError::Code(ErrorCode::Internal, None))
        );
        assert!(matches!(get("/odd").await, Err(ApiError::Unexpected(_))));
    }

    #[tokio::test]
    async fn a_server_that_isnt_there_is_offline() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        assert_eq!(
            ServerApi::new().sign_in(&gone, "a@example.com").await,
            Err(ApiError::Offline)
        );
    }
}
