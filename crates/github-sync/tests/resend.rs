// What replay does when GitHub's answer doesn't settle an op: which are sent again, how often,
// and never the same comment twice (docs/04 §3, Replay).

mod common;

use common::{answer, answer_with, issue, now, open, push, repo, seeded};
use github_sync::{
    FieldValue, FixtureApi, Method, Mirror, OpStatus, Origin, OutboxFilter, OutboxOp,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const COMMENTS: &str = "/repos/o/r/issues/1/comments";
const PULL_COMMENTS: &str = "/repos/o/r/issues/12/comments";
const GRAPHQL: &str = "/graphql";
const GAVE_UP: &str = "Something went wrong while executing your query on 2026-12-09T17:01:48Z.";
const UNFINISHED: &str = "GitHub couldn't finish the request";
// How far before the op the search for its comment starts.
const CLOCK_DRIFT_SECS: i64 = 300;

fn only_op(mirror: &Mirror) -> OutboxOp {
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    let [op] = <[OutboxOp; 1]>::try_from(ops).unwrap();
    op
}

fn queue_comment(mirror: &mut Mirror, text: &str) {
    mirror
        .comment(&issue("o/r#1"), text, Origin::Human)
        .unwrap();
}

fn queue_status_move(mirror: &mut Mirror) {
    let done = FieldValue::Option("Done".to_owned());
    mirror
        .set_field(&issue("o/r#1"), "P_1", "Status", done, Origin::Human)
        .unwrap();
}

// A mirror with "Ship it" queued on pull request #12.
fn with_pull_comment() -> (tempfile::TempDir, Mirror, FixtureApi) {
    let api = FixtureApi::new();
    let (dir, mut mirror) = open(&api);
    push(&api, "pulls_first", &[]);
    mirror.refresh_pulls(&[repo()]).unwrap();
    mirror
        .comment_on_pull(&issue("o/r#12"), "Ship it", Origin::Human)
        .unwrap();
    (dir, mirror, api)
}

fn posts(api: &FixtureApi, path: &str) -> usize {
    api.requests()
        .iter()
        .filter(|sent| sent.method == Method::Post && sent.path == path)
        .count()
}

fn dropped(api: &FixtureApi, path: &str) {
    let lost = json!([{ "method": "POST", "path": path, "network_error": "operation timed out" }]);
    api.push_json(&lost.to_string()).unwrap();
}

fn graphql_errors(api: &FixtureApi, errors: Value) {
    let body = json!({ "data": null, "errors": errors });
    answer(api, "POST", GRAPHQL, 200, body);
}

fn listed(id: &str, login: &str, body: &str) -> Value {
    listed_at(id, login, body, now())
}

fn listed_at(id: &str, login: &str, body: &str, created_at: i64) -> Value {
    json!({
        "node_id": id, "user": { "login": login }, "body": body,
        "created_at": iso(created_at),
    })
}

fn iso(secs: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secs)
        .unwrap()
        .format(&Rfc3339)
        .unwrap()
}

// GitHub's `page` of the comments made since shortly before `op`, the earliest with its text.
fn search_page(api: &FixtureApi, op: &OutboxOp, path: &str, page: usize, found: &[Value]) {
    let since = iso(op.created_at - CLOCK_DRIFT_SECS);
    let path = format!("{path}?since={since}&per_page=100&page={page}");
    answer(api, "GET", &path, 200, json!(found));
}

fn search(api: &FixtureApi, op: &OutboxOp, path: &str, found: &[Value]) {
    answer(api, "GET", "/user", 200, json!({ "login": "o" }));
    search_page(api, op, path, 1, found);
}

// Issue #1's comments as `(id, body, pending)`.
fn thread(mirror: &Mirror) -> Vec<(String, String, bool)> {
    let detail = mirror.issue(&issue("o/r#1")).unwrap();
    detail
        .comments
        .into_iter()
        .map(|comment| (comment.id, comment.body, comment.pending))
        .collect()
}

#[test]
fn an_untyped_error_of_github_giving_up_is_tried_again() {
    let (_dir, mut mirror, api) = seeded();
    queue_status_move(&mut mirror);
    graphql_errors(&api, json!([{ "message": GAVE_UP }]));
    let start = now();
    let report = mirror.replay(start).unwrap();
    assert!(report.failed.is_empty());
    let op = only_op(&mirror);
    assert_eq!(
        (op.status, op.attempts, op.next_attempt_at),
        (OpStatus::Pending, 1, start + 30),
    );
    assert_eq!(op.error.as_deref(), Some(UNFINISHED));

    let todo = r#"{"name": "Todo", "field": {"id": "F_status"}}"#;
    let at = "2026-12-01T10:05:00Z";
    push(&api, "item_fields", &[("updated_at", at), ("values", todo)]);
    push(&api, "set_status", &[("option", "opt_done")]);
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
}

