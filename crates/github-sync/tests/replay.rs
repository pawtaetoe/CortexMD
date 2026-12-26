mod common;

use common::{issue, now, push, repo, seeded};
use github_sync::{
    BoardScope, Error, FieldConflict, FieldValue, FixtureApi, IssueDraft, IssueEdit, Keep, Method,
    Mirror, OpPayload, OpStatus, Origin, OutboxFilter, OutboxOp,
};
use serde_json::json;

// Issue #3 as GitHub lists it once created with the op's marker.
const FOUND: &str = r#", {
    "number": 3, "node_id": "I_3", "title": "Plan",
    "body": "Steps\n\n<!-- cortex-op:{{op_id}} -->", "state": "open", "user": {"login": "o"},
    "labels": [], "assignees": [], "milestone": null,
    "created_at": "2026-12-08T10:00:00Z", "updated_at": "2026-12-08T10:00:00Z"
}"#;

fn plan() -> IssueDraft {
    IssueDraft {
        title: "Plan".to_owned(),
        body: "Steps".to_owned(),
        labels: vec!["bug".to_owned()],
        ..Default::default()
    }
}

fn ops(mirror: &Mirror) -> Vec<OutboxOp> {
    mirror.outbox(OutboxFilter::default()).unwrap()
}

fn title(mirror: &Mirror, number: &str) -> String {
    mirror.brief(&issue(number)).unwrap().unwrap().title
}

// GitHub's issue #1 with `title` and `updated_at`, read before an edit is applied.
fn get_1(api: &FixtureApi, title: &str, body: &str, updated_at: &str) {
    let vars = [
        ("method", "GET"),
        ("expect", ""),
        ("title", title),
        ("body", body),
        ("updated_at", updated_at),
    ];
    push(api, "issue_1", &vars);
}

// The PATCH of issue #1, whose request must hold each of `expect`.
fn patch_1(api: &FixtureApi, expect: &[&str], title: &str, updated_at: &str) {
    let expect: Vec<String> = expect
        .iter()
        .map(|text| serde_json::to_string(text).unwrap())
        .collect();
    let vars = [
        ("method", "PATCH"),
        ("expect", &expect.join(",")),
        ("title", title),
        ("body", "One"),
        ("updated_at", updated_at),
    ];
    push(api, "issue_1", &vars);
}

fn answer(api: &FixtureApi, method: &str, path: &str, response: serde_json::Value) {
    let exchange = json!([{ "method": method, "path": path, "response": response }]);
    api.push_json(&exchange.to_string()).unwrap();
}

#[test]
fn a_create_then_its_dependent_ops_replay_in_order_and_take_its_number() {
    let (_dir, mut mirror, api) = seeded();
    let created = mirror
        .create_issue(&repo(), &plan(), Origin::Agent)
        .unwrap();
    assert_eq!(created.status, OpStatus::Pending);
    let local = created.target.clone();
    assert!(local.number.is_local());
    let comment = mirror.comment(&local, "Started", Origin::Agent).unwrap();
    let link = mirror
        .sub_issue_add(&issue("o/r#1"), &local, Origin::Human)
        .unwrap();

    // Shown at once and flagged as pending, before anything is sent.
    let detail = mirror.issue(&local).unwrap();
    assert!(detail.summary.pending);
    assert_eq!(detail.comments.len(), 1);
    assert!(detail.comments[0].pending);
    assert_eq!(detail.ops.len(), 2);
    assert_eq!(detail.parent, Some(issue("o/r#1")));
    assert_eq!(api.requests().len(), 4);

    push(&api, "create_plan", &[("op_id", created.op_id.as_str())]);
    push(&api, "plan_dependents", &[]);
    let report = mirror.replay(now()).unwrap();
    assert_eq!(
        report.sent,
        [
            created.op_id.as_str(),
            comment.op_id.as_str(),
            link.op_id.as_str()
        ]
    );
    assert_eq!(report.renumbered, [(local.clone(), issue("o/r#3"))]);
    assert!(report.conflicts.is_empty() && report.failed.is_empty());
    assert_eq!(api.pending(), 0);

    assert!(matches!(mirror.issue(&local), Err(Error::NotFound(_))));
    let third = mirror.issue(&issue("o/r#3")).unwrap();
    assert!(!third.summary.pending);
    assert_eq!(
        third.body,
        format!("Steps\n\n<!-- cortex-op:{} -->", created.op_id)
    );
    let comments: Vec<(&str, bool)> = third
        .comments
        .iter()
        .map(|comment| (comment.id.as_str(), comment.pending))
        .collect();
    assert_eq!(comments, [("IC_3", false)]);
    assert_eq!(third.parent, Some(issue("o/r#1")));

    let ops = ops(&mirror);
    assert!(ops.iter().all(|op| op.status == OpStatus::Sent));
    assert_eq!(ops[1].target, issue("o/r#3"));
    assert_eq!(
        ops[2].payload,
        OpPayload::SubIssueAdd {
            child: issue("o/r#3")
        }
    );
}

