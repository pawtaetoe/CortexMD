mod common;

use common::{issue, now, open, push, repo};
use github_sync::{
    Checks, Error, FixtureApi, Mirror, OpStatus, Origin, OutboxFilter, PullState, PullSummary,
    RepoName, Review,
};

// A mirror holding o/r's pull requests as first refreshed: draft #12 (review required, checks
// pending, one comment), merged #11, closed #10 (changes requested, checks errored) and open
// #9 with neither a review decision nor checks.
fn mirrored() -> (tempfile::TempDir, Mirror, FixtureApi) {
    let api = FixtureApi::new();
    let (dir, mut mirror) = open(&api);
    push(&api, "pulls_first", &[]);
    let report = mirror.refresh_pulls(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(report.pulls, 4);
    assert_eq!(api.pending(), 0);
    (dir, mirror, api)
}

fn numbers(pulls: &[PullSummary]) -> Vec<String> {
    pulls.iter().map(|pull| pull.pull.to_string()).collect()
}

fn listed(mirror: &Mirror, state: Option<PullState>) -> Vec<String> {
    numbers(&mirror.pulls(&[repo()], state).unwrap())
}

#[test]
fn a_first_refresh_reads_every_page_and_maps_state_draft_review_and_checks() {
    let (_dir, mirror, _api) = mirrored();
    let all = mirror.pulls(&[repo()], None).unwrap();
    assert_eq!(numbers(&all), ["o/r#12", "o/r#11", "o/r#10", "o/r#9"]);
    let shown: Vec<_> = all
        .iter()
        .map(|pull| (pull.state, pull.draft, pull.review, pull.checks))
        .collect();
    assert_eq!(
        shown,
        [
            (
                PullState::Open,
                true,
                Some(Review::ReviewRequired),
                Some(Checks::Pending)
            ),
            (
                PullState::Merged,
                false,
                Some(Review::Approved),
                Some(Checks::Success)
            ),
            (
                PullState::Closed,
                false,
                Some(Review::ChangesRequested),
                Some(Checks::Failure)
            ),
            (PullState::Open, false, None, None),
        ],
    );
    let week = &all[0];
    assert_eq!(week.title, "Add the week view");
    assert_eq!(week.author.as_deref(), Some("ada"));
    assert_eq!(
        (week.head.as_str(), week.base.as_str()),
        ("week-view", "main")
    );
    assert_eq!(week.updated_at, "2026-12-05T10:00:00Z");
    assert!(!week.pending);
    assert_eq!(all[2].author, None);

    let detail = mirror.pull(&issue("o/r#12")).unwrap();
    assert_eq!(detail.body, "Closes #1");
    assert_eq!(detail.created_at, "2026-12-04T09:00:00Z");
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].body, "Looks close");
    assert_eq!(detail.comments[0].author.as_deref(), Some("grace"));
    assert!(!detail.comments[0].pending);
    assert!(detail.ops.is_empty());
    assert!(matches!(
        mirror.pull(&issue("o/r#99")),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn the_list_filters_by_state() {
    let (_dir, mirror, _api) = mirrored();
    assert_eq!(listed(&mirror, Some(PullState::Open)), ["o/r#12", "o/r#9"]);
    assert_eq!(listed(&mirror, Some(PullState::Closed)), ["o/r#10"]);
    assert_eq!(listed(&mirror, Some(PullState::Merged)), ["o/r#11"]);
}

#[test]
fn the_list_takes_each_of_several_repositories_once_and_none_reads_nothing() {
    let (dir, mirror, _api) = mirrored();
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.execute_batch(
        "INSERT INTO pull_requests (repo, number, node_id, title, body, state, draft, head, base,
             created_at, updated_at)
         VALUES ('o/two', 3, 'PR_T3', 'Other', '', 'open', 0, 'x', 'main',
             '2999-01-01T00:00:00Z', '2999-01-01T00:00:00Z');",
    )
    .unwrap();
    let two = RepoName::parse("o/two").unwrap();
    let both = mirror.pulls(&[repo(), two.clone()], None).unwrap();
    assert_eq!(
        numbers(&both),
        ["o/two#3", "o/r#12", "o/r#11", "o/r#10", "o/r#9"]
    );
    // Repository names match ignoring case, as GitHub's do.
    let upper = RepoName::parse("O/TWO").unwrap();
    assert_eq!(numbers(&mirror.pulls(&[upper], None).unwrap()), ["o/two#3"]);
    assert!(mirror.pulls(&[], None).unwrap().is_empty());
    let none_merged = mirror.pulls(&[two], Some(PullState::Merged)).unwrap();
    assert!(none_merged.is_empty());
}

#[test]
fn the_next_refresh_stops_at_the_cursor_and_rewrites_only_newer_pull_requests() {
    let (_dir, mut mirror, api) = mirrored();
    push(&api, "pulls_again", &[]);
    let report = mirror.refresh_pulls(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    // #10 is newer and #12 was updated at the cursor; #11 is older, so the run stops there
    // without asking for the next page.
    assert_eq!(report.pulls, 2);
    assert_eq!(api.pending(), 0);
    assert_eq!(api.requests().len(), 3);

    assert_eq!(listed(&mirror, None)[0], "o/r#10");
    let reopened = mirror.pull(&issue("o/r#10")).unwrap().summary;
    assert_eq!(reopened.title, "Try a new sync, again");
    assert_eq!(reopened.state, PullState::Open);
    assert_eq!(reopened.checks, Some(Checks::Pending));
    let week = mirror.pull(&issue("o/r#12")).unwrap().summary;
    assert!(!week.draft);
    assert_eq!(week.checks, Some(Checks::Failure));
    let merged = mirror.pull(&issue("o/r#11")).unwrap().summary;
    assert_eq!(merged.title, "Fix the share link");

    // The cursor moved to #10, so a run now ends at its first pull request.
    push(&api, "pulls_again", &[]);
    let report = mirror.refresh_pulls(&[repo()]).unwrap();
    assert_eq!(report.pulls, 1);
}

#[test]
fn a_comment_shows_pending_until_sent_then_as_githubs() {
    let (_dir, mut mirror, api) = mirrored();
    let pull = issue("o/r#12");
    let queued = mirror
        .comment_on_pull(&pull, "Ship it", Origin::Human)
        .unwrap();
    assert_eq!(queued.status, OpStatus::Pending);
    assert_eq!(queued.target, pull);

    let detail = mirror.pull(&pull).unwrap();
    assert!(detail.summary.pending);
    assert_eq!(detail.comments.len(), 2);
    assert_eq!(detail.comments[1].body, "Ship it");
    assert!(detail.comments[1].pending);
    assert_eq!(detail.ops.len(), 1);
    assert_eq!(detail.ops[0].payload.kind(), "comment_on_pull");
    assert!(mirror.pulls(&[repo()], None).unwrap()[0].pending);

    // A refresh in between keeps the queued comment.
    push(&api, "pulls_again", &[]);
    mirror.refresh_pulls(&[repo()]).unwrap();
    assert!(mirror.pull(&pull).unwrap().comments[1].pending);

    push(&api, "comment_on_pull", &[]);
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.sent, [queued.op_id]);
    let detail = mirror.pull(&pull).unwrap();
    assert!(!detail.summary.pending);
    assert!(detail.ops.is_empty());
    let ids: Vec<&str> = detail.comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["IC_1", "IC_9"]);
    assert!(!detail.comments[1].pending);
}

