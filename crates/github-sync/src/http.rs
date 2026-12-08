use std::time::Duration;

use cortex_sync_client::install_tls;
use reqwest::blocking::{Client, Response};
use reqwest::header::ACCEPT;
use serde_json::Value;

use crate::api::{ApiRequest, ApiResponse, GitHubApi, Method, NetworkError};

const API_ROOT: &str = "https://api.github.com";
const API_VERSION: &str = "2022-11-28";
const USER_AGENT: &str = "CortexMD";
const TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

// GitHub over HTTPS with a token the host keeps (docs/04 §2). The token goes only in the
// `Authorization` header: never stored, logged or printed, so this type has no `Debug`.
pub struct HttpApi {
    client: Client,
    token: String,
}

impl HttpApi {
    pub fn new(token: &str) -> Result<Self, NetworkError> {
        install_tls();
        let client = Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .map_err(network)?;
        Ok(Self {
            client,
            token: token.to_owned(),
        })
    }
}

impl GitHubApi for HttpApi {
    fn send(&self, request: &ApiRequest) -> Result<ApiResponse, NetworkError> {
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Patch => reqwest::Method::PATCH,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut builder = self
            .client
            .request(method, format!("{API_ROOT}{}", request.path))
            .bearer_auth(&self.token)
            .header(ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION);
        if let Some(body) = &request.body {
            builder = builder.json(body);
        }
        answer(builder.send().map_err(network)?)
    }
}

fn answer(response: Response) -> Result<ApiResponse, NetworkError> {
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let retry_after = header("retry-after").and_then(|value| value.parse().ok());
    let ratelimit_remaining = header("x-ratelimit-remaining").and_then(|value| value.parse().ok());
    let ratelimit_reset = header("x-ratelimit-reset").and_then(|value| value.parse().ok());
    let oauth_scopes = header("x-oauth-scopes");
    let accepted_scopes = header("x-accepted-oauth-scopes");
    let status = response.status().as_u16();
    let text = response.text().map_err(network)?;
    // An empty or non-JSON body is kept as text; callers treat it as not understood.
    let body = match text.trim() {
        "" => Value::Null,
        trimmed => serde_json::from_str(trimmed).unwrap_or(Value::String(text)),
    };
    Ok(ApiResponse {
        status,
        body,
        retry_after,
        ratelimit_remaining,
        ratelimit_reset,
        oauth_scopes,
        accepted_scopes,
    })
}

// Without the URL, which carries no token but may name a private repository.
fn network(error: reqwest::Error) -> NetworkError {
    NetworkError(error.without_url().to_string())
}