#[test]
fn a_create_whose_answer_was_lost_is_found_by_its_marker_and_never_sent_twice() {
    let (_dir, mut mirror, api) = seeded();
    let created = mirror
        .create_issue(&repo(), &plan(), Origin::Human)
        .unwrap();
    api.push_json(
        r#"[{"method": "POST", "path": "/repos/o/r/issues", "network_error": "operation timed out"}]"#,
    )
    .unwrap();
    let start = now();
    assert!(mirror.replay(start).unwrap().sent.is_empty());
    let op = &ops(&mirror)[0];
    assert_eq!(
        (op.status, op.attempts, op.next_attempt_at),
        (OpStatus::Pending, 1, start + 30),
    );
    assert!(op.error.as_deref().unwrap().contains("timed out"));

    // Not due yet, so nothing is sent.
    assert!(mirror.replay(start + 29).unwrap().sent.is_empty());
    assert_eq!(api.requests().len(), 5);

    let found = FOUND.replace("{{op_id}}", created.op_id.as_str());
    push(
        &api,
        "marker_search",
        &[("op_id", created.op_id.as_str()), ("found", &found)],
    );
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [created.op_id.as_str()]);
    assert_eq!(report.renumbered, [(created.target, issue("o/r#3"))]);
    // The pull request quoting the marker is passed over, and no second POST is made.
    let requests = api.requests();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[5].method, Method::Get);
    assert_eq!(title(&mirror, "o/r#3"), "Plan");
}

#[test]
fn without_a_token_ops_stay_queued() {
    let dir = tempfile::tempdir().unwrap();
    let mut mirror = Mirror::open(&dir.path().join("github.db"), None).unwrap();
    mirror
        .create_issue(&repo(), &plan(), Origin::Human)
        .unwrap();
    assert!(matches!(mirror.replay(now()), Err(Error::NoToken)));
    assert_eq!(ops(&mirror)[0].status, OpStatus::Pending);
}

#[test]
fn a_create_whose_marker_is_not_found_is_sent_again() {
    let (_dir, mut mirror, api) = seeded();
    let created = mirror
        .create_issue(&repo(), &plan(), Origin::Human)
        .unwrap();
    answer(&api, "POST", "/repos/o/r/issues", json!({ "status": 502 }));
    let start = now();
    mirror.replay(start).unwrap();
    assert_eq!(ops(&mirror)[0].attempts, 1);

    push(
        &api,
        "marker_search",
        &[("op_id", created.op_id.as_str()), ("found", "")],
    );
    push(&api, "create_plan", &[("op_id", created.op_id.as_str())]);
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [created.op_id.as_str()]);
    assert_eq!(api.pending(), 0);
}

#[test]
fn a_field_changed_on_github_since_its_base_is_a_conflict_until_resolved() {
    let (_dir, mut mirror, api) = seeded();
    let edit = IssueEdit {
        title: Some("Mine".to_owned()),
        labels: Some(vec!["Bug".to_owned()]),
        ..Default::default()
    };
    let queued = mirror
        .edit_issue(
            &issue("o/r#1"),
            &edit,
            Some("2026-12-01T10:00:00Z"),
            Origin::Agent,
        )
        .unwrap();
    assert_eq!(title(&mirror, "o/r#1"), "Mine");

    get_1(&api, "Renamed upstream", "One", "2026-12-05T00:00:00Z");
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.conflicts, [queued.op_id.as_str()]);
    // Labels are the same set ignoring case, so only the title conflicts.
    let conflicted = mirror
        .outbox(OutboxFilter {
            status: Some(OpStatus::Conflict),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        conflicted[0].conflicts,
        [FieldConflict {
            field: "title".to_owned(),
            base: json!("First"),
            mine: json!("Mine"),
            theirs: json!("Renamed upstream"),
        }],
    );
    // The mirror shows GitHub's side, and the issue lists its conflict.
    let detail = mirror.issue(&issue("o/r#1")).unwrap();
    assert_eq!(detail.summary.title, "Renamed upstream");
    assert!(!detail.summary.pending);
    assert_eq!(detail.ops[0].status, OpStatus::Conflict);

    // Never retried on its own.
    assert!(mirror.replay(now()).unwrap().sent.is_empty());
    assert_eq!(api.requests().len(), 5);

    // Keeping mine queues it over their title; unchanged since, it is sent as it is.
    mirror.resolve(queued.op_id.as_str(), Keep::Mine).unwrap();
    assert_eq!(title(&mirror, "o/r#1"), "Mine");
    get_1(&api, "Renamed upstream", "One", "2026-12-05T00:00:00Z");
    patch_1(
        &api,
        &["\"title\":\"Mine\"", "\"labels\":[\"Bug\"]"],
        "Mine",
        "2026-12-08T11:00:00Z",
    );
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.sent, [queued.op_id.as_str()]);
    let brief = mirror.brief(&issue("o/r#1")).unwrap().unwrap();
    assert_eq!(
        (brief.title.as_str(), brief.updated_at.as_str()),
        ("Mine", "2026-12-08T11:00:00Z")
    );
    assert!(matches!(
        mirror.resolve(queued.op_id.as_str(), Keep::Theirs),
        Err(Error::Invalid(_)),
    ));
}

