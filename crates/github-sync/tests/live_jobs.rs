mod common;

use common::{answer, repo};
use github_sync::{FixtureApi, GitHubLive, StepInfo};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;
const JOB_URL: &str = "https://github.com/o/r/actions/runs/7/job/70";

fn job() -> Value {
    json!({
        "id": 70, "name": "test", "status": "completed", "conclusion": "failure",
        "started_at": "2026-12-14T09:00:00Z", "completed_at": "2026-12-14T09:04:10Z",
        "html_url": JOB_URL,
        "steps": [
            { "number": 1, "name": "Set up job", "status": "completed", "conclusion": "success" },
            { "number": 2, "name": "Run cargo test", "status": "completed", "conclusion": "failure" },
        ],
    })
}

#[test]
fn a_runs_jobs_carry_their_steps_and_how_long_they_took() {
    let api = FixtureApi::new();
    let running = json!({
        "id": 71, "name": "lint", "status": "in_progress", "conclusion": null,
        "started_at": "2026-12-14T09:00:00Z", "completed_at": null, "html_url": null,
    });
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/runs/7/jobs?per_page=100",
        200,
        json!({ "total_count": 2, "jobs": [job(), running] }),
    );

    let jobs = GitHubLive::new(&api, NOW).run_jobs(&repo(), 7).unwrap();

    assert_eq!(jobs[0].duration_secs, Some(250));
    assert_eq!(jobs[0].url, JOB_URL);
    assert_eq!(
        jobs[0].steps[1],
        StepInfo {
            number: 2,
            name: "Run cargo test".to_owned(),
            status: "completed".to_owned(),
            conclusion: Some("failure".to_owned()),
        }
    );
    assert_eq!(jobs[1].duration_secs, None);
    assert!(jobs[1].steps.is_empty());
    assert_eq!(jobs[1].url, "");
}

#[test]
fn a_jobs_log_is_read_as_text_and_opened_at_the_failure() {
    let api = FixtureApi::new();
    answer(&api, "GET", "/repos/o/r/actions/jobs/70", 200, job());
    let log = "2026-12-14T09:00:00.1Z ##[group]Run cargo test
2026-12-14T09:00:00.2Z cargo test --workspace
2026-12-14T09:00:00.3Z ##[endgroup]
2026-12-14T09:04:00.0Z test a ... \u{1b}[31mFAILED\u{1b}[0m
2026-12-14T09:04:09.0Z ##[error]Process completed with exit code 101.
";
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/jobs/70/logs",
        200,
        Value::String(log.to_owned()),
    );

    let parsed = GitHubLive::new(&api, NOW).job_log(&repo(), 70).unwrap();

    assert_eq!(parsed.url, JOB_URL);
    assert_eq!(parsed.first_error, Some(0));
    let section = &parsed.sections[0];
    assert_eq!(section.title, "Run cargo test");
    assert_eq!(section.lines[1].text, "test a ... FAILED");
    assert!(section.lines[2].error);
    assert!(!parsed.cut);
}

#[test]
fn an_empty_log_has_no_sections() {
    let api = FixtureApi::new();
    answer(&api, "GET", "/repos/o/r/actions/jobs/70", 200, job());
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/jobs/70/logs",
        200,
        Value::Null,
    );

    let parsed = GitHubLive::new(&api, NOW).job_log(&repo(), 70).unwrap();

    assert!(parsed.sections.is_empty());
}
