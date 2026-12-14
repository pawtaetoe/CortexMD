// Branches and CI runs read live from GitHub with the work token (space-repos plan, Phase C):
// read-only, never kept in the mirror. Offline is an error with code SERVER_OFFLINE. Re-run
// and cancel stay the admin calls in github_admin.rs.

use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{on_runtime, typed};

// One branch of a repository, newest commit first with the default branch leading.
// - `committed_at`: the last commit's time as GitHub writes it.
// - `ahead` and `behind`: commits against the default branch; None when skipped or capped.
#[derive(Clone, Deserialize)]
pub struct BranchInfo {
    pub repo: String,
    pub name: String,
    pub sha: String,
    pub committed_at: String,
    pub protected: bool,
    pub is_default: bool,
    pub ahead: Option<i64>,
    pub behind: Option<i64>,
}

// A CI run: `status` queued, in_progress or completed; `conclusion` only once completed.
// `duration_secs` is None while it runs; `url` opens its logs on github.com.
#[derive(Clone, Deserialize)]
pub struct RunInfo {
    pub repo: String,
    pub id: i64,
    pub workflow: Option<String>,
    pub branch: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub created_at: String,
    pub duration_secs: Option<i64>,
    pub url: String,
}

impl CortexApp {
    // Live; offline is an error.
    pub async fn github_branches(&self, repo: String) -> Result<Vec<BranchInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_branches(repo).await?) }).await
    }

    // Newest first across `repos`, with the work token; none for no repositories.
    pub async fn github_runs(&self, repos: Vec<String>) -> Result<Vec<RunInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_runs(repos).await?) }).await
    }
}