#[test]
fn an_error_typed_internal_is_tried_again() {
    let (_dir, mut mirror, api) = seeded();
    queue_status_move(&mut mirror);
    graphql_errors(&api, json!([{ "type": "INTERNAL", "message": "Oops" }]));
    mirror.replay(now()).unwrap();
    assert_eq!(only_op(&mirror).status, OpStatus::Pending);
}

#[test]
fn a_refusal_beside_a_passing_error_fails_the_op() {
    let (_dir, mut mirror, api) = seeded();
    queue_status_move(&mut mirror);
    let errors = json!([
        { "message": GAVE_UP },
        { "type": "NOT_FOUND", "message": "Could not resolve to a node" },
    ]);
    graphql_errors(&api, errors);
    mirror.replay(now()).unwrap();
    assert_eq!(only_op(&mirror).status, OpStatus::Failed);
}

#[test]
fn an_op_github_never_finishes_fails_at_the_eighth_attempt_in_a_row() {
    let (_dir, mut mirror, api) = seeded();
    queue_status_move(&mut mirror);
    // Attempts made while offline don't count towards the eight.
    let mut at = now();
    for _ in 0..9 {
        dropped(&api, GRAPHQL);
        mirror.replay(at).unwrap();
        at = only_op(&mirror).next_attempt_at;
    }
    for attempt in 1..=7 {
        graphql_errors(&api, json!([{ "message": GAVE_UP }]));
        mirror.replay(at).unwrap();
        let op = only_op(&mirror);
        assert_eq!((op.status, op.attempts), (OpStatus::Pending, attempt));
        at = op.next_attempt_at;
    }
    graphql_errors(&api, json!([{ "message": GAVE_UP }]));
    let report = mirror.replay(at).unwrap();
    let op = only_op(&mirror);
    assert_eq!(report.failed, [op.op_id.as_str()]);
    assert_eq!(op.status, OpStatus::Failed);
    assert_eq!(op.error.as_deref(), Some(UNFINISHED));
}

#[test]
fn a_comment_whose_answer_was_lost_is_found_and_not_posted_twice() {
    let (_dir, mut mirror, api) = seeded();
    // GitHub gives the text back with its own line endings and no trailing space.
    queue_comment(&mut mirror, "Shipped\nToday \n");
    dropped(&api, COMMENTS);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    search(
        &api,
        &op,
        COMMENTS,
        &[
            listed("IC_10", "ada", "Shipped\nToday"),
            listed("IC_11", "o", "Shipped"),
            listed("IC_12", "O", "Shipped\r\nToday"),
        ],
    );
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [op.op_id]);
    assert_eq!(posts(&api, COMMENTS), 1);
    let shown = thread(&mirror);
    let adopted = ("IC_12".to_owned(), "Shipped\r\nToday".to_owned(), false);
    assert_eq!(shown.last(), Some(&adopted));
    assert!(shown.iter().all(|(_, _, pending)| !pending));
}

#[test]
fn a_comment_whose_answer_was_unreadable_is_not_posted_twice() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Shipped");
    let page = json!({ "status": 201, "body": "<html>" });
    answer_with(&api, "POST", COMMENTS, page);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    search(&api, &op, COMMENTS, &[listed("IC_12", "o", "Shipped")]);
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, COMMENTS), 1);
}

#[test]
fn a_lost_comment_already_mirrored_by_a_refresh_is_still_adopted() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Shipped");
    dropped(&api, COMMENTS);
    let start = now();
    mirror.replay(start).unwrap();
    let db = Connection::open(dir.path().join("github.db")).unwrap();
    db.execute(
        "INSERT INTO comments (id, repo, number, author, body, created_at)
         VALUES ('IC_12', 'o/r', '1', 'o', 'Shipped', '2026-12-08T10:01:00Z')",
        [],
    )
    .unwrap();
    let op = only_op(&mirror);
    search(&api, &op, COMMENTS, &[listed("IC_12", "o", "Shipped")]);
    mirror.replay(start + 30).unwrap();
    let copies = thread(&mirror)
        .into_iter()
        .filter(|(_, body, _)| body == "Shipped")
        .count();
    assert_eq!(copies, 1);
}