#[test]
fn keeping_theirs_drops_the_op_and_leaves_githubs_value() {
    let (_dir, mut mirror, api) = seeded();
    let edit = IssueEdit {
        title: Some("Mine".to_owned()),
        ..Default::default()
    };
    let queued = mirror
        .edit_issue(&issue("o/r#1"), &edit, None, Origin::Human)
        .unwrap();
    get_1(&api, "Renamed upstream", "One", "2026-12-05T00:00:00Z");
    mirror.replay(now()).unwrap();
    mirror.resolve(queued.op_id.as_str(), Keep::Theirs).unwrap();
    assert!(ops(&mirror).is_empty());
    assert_eq!(title(&mirror, "o/r#1"), "Renamed upstream");
    assert!(matches!(
        mirror.resolve(queued.op_id.as_str(), Keep::Mine),
        Err(Error::NotFound(_)),
    ));
}

#[test]
fn a_change_to_another_field_is_no_conflict() {
    let (_dir, mut mirror, api) = seeded();
    let edit = IssueEdit {
        title: Some("Mine".to_owned()),
        milestone: Some(Some("v1".to_owned())),
        ..Default::default()
    };
    let queued = mirror
        .edit_issue(&issue("o/r#1"), &edit, None, Origin::Human)
        .unwrap();
    get_1(
        &api,
        "First",
        "One, edited upstream",
        "2026-12-06T00:00:00Z",
    );
    patch_1(
        &api,
        &["\"title\":\"Mine\"", "\"milestone\":1"],
        "Mine",
        "2026-12-08T11:00:00Z",
    );
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.sent, [queued.op_id.as_str()]);
    assert_eq!(api.pending(), 0);
}

#[test]
fn retries_wait_twice_as_long_each_time_up_to_an_hour() {
    let (_dir, mut mirror, api) = seeded();
    let edit = IssueEdit {
        title: Some("Mine".to_owned()),
        ..Default::default()
    };
    mirror
        .edit_issue(&issue("o/r#1"), &edit, None, Origin::Human)
        .unwrap();
    let mut at = now();
    for (status, wait) in [
        (500, 30),
        (502, 60),
        (503, 120),
        (500, 240),
        (500, 480),
        (500, 960),
        (500, 1920),
        (500, 3600),
        (500, 3600),
    ] {
        answer(
            &api,
            "GET",
            "/repos/o/r/issues/1",
            json!({ "status": status }),
        );
        assert!(mirror.replay(at).unwrap().sent.is_empty());
        let op = &ops(&mirror)[0];
        assert_eq!(op.status, OpStatus::Pending);
        assert_eq!(op.next_attempt_at - at, wait, "after a {status}");
        at = op.next_attempt_at;
    }
    assert_eq!(ops(&mirror)[0].attempts, 9);
}

