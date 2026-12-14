// Actions workflow runs: list a page, re-run failed jobs, cancel (docs/04 §5).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, REPO_SCOPE};
use crate::api::Method;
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

// One page of a repository's runs, newest first: what the admin tier and the everyday
// token's read-only list both send and read.
pub(crate) fn fetch_runs(
    remote: &Remote<'_>,
    repo: &RepoName,
    page: u64,
) -> Result<Runs, ApiError> {
    let path = format!("/repos/{repo}/actions/runs?per_page={RUNS_PAGE_SIZE}&page={page}");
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
        fetch_runs(&self.remote, repo, page).map_err(|error| {
            AdminError::from_api(error, self.remote.refusal(), Some(repo), REPO_SCOPE)
        })
    }

    pub fn rerun_failed(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        let path = format!("/repos/{repo}/actions/runs/{id}/rerun-failed-jobs");
        self.act(repo, Method::Post, path)?;
        Ok(())
    }

    pub fn cancel_run(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        self.act(
            repo,
            Method::Post,
            format!("/repos/{repo}/actions/runs/{id}/cancel"),
        )?;
        Ok(())
    }
}
