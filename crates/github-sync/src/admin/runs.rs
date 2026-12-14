// Actions workflow runs: list a page, re-run failed jobs, cancel (docs/04 §5).

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, REPO_SCOPE};
use crate::api::{ApiRequest, Method};
use crate::error::ApiError;
use crate::remote::Remote;

const RUNS_PAGE_SIZE: u64 = 30;

// `duration_secs`: how long a finished run took; none while it still runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: u64,
    pub name: Option<String>,
    pub branch: Option<String>,
    pub event: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub created_at: String,
    pub duration_secs: Option<i64>,
    pub url: String,
}

// `more`: a later page holds more runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Runs {
    pub runs: Vec<Run>,
    pub more: bool,
}

#[derive(Deserialize)]
struct RestRuns {
    total_count: u64,
    workflow_runs: Vec<RestRun>,
}

#[derive(Deserialize)]
struct RestRun {
    id: u64,
    name: Option<String>,
    head_branch: Option<String>,
    event: String,
    status: Option<String>,
    conclusion: Option<String>,
    created_at: String,
    run_started_at: Option<String>,
    updated_at: Option<String>,
    html_url: String,
}

// One page of a repository's runs, newest first, or only those of `head_sha`: what the admin
// tier and the everyday token's lists both send and read.
pub(crate) fn fetch_runs(
    remote: &Remote<'_>,
    repo: &RepoName,
    head_sha: Option<&str>,
    page: u64,
) -> Result<Runs, ApiError> {
    let filter = head_sha.map_or_else(String::new, |sha| {
        format!("head_sha={}&", utf8_percent_encode(sha, NON_ALPHANUMERIC))
    });
    let path = format!("/repos/{repo}/actions/runs?{filter}per_page={RUNS_PAGE_SIZE}&page={page}");
    let listed: RestRuns = remote.get(path)?;
    let runs = listed
        .workflow_runs
        .into_iter()
        .map(|run| Run {
            duration_secs: took(&run),
            id: run.id,
            name: run.name,
            branch: run.head_branch,
            event: run.event,
            status: run.status,
            conclusion: run.conclusion,
            created_at: run.created_at,
            url: run.html_url,
        })
        .collect();
    Ok(Runs {
        runs,
        more: page.saturating_mul(RUNS_PAGE_SIZE) < listed.total_count,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAction {
    Rerun,
    RerunFailed,
    Cancel,
}

// Re-runs or cancels a run: what the admin tier and the everyday token both send.
pub(crate) fn run_action(
    remote: &Remote<'_>,
    repo: &RepoName,
    id: u64,
    action: RunAction,
) -> Result<(), ApiError> {
    let verb = match action {
        RunAction::Rerun => "rerun",
        RunAction::RerunFailed => "rerun-failed-jobs",
        RunAction::Cancel => "cancel",
    };
    let path = format!("/repos/{repo}/actions/runs/{id}/{verb}");
    remote.call(&ApiRequest::bare(Method::Post, path))?;
    Ok(())
}

// Seconds from a finished run's start to its last update.
fn took(run: &RestRun) -> Option<i64> {
    if run.status.as_deref() != Some("completed") {
        return None;
    }
    let at = |text: &str| OffsetDateTime::parse(text, &Rfc3339).ok();
    let started = at(run.run_started_at.as_deref()?)?;
    let ended = at(run.updated_at.as_deref()?)?;
    let secs = (ended - started).whole_seconds();
    (secs >= 0).then_some(secs)
}

impl Admin<'_> {
    // Newest first, 30 a page; `page` counts from 1.
    pub fn runs(&self, repo: &RepoName, page: u64) -> AdminResult<Runs> {
        if page == 0 {
            return Err(AdminError::Refused("Pages count from 1.".to_owned()));
        }
        fetch_runs(&self.remote, repo, None, page).map_err(|error| self.failed(repo, error))
    }

    pub fn rerun_failed(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        run_action(&self.remote, repo, id, RunAction::RerunFailed)
            .map_err(|error| self.failed(repo, error))
    }

    pub fn cancel_run(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        run_action(&self.remote, repo, id, RunAction::Cancel)
            .map_err(|error| self.failed(repo, error))
    }

    fn failed(&self, repo: &RepoName, error: ApiError) -> AdminError {
        AdminError::from_api(error, self.remote.refusal(), Some(repo), REPO_SCOPE)
    }
}