#[test]
fn a_refused_op_fails_with_its_error_is_undone_and_the_queue_moves_on() {
    let (_dir, mut mirror, api) = seeded();
    let edit = IssueEdit {
        title: Some("Mine".to_owned()),
        ..Default::default()
    };
    let refused = mirror
        .edit_issue(&issue("o/r#1"), &edit, None, Origin::Agent)
        .unwrap();
    let comment = mirror
        .comment(&issue("o/r#1"), "Hi", Origin::Agent)
        .unwrap();
    answer(
        &api,
        "GET",
        "/repos/o/r/issues/1",
        json!({ "status": 410, "body": { "message": "This issue was deleted" } }),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/issues/1/comments",
        json!({ "status": 201, "body": {
            "id": 12, "node_id": "IC_12", "user": { "login": "o" }, "body": "Hi",
            "created_at": "2026-12-08T10:05:00Z"
        } }),
    );
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.failed, [refused.op_id.as_str()]);
    assert_eq!(report.sent, [comment.op_id.as_str()]);
    let failed = &ops(&mirror)[0];
    assert_eq!(failed.status, OpStatus::Failed);
    assert!(
        failed.error.as_deref().unwrap().contains("410")
            && failed.error.as_deref().unwrap().contains("deleted"),
    );
    // Its edit is taken back out of the mirror.
    assert_eq!(title(&mirror, "o/r#1"), "First");
}

#[test]
fn ops_on_an_issue_that_was_never_created_fail_with_it() {
    let (_dir, mut mirror, api) = seeded();
    let created = mirror
        .create_issue(&repo(), &plan(), Origin::Human)
        .unwrap();
    let comment = mirror
        .comment(&created.target, "Started", Origin::Human)
        .unwrap();
    answer(
        &api,
        "POST",
        "/repos/o/r/issues",
        json!({ "status": 422, "body": { "message": "Validation Failed" } }),
    );
    let report = mirror.replay(now()).unwrap();
    assert_eq!(
        report.failed,
        [created.op_id.as_str(), comment.op_id.as_str()]
    );
    assert_eq!(api.pending(), 0);
    // The offline issue stays beside its failed ops.
    let detail = mirror.issue(&created.target).unwrap();
    let shown: Vec<(&str, OpStatus)> = detail
        .ops
        .iter()
        .map(|op| (op.op_id.as_str(), op.status))
        .collect();
    assert_eq!(
        shown,
        [
            (created.op_id.as_str(), OpStatus::Failed),
            (comment.op_id.as_str(), OpStatus::Failed),
        ]
    );
    assert!(detail.comments.is_empty());
}

#[test]
fn a_rate_limit_or_a_refused_token_keeps_ops_queued_until_they_may_go() {
    let (_dir, mut mirror, api) = seeded();
    mirror
        .comment(&issue("o/r#1"), "Hi", Origin::Human)
        .unwrap();
    let start = now();
    answer(
        &api,
        "POST",
        "/repos/o/r/issues/1/comments",
        json!({ "status": 429, "ratelimit_remaining": 0, "ratelimit_reset": start + 900 }),
    );
    mirror.replay(start).unwrap();
    let op = &ops(&mirror)[0];
    assert_eq!(
        (op.status, op.next_attempt_at),
        (OpStatus::Pending, start + 900)
    );
    assert!(mirror.replay(start + 600).unwrap().sent.is_empty());
    assert_eq!(api.requests().len(), 5);

    answer(
        &api,
        "POST",
        "/repos/o/r/issues/1/comments",
        json!({ "status": 401, "body": { "message": "Bad credentials" } }),
    );
    mirror.replay(start + 900).unwrap();
    let op = &ops(&mirror)[0];
    assert_eq!((op.status, op.attempts), (OpStatus::Pending, 2));
    assert_eq!(op.error.as_deref(), Some("GitHub refused the token"));
}

#[test]
fn status_moves_check_their_base_and_conflict_when_github_moved_it() {
    let (_dir, mut mirror, api) = seeded();
    let moved = mirror
        .set_field(
            &issue("o/r#1"),
            "P_1",
            "status",
            FieldValue::Option("done".to_owned()),
            Origin::Agent,
        )
        .unwrap();
    let board = mirror.board(BoardScope::Project("P_1")).unwrap();
    assert_eq!(board.columns[1].name.as_deref(), Some("Done"));
    assert_eq!(board.columns[1].issues.len(), 1);

    let todo = r#"{"name": "Todo", "field": {"id": "F_status"}}"#;
    let at = "2026-12-01T10:05:00Z";
    push(&api, "item_fields", &[("updated_at", at), ("values", todo)]);
    push(&api, "set_status", &[("option", "opt_done")]);
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.sent, [moved.op_id.as_str()]);

    // GitHub cleared it meanwhile: neither the base (Done) nor the move (Todo).
    let back = mirror
        .set_field(
            &issue("o/r#1"),
            "P_1",
            "Status",
            FieldValue::Option("Todo".to_owned()),
            Origin::Agent,
        )
        .unwrap();
    let at = "2026-12-07T00:00:00Z";
    push(&api, "item_fields", &[("updated_at", at), ("values", "")]);
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.conflicts, [back.op_id.as_str()]);
    let conflict = &mirror.issue(&issue("o/r#1")).unwrap().ops[0].conflicts[0];
    assert_eq!(
        conflict,
        &FieldConflict {
            field: "Status".to_owned(),
            base: json!({ "type": "option", "value": "Done" }),
            mine: json!({ "type": "option", "value": "Todo" }),
            theirs: json!({ "type": "clear" }),
        },
    );
    assert!(mirror.issue(&issue("o/r#1")).unwrap().statuses.is_empty());

    mirror.resolve(back.op_id.as_str(), Keep::Mine).unwrap();
    push(&api, "item_fields", &[("updated_at", at), ("values", "")]);
    push(&api, "set_status", &[("option", "opt_todo")]);
    assert_eq!(mirror.replay(now()).unwrap().sent, [back.op_id.as_str()]);
    assert_eq!(
        mirror.issue(&issue("o/r#1")).unwrap().statuses[0].status,
        "Todo"
    );
}