#[test]
fn a_lost_comment_is_searched_for_past_the_first_full_page() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Shipped");
    dropped(&api, COMMENTS);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    let others: Vec<Value> = (0..100)
        .map(|n| listed(&format!("IC_a{n}"), "ada", "Hi"))
        .collect();
    search(&api, &op, COMMENTS, &others);
    search_page(&api, &op, COMMENTS, 2, &[listed("IC_12", "o", "Shipped")]);
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, COMMENTS), 1);
}

#[test]
fn a_comment_that_never_arrived_is_posted_again() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Shipped");
    answer(&api, "POST", COMMENTS, 502, Value::Null);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    search(&api, &op, COMMENTS, &[listed("IC_10", "ada", "Shipped")]);
    answer(&api, "POST", COMMENTS, 201, listed("IC_12", "o", "Shipped"));
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(api.pending(), 0);
}

#[test]
fn a_comment_repeated_on_purpose_is_not_taken_for_the_one_already_sent() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    answer(&api, "POST", COMMENTS, 201, listed("IC_12", "o", "/retest"));
    let start = now();
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    search(&api, &ops[0], COMMENTS, &[listed("IC_12", "o", "/retest")]);
    answer(&api, "POST", COMMENTS, 201, listed("IC_13", "o", "/retest"));
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [ops[1].op_id.as_str()]);
    assert_eq!(posts(&api, COMMENTS), 3);
}

// Moves every op queued so far an hour back.
fn age_ops(dir: &tempfile::TempDir) {
    let db = Connection::open(dir.path().join("github.db")).unwrap();
    db.execute("UPDATE outbox SET created_at = created_at - 3600", [])
        .unwrap();
}

#[test]
fn an_equal_comment_queued_long_before_and_just_sent_is_not_taken_for_the_next() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    age_ops(&dir);
    answer(&api, "POST", COMMENTS, 201, listed("IC_12", "o", "/retest"));
    let start = now();
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    search(&api, &ops[0], COMMENTS, &[listed("IC_12", "o", "/retest")]);
    answer(&api, "POST", COMMENTS, 201, listed("IC_13", "o", "/retest"));
    mirror.replay(start + 30).unwrap();
    assert_eq!(posts(&api, COMMENTS), 3);
}

// Stands in for a refresh that mirrored a comment on issue #1.
fn mirror_comment(dir: &tempfile::TempDir, id: &str, created_at: i64) {
    let db = Connection::open(dir.path().join("github.db")).unwrap();
    db.execute(
        "INSERT INTO comments (id, repo, number, author, body, created_at)
         VALUES (?1, 'o/r', '1', 'o', '/retest', ?2)",
        [id, &iso(created_at)],
    )
    .unwrap();
}

// Stands in for later comments pushing one out of the last few the mirror keeps.
fn unmirror_comment(dir: &tempfile::TempDir, id: &str) {
    let db = Connection::open(dir.path().join("github.db")).unwrap();
    db.execute("DELETE FROM comments WHERE id = ?1", [id])
        .unwrap();
}

#[test]
fn a_lost_comment_is_not_posted_twice_once_an_old_equal_one_left_the_mirror() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    age_ops(&dir);
    let start = now();
    let old = listed_at("IC_12", "o", "/retest", start - 3600);
    answer(&api, "POST", COMMENTS, 201, old.clone());
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    unmirror_comment(&dir, "IC_12");
    mirror_comment(&dir, "IC_13", start);
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    let found = [old, listed("IC_13", "o", "/retest")];
    search(&api, &ops[0], COMMENTS, &found);
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [ops[1].op_id.as_str()]);
    assert_eq!(posts(&api, COMMENTS), 2);
}

#[test]
fn a_repeat_that_never_arrived_is_posted_once_the_first_left_the_mirror() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    answer(&api, "POST", COMMENTS, 201, listed("IC_12", "o", "/retest"));
    let start = now();
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    unmirror_comment(&dir, "IC_12");
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    search(&api, &ops[0], COMMENTS, &[listed("IC_12", "o", "/retest")]);
    answer(&api, "POST", COMMENTS, 201, listed("IC_13", "o", "/retest"));
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [ops[1].op_id.as_str()]);
    assert_eq!(posts(&api, COMMENTS), 3);
}

