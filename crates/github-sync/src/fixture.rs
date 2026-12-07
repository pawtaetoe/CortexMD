// A `GitHubApi` replaying recorded exchanges in order, for tests: no live API in CI
// (docs/05 §4).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;

use crate::api::{ApiRequest, ApiResponse, GitHubApi, Method, NetworkError};

// One recorded request and what came back: an answer, or no answer at all.
#[derive(Clone, Debug, Deserialize)]
pub struct Exchange {
    pub method: Method,
    // Matched exactly, query included.
    pub path: String,
    // Text the request body must hold, such as a GraphQL operation name.
    #[serde(default)]
    pub body_contains: Vec<String>,
    #[serde(flatten)]
    pub reply: Reply,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Response(ApiResponse),
    // The request timed out or the connection dropped.
    NetworkError(String),
}

// Clones share one queue, so a test keeps a handle to the one it gave the mirror.
#[derive(Clone, Default)]
pub struct FixtureApi {
    state: Arc<Mutex<Replay>>,
}

#[derive(Default)]
struct Replay {
    queued: VecDeque<Exchange>,
    sent: Vec<ApiRequest>,
}

impl FixtureApi {
    pub fn new() -> Self {
        Self::default()
    }

    // Queues the exchanges of a JSON array after those already queued.
    pub fn push_json(&self, json: &str) -> serde_json::Result<()> {
        let exchanges: Vec<Exchange> = serde_json::from_str(json)?;
        self.replay().queued.extend(exchanges);
        Ok(())
    }

    // Every request sent so far, in order.
    pub fn requests(&self) -> Vec<ApiRequest> {
        self.replay().sent.clone()
    }

    // Exchanges not yet replayed.
    pub fn pending(&self) -> usize {
        self.replay().queued.len()
    }

    fn replay(&self) -> std::sync::MutexGuard<'_, Replay> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl GitHubApi for FixtureApi {
    // Panics on a request the recording doesn't expect next, so a test fails right there.
    fn send(&self, request: &ApiRequest) -> Result<ApiResponse, NetworkError> {
        let mut replay = self.replay();
        replay.sent.push(request.clone());
        let body = request
            .body
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        let Some(exchange) = replay.queued.pop_front() else {
            drop(replay);
            panic!(
                "no recorded exchange left for {:?} {} {body}",
                request.method, request.path,
            );
        };
        let matches = exchange.method == request.method
            && exchange.path == request.path
            && exchange
                .body_contains
                .iter()
                .all(|text| body.contains(text));
        if !matches {
            drop(replay);
            panic!(
                "expected {:?} {} holding {:?}, got {:?} {} {body}",
                exchange.method,
                exchange.path,
                exchange.body_contains,
                request.method,
                request.path,
            );
        }
        match exchange.reply {
            Reply::Response(response) => Ok(response),
            Reply::NetworkError(message) => Err(NetworkError(message)),
        }
    }
}