#[test]
fn a_refused_comment_fails_leaves_the_outbox_naming_why_and_drops_from_the_thread() {
    let (_dir, mut mirror, api) = mirrored();
    let pull = issue("o/r#12");
    let queued = mirror
        .comment_on_pull(&pull, "Ship it", Origin::Human)
        .unwrap();
    api.push_json(
        r#"[{"method": "POST", "path": "/graphql", "body_contains": ["mutation AddComment"],
            "response": {"status": 200, "body": {"data": null,
                "errors": [{"message": "Pull request is locked"}]}}}]"#,
    )
    .unwrap();
    let report = mirror.replay(now()).unwrap();
    assert_eq!(report.failed, std::slice::from_ref(&queued.op_id));

    let detail = mirror.pull(&pull).unwrap();
    assert!(!detail.summary.pending);
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.ops.len(), 1);
    assert_eq!(detail.ops[0].status, OpStatus::Failed);
    let failed = mirror
        .outbox(OutboxFilter {
            status: Some(OpStatus::Failed),
            target: Some(&pull),
        })
        .unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].op_id, queued.op_id);
    assert!(
        failed[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Pull request is locked")),
        "{failed:?}",
    );
}

#[test]
fn a_comment_needs_text_and_a_mirrored_pull_request() {
    let (_dir, mut mirror, _api) = mirrored();
    let empty = mirror.comment_on_pull(&issue("o/r#12"), "  ", Origin::Human);
    assert!(matches!(empty, Err(Error::Invalid(_))));
    let missing = mirror.comment_on_pull(&issue("o/r#99"), "Hi", Origin::Human);
    assert!(matches!(missing, Err(Error::NotFound(_))));
    let offline = issue("o/r#local-0b7c2f7e-7a4a-4f43-9d0e-5b2a3a1c9f10");
    let offline = mirror.comment_on_pull(&offline, "Hi", Origin::Human);
    assert!(matches!(offline, Err(Error::NotFound(_))));
    assert!(mirror.outbox(OutboxFilter::default()).unwrap().is_empty());
}

#[test]
fn a_rate_limit_holds_pull_requests_too() {
    let api = FixtureApi::new();
    let (_dir, mut mirror) = open(&api);
    api.push_json(
        r#"[{"method": "POST", "path": "/graphql", "body_contains": ["query RepoPulls"],
            "response": {"status": 403, "retry_after": 120,
                "body": {"message": "You have exceeded a secondary rate limit."}}}]"#,
    )
    .unwrap();
    let report = mirror.refresh_pulls(&[repo(), repo()]).unwrap();
    assert_eq!(report.failed.len(), 2);
    assert!(
        report.failed[0].1.to_string().contains("rate limit"),
        "{report:?}"
    );
    assert_eq!(api.requests().len(), 1);
    // Issues wait for the same limit.
    let report = mirror.refresh(&[repo()]).unwrap();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(api.requests().len(), 1);
    assert!(mirror.pulls(&[repo()], None).unwrap().is_empty());
}
