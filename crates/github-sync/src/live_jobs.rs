// A CI run's jobs and one job's log, read live (github-web plan, Logs).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use vault_core::RepoName;

use crate::api::ApiRequest;
use crate::error::ApiError;
use crate::job_log::{JobLog, parse_log};
use crate::live_writes::{GitHubLive, PAGE_SIZE};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepInfo {
    pub number: i64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

// `status` queued, in_progress or completed; `duration_secs` None while it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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

#[derive(Deserialize)]
struct RestJobs {
    jobs: Vec<RestJob>,
}

#[derive(Deserialize)]
struct RestJob {
    id: i64,
    name: String,
    status: String,
    conclusion: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    steps: Vec<StepInfo>,
}

impl RestJob {
    fn into_info(self) -> JobInfo {
        let duration_secs = took(
            &self.status,
            self.started_at.as_deref(),
            self.completed_at.as_deref(),
        );
        JobInfo {
            id: self.id,
            name: self.name,
            status: self.status,
            conclusion: self.conclusion,
            started_at: self.started_at,
            duration_secs,
            steps: self.steps,
            url: self.html_url.unwrap_or_default(),
        }
    }
}

// Seconds from a finished job's start to its end.
fn took(status: &str, started: Option<&str>, completed: Option<&str>) -> Option<i64> {
    if status != "completed" {
        return None;
    }
    let at = |text: &str| OffsetDateTime::parse(text, &Rfc3339).ok();
    let secs = (at(completed?)? - at(started?)?).whole_seconds();
    (secs >= 0).then_some(secs)
}

impl GitHubLive<'_> {
    // The latest attempt's jobs, in the order the run lists them.
    pub fn run_jobs(&self, repo: &RepoName, run: u64) -> Result<Vec<JobInfo>, ApiError> {
        let listed: RestJobs = self.get(format!(
            "/repos/{repo}/actions/runs/{run}/jobs?per_page={PAGE_SIZE}"
        ))?;
        Ok(listed.jobs.into_iter().map(RestJob::into_info).collect())
    }

    // The job's log, fetched once through GitHub's redirect and parsed into sections.
    pub fn job_log(&self, repo: &RepoName, job: u64) -> Result<JobLog, ApiError> {
        let found: RestJob = self.get(format!("/repos/{repo}/actions/jobs/{job}"))?;
        let path = format!("/repos/{repo}/actions/jobs/{job}/logs");
        let text = match self.send(&ApiRequest::get(path))? {
            Value::String(text) => text,
            Value::Null => String::new(),
            // A log that happened to read as JSON.
            other => other.to_string(),
        };
        Ok(parse_log(&text, found.html_url.unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_job_with_both_times_has_a_duration() {
        let start = Some("2026-12-14T09:00:00Z");
        let end = Some("2026-12-14T09:02:30Z");
        assert_eq!(took("completed", start, end), Some(150));
        assert_eq!(took("in_progress", start, end), None);
        assert_eq!(took("completed", None, end), None);
        assert_eq!(took("completed", end, start), None);
    }
}
