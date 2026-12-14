mod common;

use common::{answer, repo};
use github_sync::{ApiError, Branch, FixtureApi, compare_branches, list_branches, list_runs};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;
const BRANCHES_PATH: &str = "/repos/o/r/branches?protected=true&per_page=100";

fn graphql(api: &FixtureApi, data: Value) {
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query Branches", "\"name\":\"r\",\"owner\":\"o\""],
        "response": { "status": 200, "body": { "data": data } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

fn ref_node(name: &str, oid: &str, date: &str) -> Value {
    json!({ "name": name, "target": { "oid": oid, "committedDate": date } })
}

#[test]
fn branches_come_newest_first_with_protection_and_the_default_named() {
    let api = FixtureApi::new();
    graphql(
        &api,
        json!({ "repository": {
            "defaultBranchRef": { "name": "main" },
            "refs": { "nodes": [
                ref_node("feature/login", "bbb", "2026-12-10T09:00:00Z"),
                ref_node("main", "aaa", "2026-12-12T09:00:00Z"),
                { "name": "empty", "target": null },
            ] },
        } }),
    );
    answer(&api, "GET", BRANCHES_PATH, 200, json!([{ "name": "main" }]));

    let listed = list_branches(&api, NOW, &repo()).unwrap();

    assert_eq!(listed.default_branch, "main");
    assert_eq!(
        listed.branches,
        vec![
            Branch {
                name: "main".to_owned(),
                sha: "aaa".to_owned(),
                committed_at: "2026-12-12T09:00:00Z".to_owned(),
                protected: true,
            },
            Branch {
                name: "feature/login".to_owned(),
                sha: "bbb".to_owned(),
                committed_at: "2026-12-10T09:00:00Z".to_owned(),
                protected: false,
            },
        ]
    );
}

#[test]
fn a_repository_the_token_cannot_see_is_refused() {
    let api = FixtureApi::new();
    graphql(&api, json!({ "repository": null }));

    let error = list_branches(&api, NOW, &repo()).unwrap_err();

    assert!(matches!(error, ApiError::Refused { status: 404, .. }));
}

#[test]
fn an_unreachable_github_is_a_network_error() {
    let api = FixtureApi::new();
    let dropped = json!([{ "method": "POST", "path": "/graphql", "network_error": "timed out" }]);
    api.push_json(&dropped.to_string()).unwrap();

    let error = list_branches(&api, NOW, &repo()).unwrap_err();

    assert!(matches!(error, ApiError::Network(_)));
}

#[test]
fn a_comparison_reads_ahead_and_behind_with_slashes_kept_in_names() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/compare/main...feature/log%20in?per_page=1",
        200,
        json!({ "ahead_by": 3, "behind_by": 7, "commits": [] }),
    );

    let counts = compare_branches(&api, NOW, &repo(), "main", "feature/log in").unwrap();

    assert_eq!(counts, (3, 7));
}

#[test]
fn runs_list_newest_first_with_how_long_a_finished_one_took() {
    let api = FixtureApi::new();
    let finished = json!({
        "id": 9, "name": "CI", "head_branch": "main", "event": "push", "status": "completed",
        "conclusion": "success", "created_at": "2026-12-12T09:00:00Z",
        "run_started_at": "2026-12-12T09:00:05Z", "updated_at": "2026-12-12T09:03:05Z",
        "html_url": "https://github.com/o/r/actions/runs/9",
    });
    let running = json!({
        "id": 10, "name": "CI", "head_branch": null, "event": "push", "status": "in_progress",
        "conclusion": null, "created_at": "2026-12-12T10:00:00Z",
        "run_started_at": "2026-12-12T10:00:05Z", "updated_at": "2026-12-12T10:01:00Z",
        "html_url": "https://github.com/o/r/actions/runs/10",
    });
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/runs?per_page=30&page=1",
        200,
        json!({ "total_count": 2, "workflow_runs": [finished, running] }),
    );

    let runs = list_runs(&api, NOW, &repo()).unwrap();

    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].duration_secs, Some(180));
    assert_eq!(runs[1].duration_secs, None);
    assert_eq!(runs[1].branch, None);
}

#[test]
fn a_refused_token_fails_a_run_listing() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/runs?per_page=30&page=1",
        401,
        json!({ "message": "Bad credentials" }),
    );

    assert_eq!(
        list_runs(&api, NOW, &repo()).unwrap_err(),
        ApiError::Unauthorized
    );
}
