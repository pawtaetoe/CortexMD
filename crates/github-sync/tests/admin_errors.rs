// How admin failures read: one case per way GitHub answers (docs/04 §5, Scope Errors).

mod common;

use common::{answer, answer_with, repo};
use github_sync::{Admin, AdminError, FixtureApi};
use serde_json::json;

const NOW: i64 = 1_765_000_000;
const COLLABORATORS: &str = "/repos/o/r/collaborators?affiliation=direct&per_page=100&page=1";

fn collaborators_error(api: &FixtureApi) -> AdminError {
    Admin::new(api, NOW).collaborators(&repo()).unwrap_err()
}

#[test]
fn a_token_missing_every_accepted_scope_is_told_the_one_to_add() {
    let api = FixtureApi::new();
    answer_with(
        &api,
        "GET",
        COLLABORATORS,
        json!({
            "status": 403,
            "body": { "message": "Resource not accessible by integration" },
            "oauth_scopes": "read:user",
            "accepted_scopes": "repo",
        }),
    );

    assert_eq!(
        collaborators_error(&api),
        AdminError::Denied("This needs the admin token's repo scope.".to_owned())
    );
}

#[test]
fn a_token_with_the_scope_but_no_rights_is_told_it_has_no_admin_access() {
    let api = FixtureApi::new();
    answer_with(
        &api,
        "GET",
        COLLABORATORS,
        json!({
            "status": 403,
            "body": { "message": "Must have admin rights to Repository." },
            "oauth_scopes": "repo, gist",
            "accepted_scopes": "repo",
        }),
    );

    assert_eq!(
        collaborators_error(&api),
        AdminError::Denied("The admin token has no admin access to o/r.".to_owned())
    );
}

#[test]
fn a_scope_implied_by_one_held_counts_as_held() {
    let api = FixtureApi::new();
    answer_with(
        &api,
        "GET",
        "/repos/o/r/hooks?per_page=100&page=1",
        json!({
            "status": 404,
            "body": { "message": "Not Found" },
            "oauth_scopes": "admin:repo_hook",
            "accepted_scopes": "read:repo_hook",
        }),
    );

    let error = Admin::new(&api, NOW).hooks(&repo()).unwrap_err();

    assert_eq!(
        error,
        AdminError::Denied("The admin token has no admin access to o/r.".to_owned())
    );
}

#[test]
fn a_not_found_without_scope_headers_is_no_access() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        COLLABORATORS,
        404,
        json!({ "message": "Not Found" }),
    );

    assert_eq!(
        collaborators_error(&api),
        AdminError::Denied("The admin token has no admin access to o/r.".to_owned())
    );
}

#[test]
fn a_forbidden_action_github_explains_reads_as_its_reason() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/5/rerun-failed-jobs",
        403,
        json!({ "message": "This workflow is already running" }),
    );

    let error = Admin::new(&api, NOW).rerun_failed(&repo(), 5).unwrap_err();

    assert_eq!(
        error,
        AdminError::Refused("This workflow is already running.".to_owned())
    );
}

#[test]
fn validation_errors_read_as_plain_sentences() {
    let api = FixtureApi::new();
    let body = json!({
        "message": "Validation Failed",
        "errors": [
            { "resource": "PublicKey", "code": "custom", "field": "key", "message": "key is already in use" },
            { "resource": "PublicKey", "code": "missing_field", "field": "title" },
        ],
    });
    answer(&api, "POST", "/repos/o/r/keys", 422, body);

    let error = Admin::new(&api, NOW)
        .add_deploy_key(&repo(), "", "ssh-ed25519 AAAA", true)
        .unwrap_err();

    assert_eq!(
        error,
        AdminError::Refused("Key is already in use. Title is missing.".to_owned())
    );
}

#[test]
fn a_refusal_with_only_a_message_reads_as_that_message() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/topics",
        422,
        json!({ "message": "Topics must start with a lowercase letter or number" }),
    );

    let error = Admin::new(&api, NOW)
        .set_topics(&repo(), &["Bad Topic".to_owned()])
        .unwrap_err();

    assert_eq!(
        error,
        AdminError::Refused("Topics must start with a lowercase letter or number.".to_owned())
    );
}

#[test]
fn a_refused_token_asks_for_another() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        COLLABORATORS,
        401,
        json!({ "message": "Bad credentials" }),
    );

    assert_eq!(collaborators_error(&api), AdminError::BadToken);
}

#[test]
fn no_answer_and_a_failing_github_both_read_as_unreachable() {
    let api = FixtureApi::new();
    let dropped = json!([{ "method": "GET", "path": COLLABORATORS, "network_error": "timed out" }]);
    api.push_json(&dropped.to_string()).unwrap();
    answer(&api, "GET", COLLABORATORS, 502, json!({}));

    assert_eq!(collaborators_error(&api), AdminError::Unreachable);
    assert_eq!(collaborators_error(&api), AdminError::Unreachable);
    assert_eq!(
        AdminError::Unreachable.to_string(),
        "GitHub can't be reached. Nothing was changed."
    );
}

#[test]
fn a_rate_limit_says_when_requests_may_start_again() {
    let api = FixtureApi::new();
    answer_with(
        &api,
        "GET",
        COLLABORATORS,
        json!({
            "status": 403,
            "body": { "message": "API rate limit exceeded" },
            "ratelimit_remaining": 0,
            "ratelimit_reset": NOW + 600,
        }),
    );

    assert_eq!(
        collaborators_error(&api),
        AdminError::RateLimited { until: NOW + 600 }
    );
}