#[test]
fn an_equal_comment_written_elsewhere_does_not_get_a_repeat_taken_for_the_last_one() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    age_ops(&dir);
    let start = now();
    let old = listed_at("IC_12", "o", "/retest", start - 3600);
    answer(&api, "POST", COMMENTS, 201, old.clone());
    mirror.replay(start).unwrap();
    let elsewhere = listed_at("IC_13", "o", "/retest", start - 1800);
    mirror_comment(&dir, "IC_13", start - 1800);
    queue_comment(&mut mirror, "/retest");
    answer(&api, "POST", COMMENTS, 201, listed("IC_14", "o", "/retest"));
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    let found = [old, elsewhere, listed("IC_14", "o", "/retest")];
    search(&api, &ops[0], COMMENTS, &found);
    answer(&api, "POST", COMMENTS, 201, listed("IC_15", "o", "/retest"));
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [ops[2].op_id.as_str()]);
    assert_eq!(posts(&api, COMMENTS), 4);
}

// The old one is counted out, so it doesn't hide the retried comment a refresh mirrored.
#[test]
fn a_comment_sent_before_the_window_does_not_get_the_lost_one_posted_twice() {
    let (dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "/retest");
    age_ops(&dir);
    let start = now();
    let old = listed_at("IC_12", "o", "/retest", start - 3600);
    answer(&api, "POST", COMMENTS, 201, old.clone());
    mirror.replay(start).unwrap();
    queue_comment(&mut mirror, "/retest");
    dropped(&api, COMMENTS);
    mirror.replay(start).unwrap();
    mirror_comment(&dir, "IC_13", start);
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    let found = [old, listed("IC_13", "o", "/retest")];
    search(&api, &ops[0], COMMENTS, &found);
    let report = mirror.replay(start + 30).unwrap();
    assert_eq!(report.sent, [ops[1].op_id.as_str()]);
    assert_eq!(posts(&api, COMMENTS), 2);
}

// GitHub's `since` goes by the last update, so it lists old comments edited lately.
#[test]
fn an_old_comment_with_the_same_text_is_not_taken_for_the_new_one() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Done");
    dropped(&api, COMMENTS);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    let month_old = listed_at("IC_10", "o", "Done", start - 30 * 24 * 3600);
    search(&api, &op, COMMENTS, &[month_old]);
    answer(&api, "POST", COMMENTS, 201, listed("IC_12", "o", "Done"));
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, COMMENTS), 2);
}

// A rate limit proves only its own attempt did nothing, not the lost one before it.
#[test]
fn a_rate_limit_after_a_lost_answer_still_leaves_the_comment_to_be_looked_for() {
    let (_dir, mut mirror, api) = seeded();
    queue_comment(&mut mirror, "Shipped");
    dropped(&api, COMMENTS);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    search(&api, &op, COMMENTS, &[]);
    let limited = json!({ "status": 429, "retry_after": 60 });
    answer_with(&api, "POST", COMMENTS, limited);
    mirror.replay(start + 30).unwrap();
    search(&api, &op, COMMENTS, &[listed("IC_12", "o", "Shipped")]);
    assert_eq!(mirror.replay(start + 90).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, COMMENTS), 2);
}

#[test]
fn a_pull_request_comment_whose_answer_was_lost_is_not_posted_twice() {
    let (_dir, mut mirror, api) = with_pull_comment();
    let before = posts(&api, GRAPHQL);
    dropped(&api, GRAPHQL);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    search(&api, &op, PULL_COMMENTS, &[listed("IC_9", "o", "Ship it")]);
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, GRAPHQL) - before, 1);
    let comments = mirror.pull(&issue("o/r#12")).unwrap().comments;
    let ids: Vec<&str> = comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["IC_1", "IC_9"]);
}

#[test]
fn a_pull_request_comment_stored_before_github_gave_up_is_not_posted_twice() {
    let (_dir, mut mirror, api) = with_pull_comment();
    let before = posts(&api, GRAPHQL);
    let errors = json!([{ "type": "INTERNAL", "message": GAVE_UP }]);
    graphql_errors(&api, errors);
    let start = now();
    mirror.replay(start).unwrap();
    let op = only_op(&mirror);
    assert_eq!(op.status, OpStatus::Pending);
    search(&api, &op, PULL_COMMENTS, &[listed("IC_9", "o", "Ship it")]);
    assert_eq!(mirror.replay(start + 30).unwrap().sent, [op.op_id]);
    assert_eq!(posts(&api, GRAPHQL) - before, 1);
}
