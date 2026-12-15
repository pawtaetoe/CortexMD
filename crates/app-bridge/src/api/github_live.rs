// Branches, CI runs, their jobs and logs read live from GitHub with the work token
// (space-repos plan, Phase C; github-web plan): never kept in the mirror. Offline is an error
// with code SERVER_OFFLINE. Re-run and cancel go live with this token too; POLICY_DENIED
// names Actions: Read and write when it lacks them. The admin versions stay in
// github_admin.rs.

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

#[derive(Clone, Deserialize)]
pub struct StepInfo {
    pub number: i64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

// A run's job: `status` queued, in_progress or completed; `duration_secs` None while it runs.
#[derive(Clone, Deserialize)]
pub struct JobInfo {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub started_at: Option<String>,
    pub duration_secs: Option<i64>,
    pub steps: Vec<StepInfo>,
    pub url: String,
}

// Timestamp and colour codes stripped; `depth` counts nested groups.
#[derive(Clone, Deserialize)]
pub struct LogLine {
    pub text: String,
    pub error: bool,
    pub depth: i64,
}

// One top-level `##[group]` section. Sections follow the job's steps in order, but set-up
// and post sections may be named differently: pair by order and show the title.
#[derive(Clone, Deserialize)]
pub struct LogSection {
    pub title: String,
    pub lines: Vec<LogLine>,
    pub has_error: bool,
}

// - `first_error`: the index of the first section with an error.
// - `cut`: only the last 2 MB was kept.
// - `url`: the job on github.com, for the full log.
#[derive(Clone, Deserialize)]
pub struct JobLog {
    pub sections: Vec<LogSection>,
    pub first_error: Option<i64>,
    pub cut: bool,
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

    // The latest attempt's jobs with their steps.
    pub async fn github_run_jobs(
        &self,
        repo: String,
        run: i64,
    ) -> Result<Vec<JobInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_run_jobs(repo, run).await?) }).await
    }

    // Fetched once and parsed into sections; the failed one is `first_error`.
    pub async fn github_job_log(&self, repo: String, job: i64) -> Result<JobLog, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_job_log(repo, job).await?) }).await
    }

    pub async fn github_rerun_run(&self, repo: String, run: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_rerun_run(repo, run).await?) }).await
    }

    pub async fn github_rerun_failed_jobs(
        &self,
        repo: String,
        run: i64,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_rerun_failed_jobs(repo, run).await?) }).await
    }

    pub async fn github_cancel_run(&self, repo: String, run: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_cancel_run(repo, run).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::github::tests::with_vault;
    use crate::runtime::runtime;

    fn repo() -> String {
        "o/r".to_owned()
    }

    #[test]
    fn without_a_token_live_run_calls_say_so_and_bad_input_is_refused_first() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        runtime().block_on(async {
            let no_token = app.github_run_jobs(repo(), 7).await.err().unwrap();
            assert_eq!(no_token.code, "NOT_FOUND");
            assert!(no_token.message.contains("GitHub token"));
            assert_eq!(
                app.github_job_log(repo(), 70).await.err().unwrap().code,
                "NOT_FOUND"
            );
            let locked = app.github_rerun_run(repo(), 7).await.err().unwrap();
            assert_eq!(locked.code, "READ_ONLY");
            assert_eq!(
                locked.message,
                "o/r is read-only. Unlock it to make changes."
            );
            let unlocked = app.github_unlock(repo()).await.unwrap();
            assert!(unlocked.editable);
            assert_eq!(unlocked.reason, "unlocked");
            assert!(unlocked.unlocked_until.is_some());
            assert_eq!(
                app.github_rerun_run(repo(), 7).await.err().unwrap().code,
                "NOT_FOUND"
            );
            let bad = app.github_rerun_failed_jobs(repo(), 0).await.err().unwrap();
            assert_eq!(bad.code, "PATH_INVALID");
            let bad = app
                .github_cancel_run("o r".to_owned(), 7)
                .await
                .err()
                .unwrap();
            assert_eq!(bad.code, "PATH_INVALID");
        });
    }

    #[test]
    fn a_job_log_reads_as_the_bridge_types() {
        let parsed = app_core::github_sync::parse_log(
            "##[group]Run test\n##[endgroup]\n##[error]boom\n",
            "https://github.com/o/r/actions/runs/1/job/2".to_owned(),
        );

        let log: super::JobLog = crate::core_calls::typed(parsed).ok().unwrap();

        assert_eq!(log.first_error, Some(0));
        assert_eq!(log.sections[0].title, "Run test");
        assert!(log.sections[0].lines[0].error);
        assert_eq!(log.sections[0].lines[0].text, "boom");
    }
}
