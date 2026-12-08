use serde::{Deserialize, Serialize};
use serde_json::Value;

// GitHub's REST and GraphQL endpoints behind one call, so tests replay recorded answers.
pub trait GitHubApi: Send {
    // One request; `Err` only when no answer came back, though it may have reached GitHub.
    fn send(&self, request: &ApiRequest) -> Result<ApiResponse, NetworkError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
    Patch,
    Put,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiRequest {
    pub method: Method,
    // Path and query under the API root, as `/repos/o/r/issues?state=all`.
    pub path: String,
    pub body: Option<Value>,
}

// An answer with the headers refresh and replay act on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiResponse {
    pub status: u16,
    pub body: Value,
    // `retry-after`, in seconds.
    pub retry_after: Option<u64>,
    // `x-ratelimit-remaining`.
    pub ratelimit_remaining: Option<u64>,
    // `x-ratelimit-reset`, in Unix seconds.
    pub ratelimit_reset: Option<i64>,
    // `x-oauth-scopes`; only classic tokens send it.
    pub oauth_scopes: Option<String>,
    // `x-accepted-oauth-scopes`: the scopes the endpoint takes, any one enough.
    pub accepted_scopes: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("GitHub could not be reached: {0}")]
pub struct NetworkError(pub String);

impl ApiRequest {
    pub(crate) fn get(path: String) -> Self {
        Self {
            method: Method::Get,
            path,
            body: None,
        }
    }

    pub(crate) fn bare(method: Method, path: String) -> Self {
        Self {
            method,
            path,
            body: None,
        }
    }

    pub(crate) fn with_body(method: Method, path: String, body: Value) -> Self {
        Self {
            method,
            path,
            body: Some(body),
        }
    }
}
