// Pull requests as the mirror holds them (space-repos plan, Phase C). These are the agreed
// definitions with stub bodies, so the views build; the PR mirroring lane's file replaces this.

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::github::{IssueComment, QueuedChange, QueuedWrite};
use crate::core_calls::invalid;

#[derive(Clone, Deserialize)]
pub struct PullSummary {
    pub pull: String, // owner/name#number
    pub title: String,
    pub state: String, // open, closed or merged
    pub draft: bool,
    pub author: Option<String>,
    pub head: String,           // head branch
    pub base: String,           // base branch
    pub review: Option<String>, // approved, changes_requested or review_required
    pub checks: Option<String>, // success, failure or pending
    pub updated_at: String,
    pub pending: bool, // a queued comment waits
}

pub struct PullDetail {
    pub summary: PullSummary,
    pub body: String,
    pub created_at: String,
    pub comments: Vec<IssueComment>, // from api/github.rs
    pub changes: Vec<QueuedChange>,  // from api/github.rs
}

const SOON: &str = "Pull requests aren’t available yet.";

impl CortexApp {
    // Newest updated first; an empty list returns nothing.
    pub async fn github_pulls(
        &self,
        repos: Vec<String>,
        state: String,
    ) -> Result<Vec<PullSummary>, BridgeError> {
        let _ = (repos, state);
        Ok(Vec::new())
    }

    pub async fn github_pull(&self, pull: String) -> Result<PullDetail, BridgeError> {
        let _ = pull;
        Err(invalid(SOON))
    }

    pub async fn github_comment_on_pull(
        &self,
        pull: String,
        body: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let _ = (pull, body);
        Err(invalid(SOON))
    }
}
