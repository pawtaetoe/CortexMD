mod common;

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{answer, repo, sent_body};
use github_sync::{Admin, AdminError, FixtureApi, InputType, Run, WorkflowInput};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

const RELEASE_YML: &str = "name: Release
on:
  push:
    tags: ['v*']
  workflow_dispatch:
    inputs:
      channel:
        description: Where to publish
        required: true
        type: choice
        options: [stable, beta]
        default: beta
      dry_run:
        type: boolean
        default: false
      retries:
        type: number
        default: 3
      note:
        description: Free text
jobs: {}
";

fn run(id: u64) -> Value {
    json!({
        "id": id, "name": "CI", "head_branch": "main", "event": "push", "status": "completed",
        "conclusion": "failure", "created_at": "2026-04-01T00:00:00Z",
        "run_started_at": "2026-04-01T00:00:10Z", "updated_at": "2026-04-01T00:02:15Z",
        "html_url": format!("https://github.com/o/r/actions/runs/{id}"),
    })
}

// GitHub's base64 wraps every 60 characters.
fn file_content(text: &str) -> Value {
    let encoded = STANDARD.encode(text);
    let wrapped: Vec<String> = encoded
        .as_bytes()
        .chunks(60)
        .map(|line| String::from_utf8(line.to_vec()).unwrap())
        .collect();
    json!({ "content": wrapped.join("\n"), "encoding": "base64" })
}

#[test]
fn a_page_of_runs_says_whether_a_later_one_holds_more() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/runs?per_page=30&page=2",
        200,
        json!({ "total_count": 61, "workflow_runs": [run(5)] }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/runs?per_page=30&page=3",
        200,
        json!({ "total_count": 60, "workflow_runs": [] }),
    );

    let admin = Admin::new(&api, NOW);
    let second = admin.runs(&repo(), 2).unwrap();
    let third = admin.runs(&repo(), 3).unwrap();

    assert!(second.more);
    assert!(!third.more);
    assert_eq!(
        second.runs[0],
        Run {
            id: 5,
            name: Some("CI".to_owned()),
            branch: Some("main".to_owned()),
            event: "push".to_owned(),
            status: Some("completed".to_owned()),
            conclusion: Some("failure".to_owned()),
            created_at: "2026-04-01T00:00:00Z".to_owned(),
            duration_secs: Some(125),
            url: "https://github.com/o/r/actions/runs/5".to_owned(),
        }
    );
    let shown = serde_json::to_value(&second).unwrap();
    assert_eq!(shown["runs"][0]["createdAt"], "2026-04-01T00:00:00Z");
}

#[test]
fn page_zero_is_refused_before_sending() {
    let api = FixtureApi::new();

    let error = Admin::new(&api, NOW).runs(&repo(), 0).unwrap_err();

    assert!(matches!(error, AdminError::Refused(_)));
    assert!(api.requests().is_empty());
}

#[test]
fn rerunning_and_cancelling_post_to_the_run() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/5/rerun-failed-jobs",
        201,
        json!({}),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/6/cancel",
        202,
        json!({}),
    );

    let admin = Admin::new(&api, NOW);
    admin.rerun_failed(&repo(), 5).unwrap();
    admin.cancel_run(&repo(), 6).unwrap();

    assert_eq!(api.pending(), 0);
}

#[test]
fn workflows_read_dispatch_inputs_from_their_files_and_skip_those_without_one() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/workflows?per_page=100&page=1",
        200,
        json!({ "total_count": 4, "workflows": [
            { "id": 1, "name": "Release", "path": ".github/workflows/release.yml", "state": "active" },
            { "id": 2, "name": "CI", "path": ".github/workflows/ci.yml", "state": "active" },
            { "id": 3, "name": "Old", "path": ".github/workflows/old.yml", "state": "disabled_manually" },
            { "id": 4, "name": "pages-build-deployment", "path": "dynamic/pages/pages-build-deployment", "state": "active" },
        ] }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/.github/workflows/release.yml",
        200,
        file_content(RELEASE_YML),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/.github/workflows/ci.yml",
        200,
        file_content("on: [push, pull_request]\njobs: {}\n"),
    );

    let listed = Admin::new(&api, NOW).workflows(&repo()).unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(api.requests().len(), 3);
    let dispatchable: Vec<bool> = listed.iter().map(|flow| flow.dispatchable).collect();
    assert_eq!(dispatchable, vec![true, false, false, false]);
    let expected = vec![
        WorkflowInput {
            name: "channel".to_owned(),
            description: Some("Where to publish".to_owned()),
            required: true,
            default: Some("beta".to_owned()),
            input_type: InputType::Choice,
            options: vec!["stable".to_owned(), "beta".to_owned()],
        },
        WorkflowInput {
            name: "dry_run".to_owned(),
            description: None,
            required: false,
            default: Some("false".to_owned()),
            input_type: InputType::Boolean,
            options: Vec::new(),
        },
        WorkflowInput {
            name: "retries".to_owned(),
            description: None,
            required: false,
            default: Some("3".to_owned()),
            input_type: InputType::Number,
            options: Vec::new(),
        },
        WorkflowInput {
            name: "note".to_owned(),
            description: Some("Free text".to_owned()),
            required: false,
            default: None,
            input_type: InputType::String,
            options: Vec::new(),
        },
    ];
    assert_eq!(listed[0].inputs, expected);
    let shown = serde_json::to_value(&listed[0]).unwrap();
    assert_eq!(shown["inputs"][0]["type"], "choice");
}

#[test]
fn a_bare_dispatch_trigger_takes_no_inputs_and_a_missing_file_none_at_all() {
    let jobs: String = (0..200)
        .map(|n| format!("  job{n}:\n    if: ${{{{ github.event_name == 'push' }}}}\n"))
        .collect();
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/workflows?per_page=100&page=1",
        200,
        json!({ "total_count": 2, "workflows": [
            { "id": 1, "name": "Manual", "path": ".github/workflows/manual.yml", "state": "active" },
            { "id": 2, "name": "Gone", "path": ".github/workflows/gone.yml", "state": "active" },
        ] }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/.github/workflows/manual.yml",
        200,
        file_content(&format!("on: workflow_dispatch\njobs:\n{jobs}")),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/.github/workflows/gone.yml",
        404,
        json!({ "message": "Not Found" }),
    );

    let listed = Admin::new(&api, NOW).workflows(&repo()).unwrap();

    assert!(listed[0].dispatchable);
    assert!(listed[0].inputs.is_empty());
    assert!(!listed[1].dispatchable);
}

#[test]
fn dispatching_posts_the_ref_and_inputs_as_text() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/workflows/1/dispatches",
        204,
        Value::Null,
    );
    let inputs = BTreeMap::from([
        ("channel".to_owned(), "stable".to_owned()),
        ("dry_run".to_owned(), "true".to_owned()),
    ]);

    Admin::new(&api, NOW)
        .dispatch(&repo(), 1, "main", &inputs)
        .unwrap();

    assert_eq!(
        sent_body(&api, 0),
        json!({ "ref": "main", "inputs": { "channel": "stable", "dry_run": "true" } })
    );
}
