// Actions workflow runs: list a page, re-run failed jobs, cancel (docs/04 §5).

use serde::{Deserialize, Serialize};
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, REPO_SCOPE};
use crate::api::Method;

const RUNS_PAGE_SIZE: u64 = 30;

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
    html_url: String,
}

impl Admin<'_> {
    // Newest first, 30 a page; `page` counts from 1.
    pub fn runs(&self, repo: &RepoName, page: u64) -> AdminResult<Runs> {
        if page == 0 {
            return Err(AdminError::Refused("Pages count from 1.".to_owned()));
        }
        let path = format!("/repos/{repo}/actions/runs?per_page={RUNS_PAGE_SIZE}&page={page}");
        let listed: RestRuns = self.get(repo, REPO_SCOPE, path)?;
        let runs = listed
            .workflow_runs
            .into_iter()
            .map(|run| Run {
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