#[test]
fn removing_a_sub_issue_and_clearing_a_field_send_their_mutations() {
    let (_dir, mut mirror, api) = seeded();
    let one = issue("o/r#1");
    let unlinked = mirror
        .sub_issue_remove(&one, &issue("o/r#2"), Origin::Human)
        .unwrap();
    let cleared = mirror
        .set_field(&one, "P_1", "Status", FieldValue::Clear, Origin::Human)
        .unwrap();
    let mutation = |holds: serde_json::Value| {
        let exchange = json!([{
            "method": "POST", "path": "/graphql", "body_contains": holds,
            "response": { "status": 200, "body": { "data": {} } },
        }]);
        api.push_json(&exchange.to_string()).unwrap();
    };

    mutation(json!([
        "mutation RemoveSubIssue",
        "\"issue\":\"I_1\"",
        "\"child\":\"I_2\""
    ]));
    let todo = r#"{"name": "Todo", "field": {"id": "F_status"}}"#;
    let at = "2026-12-01T10:05:00Z";
    push(&api, "item_fields", &[("updated_at", at), ("values", todo)]);
    mutation(json!(["mutation ClearField"]));
    let report = mirror.replay(now()).unwrap();

    assert_eq!(
        report.sent,
        [unlinked.op_id.as_str(), cleared.op_id.as_str()]
    );
    assert_eq!(api.pending(), 0);
}

#[test]
fn writes_refuse_what_they_cant_queue_and_queue_nothing() {
    let (_dir, mut mirror, _api) = seeded();
    let one = issue("o/r#1");
    let rename = IssueEdit {
        title: Some("Mine".to_owned()),
        ..Default::default()
    };
    let stale = mirror.edit_issue(&one, &rename, Some("2026-11-01T00:00:00Z"), Origin::Agent);
    assert!(matches!(stale, Err(Error::Stale { current }) if current == "2026-12-01T10:00:00Z"));
    let nothing = mirror.edit_issue(&one, &IssueEdit::default(), None, Origin::Agent);
    assert!(matches!(nothing, Err(Error::Invalid(_))));
    let milestone = IssueEdit {
        milestone: Some(Some("v9".to_owned())),
        ..Default::default()
    };
    let unknown = mirror.edit_issue(&one, &milestone, None, Origin::Agent);
    assert!(matches!(unknown, Err(Error::NotFound(_))));
    let untitled = IssueDraft::default();
    let untitled = mirror.create_issue(&repo(), &untitled, Origin::Agent);
    assert!(matches!(untitled, Err(Error::Invalid(_))));
    let missing = mirror.comment(&issue("o/r#99"), "Hi", Origin::Agent);
    assert!(matches!(missing, Err(Error::NotFound(_))));

    let option = |name: &str| FieldValue::Option(name.to_owned());
    let wrong_kind = mirror.set_field(&one, "P_1", "Note", option("x"), Origin::Agent);
    assert!(matches!(wrong_kind, Err(Error::Invalid(_))));
    let no_option = mirror.set_field(&one, "P_1", "Status", option("Nope"), Origin::Agent);
    assert!(matches!(no_option, Err(Error::NotFound(_))));
    let not_item = mirror.set_field(
        &issue("o/r#2"),
        "P_1",
        "Status",
        option("Done"),
        Origin::Agent,
    );
    assert!(matches!(not_item, Err(Error::NotFound(_))));

    assert!(ops(&mirror).is_empty());
    assert_eq!(title(&mirror, "o/r#1"), "First");
}
