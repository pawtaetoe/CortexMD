// Pull requests from the GitHub mirror (space-repos plan, Phase C): the list, one in full,
// and comments queued until the next refresh sends them. Pull requests are named
// `owner/repo#12`. Merging and reviewing stay on github.com.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::github::{IssueComment, QueuedChange, QueuedWrite, RawOp, change};
use crate::core_calls::{invalid, on_runtime, typed};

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

#[derive(Deserialize)]
struct RawPull {
    summary: PullSummary,
    body: String,
    created_at: String,
    comments: Vec<IssueComment>,
    ops: Vec<RawOp>,
}

fn detail(raw: RawPull) -> PullDetail {
    PullDetail {
        summary: raw.summary,
        body: raw.body,
        created_at: raw.created_at,
        comments: raw.comments,
        changes: raw.ops.into_iter().map(change).collect(),
    }
}

impl CortexApp {
    // The pull requests of `repos`, newest updated first; `state` open, closed, merged or all.
    // An empty list returns nothing.
    pub async fn github_pulls(
        &self,
        repos: Vec<String>,
        state: String,
    ) -> Result<Vec<PullSummary>, BridgeError> {
        let app = Arc::clone(&self.app);
        let state = typed(json!(state))
            .map_err(|_| invalid("Show open, closed or merged pull requests."))?;
        on_runtime(async move { typed(app.github_pulls(repos, state).await?) }).await
    }

    // One pull request with its last comments and queued changes.
    pub async fn github_pull(&self, pull: String) -> Result<PullDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(detail(typed(app.github_pull(pull).await?)?)) }).await
    }

    // Queues a comment; it shows pending on the pull request until it is sent.
    pub async fn github_comment_on_pull(
        &self,
        pull: String,
        body: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_comment_on_pull(pull, body).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use app_core::github_sync::{FixtureApi, Mirror, RepoName};

    use crate::api::github::tests::with_vault;
    use crate::runtime::runtime;

    // Brings github-sync's recorded pull requests of `o/r` into the vault's mirror, through a
    // second connection as a refresh round would: draft #12, merged #11, closed #10, open #9.
    fn mirror_pulls(dir: &std::path::Path) {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../github-sync/tests/fixtures/pulls_first.json");
        let api = FixtureApi::new();
        api.push_json(&std::fs::read_to_string(fixture).unwrap())
            .unwrap();
        let db = dir.join("CortexMD/.cortex/github.db");
        let mut mirror = Mirror::open(&db, Some(Box::new(api))).unwrap();
        let repo = RepoName::parse("o/r").unwrap();
        let report = mirror.refresh_pulls(&[repo]).unwrap();
        assert_eq!(report.pulls, 4);
    }

    fn repos() -> Vec<String> {
        vec!["o/r".to_owned()]
    }

    #[test]
    fn nothing_mirrored_lists_nothing_and_bad_input_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        runtime().block_on(async {
            assert!(
                app.github_pulls(repos(), "open".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                app.github_pulls(Vec::new(), "all".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            let bad = app.github_pulls(repos(), "draft".to_owned()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
            let bad = app.github_pulls(vec!["o r".to_owned()], "open".to_owned());
            assert_eq!(bad.await.err().unwrap().code, "PATH_INVALID");
            let missing = app.github_pull("o/r#3".to_owned()).await;
            assert_eq!(missing.err().unwrap().code, "NOT_FOUND");
            let bad = app.github_pull("o/r".to_owned()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
            let missing = app.github_comment_on_pull("o/r#3".to_owned(), "Hi".to_owned());
            assert_eq!(missing.await.err().unwrap().code, "NOT_FOUND");
        });
    }

    #[test]
    fn pull_requests_are_listed_by_state_read_in_full_and_commented_on() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        mirror_pulls(dir.path());
        runtime().block_on(async {
            let all = app.github_pulls(repos(), "all".to_owned()).await.unwrap();
            let names: Vec<&str> = all.iter().map(|pull| pull.pull.as_str()).collect();
            assert_eq!(names, ["o/r#12", "o/r#11", "o/r#10", "o/r#9"]);
            let open = app.github_pulls(repos(), "open".to_owned()).await.unwrap();
            assert_eq!(open.len(), 2);
            let merged = app
                .github_pulls(repos(), "merged".to_owned())
                .await
                .unwrap();
            assert_eq!(merged.len(), 1);
            let merged = &merged[0];
            assert_eq!(merged.pull, "o/r#11");
            assert_eq!(merged.state, "merged");
            assert_eq!(merged.review.as_deref(), Some("approved"));
            assert_eq!(merged.checks.as_deref(), Some("success"));
            let closed = app
                .github_pulls(repos(), "closed".to_owned())
                .await
                .unwrap();
            assert_eq!(closed[0].review.as_deref(), Some("changes_requested"));
            assert_eq!(closed[0].checks.as_deref(), Some("failure"));

            let week = app.github_pull("o/r#12".to_owned()).await.unwrap();
            assert!(week.summary.draft);
            assert_eq!(week.summary.review.as_deref(), Some("review_required"));
            assert_eq!(week.summary.checks.as_deref(), Some("pending"));
            assert_eq!(
                (week.summary.head.as_str(), week.summary.base.as_str()),
                ("week-view", "main")
            );
            assert_eq!(week.body, "Closes #1");
            assert_eq!(week.created_at, "2026-12-04T09:00:00Z");
            assert_eq!(week.comments.len(), 1);
            assert!(week.changes.is_empty());

            let empty = app.github_comment_on_pull("o/r#12".to_owned(), " ".to_owned());
            assert_eq!(empty.await.err().unwrap().code, "PATH_INVALID");
            let queued = app
                .github_comment_on_pull("o/r#12".to_owned(), "Ship it".to_owned())
                .await
                .unwrap();
            assert_eq!(queued.status, "pending");
            assert_eq!(queued.target, "o/r#12");
            let week = app.github_pull("o/r#12".to_owned()).await.unwrap();
            assert!(week.summary.pending);
            assert_eq!(week.comments.len(), 2);
            assert!(week.comments[1].pending);
            assert_eq!(week.changes.len(), 1);
            assert_eq!(week.changes[0].kind, "comment_on_pull");
            assert_eq!(week.changes[0].status, "pending");
            let listed = app.github_pulls(repos(), "open".to_owned()).await.unwrap();
            assert!(listed[0].pending);
        });
    }
}
