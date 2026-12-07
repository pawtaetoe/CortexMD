mod common;

use common::{answer, repo, sent_body};
use github_sync::{Admin, AdminError, Enforcement, FixtureApi, Ruleset};
use serde_json::json;

const NOW: i64 = 1_765_000_000;

#[test]
fn only_the_repositorys_own_rulesets_are_listed() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/rulesets?includes_parents=false&per_page=100&page=1",
        200,
        json!([{ "id": 42, "name": "main", "target": "branch", "enforcement": "evaluate", "source_type": "Repository" }]),
    );

    let listed = Admin::new(&api, NOW).rulesets(&repo()).unwrap();

    let expected = vec![Ruleset {
        id: 42,
        name: "main".to_owned(),
        target: Some("branch".to_owned()),
        enforcement: Enforcement::Evaluate,
    }];
    assert_eq!(listed, expected);
}

#[test]
fn one_ruleset_keeps_githubs_conditions_and_rules() {
    let api = FixtureApi::new();
    let rules = json!([{ "type": "deletion" }]);
    let conditions = json!({ "ref_name": { "include": ["refs/heads/main"], "exclude": [] } });
    answer(
        &api,
        "GET",
        "/repos/o/r/rulesets/42",
        200,
        json!({ "id": 42, "name": "main", "target": "branch", "enforcement": "active", "conditions": conditions, "rules": rules }),
    );

    let ruleset = Admin::new(&api, NOW).ruleset(&repo(), 42).unwrap();

    assert_eq!(ruleset.enforcement, Enforcement::Active);
    assert_eq!(ruleset.rules, rules);
    assert_eq!(ruleset.conditions, conditions);
}

#[test]
fn enforcement_is_put_alone() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/rulesets/42",
        200,
        json!({ "id": 42 }),
    );

    Admin::new(&api, NOW)
        .set_enforcement(&repo(), 42, Enforcement::Disabled)
        .unwrap();

    assert_eq!(sent_body(&api, 0), json!({ "enforcement": "disabled" }));
}

#[test]
fn the_template_protects_the_default_branch_with_the_rules_asked_for() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/rulesets",
        201,
        json!({ "id": 99 }),
    );

    let id = Admin::new(&api, NOW)
        .protect_default(&repo(), true, true)
        .unwrap();

    assert_eq!(id, 99);
    let body = sent_body(&api, 0);
    assert_eq!(body["name"], "Protect default branch");
    assert_eq!(body["target"], "branch");
    assert_eq!(body["enforcement"], "active");
    assert_eq!(
        body["conditions"]["ref_name"]["include"],
        json!(["~DEFAULT_BRANCH"])
    );
    assert_eq!(body["rules"][0]["type"], "pull_request");
    assert_eq!(
        body["rules"][0]["parameters"]["required_approving_review_count"],
        0
    );
    assert_eq!(body["rules"][1], json!({ "type": "non_fast_forward" }));
}

#[test]
fn blocking_force_pushes_alone_sends_one_rule() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/rulesets",
        201,
        json!({ "id": 100 }),
    );

    Admin::new(&api, NOW)
        .protect_default(&repo(), false, true)
        .unwrap();

    assert_eq!(
        sent_body(&api, 0)["rules"],
        json!([{ "type": "non_fast_forward" }])
    );
}

#[test]
fn a_template_with_no_rule_is_refused_before_sending() {
    let api = FixtureApi::new();

    let error = Admin::new(&api, NOW)
        .protect_default(&repo(), false, false)
        .unwrap_err();

    assert!(matches!(error, AdminError::Refused(_)));
    assert!(api.requests().is_empty());
}

#[test]
fn a_refused_ruleset_reads_as_githubs_reasons() {
    let api = FixtureApi::new();
    let body = json!({
        "message": "Validation Failed",
        "errors": ["Name must be unique"],
    });
    answer(&api, "POST", "/repos/o/r/rulesets", 422, body);

    let error = Admin::new(&api, NOW)
        .protect_default(&repo(), true, false)
        .unwrap_err();

    assert_eq!(
        error,
        AdminError::Refused("Name must be unique.".to_owned())
    );
}
