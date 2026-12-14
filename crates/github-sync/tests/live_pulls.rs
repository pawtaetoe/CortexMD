mod common;

use common::{answer, issue, open, push, repo};
use github_sync::{
    FixtureApi, GitHubLive, LineKind, MergeMethod, PullCommit, PullLive, PullState, Review,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;
const HEAD: &str = "1111111111111111111111111111111111111111";

fn live_answers(api: &FixtureApi, mergeable: &str, state: &str, protected: &str) {
    push(
        api,
        "pull_live",
        &[
            ("mergeable", mergeable),
            ("mergeable_state", state),
            ("protected", protected),
        ],
    );
}

fn block_answer(api: &FixtureApi, checks: Value, review: Value) {
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query MergeBlock", "\"number\":12"],
        "response": { "status": 200, "body": { "data": { "repository": { "pullRequest": {
            "reviewDecision": review,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": checks } }] },
        } } } } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

#[test]
fn a_clean_pull_request_may_merge_by_the_methods_the_repository_allows() {
    let api = FixtureApi::new();
    live_answers(&api, "true", "clean", "false");

    let live = GitHubLive::new(&api, NOW).pull_live(&repo(), 12).unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(
        live,
        PullLive {
            head_sha: HEAD.to_owned(),
            head_repo: Some("o/r".to_owned()),
            mergeable: Some(true),
            mergeable_state: "clean".to_owned(),
            merge_methods: vec![MergeMethod::Squash, MergeMethod::Rebase],
            blocked: None,
            can_delete_branch: true,
            merge_title: "Merge pull request #12 from o/week-view".to_owned(),
            merge_message: "Add the week view".to_owned(),
            squash_title: "Add the week view (#12)".to_owned(),
            squash_message: "* Add the week grid\n\nSeven columns.\n\n* Fix the header".to_owned(),
        }
    );
    let shown = serde_json::to_value(&live).unwrap();
    assert_eq!(shown["merge_methods"], json!(["squash", "rebase"]));
}

#[test]
fn conflicts_and_an_unsettled_merge_state_block_in_words() {
    let api = FixtureApi::new();
    live_answers(&api, "false", "dirty", "false");
    live_answers(&api, "null", "unknown", "false");
    live_answers(&api, "true", "behind", "false");
    let live = GitHubLive::new(&api, NOW);

    let blocked: Vec<Option<String>> = (0..3)
        .map(|_| live.pull_live(&repo(), 12).unwrap().blocked)
        .collect();

    assert_eq!(
        blocked,
        [
            Some("This branch has conflicts.".to_owned()),
            Some("GitHub is still checking whether this can merge.".to_owned()),
            Some("This branch is out of date with its base branch.".to_owned()),
        ]
    );
}

#[test]
fn a_blocked_merge_says_whether_checks_or_reviews_hold_it() {
    let cases = [
        (
            json!({ "state": "FAILURE" }),
            json!("APPROVED"),
            "Checks failed on a protected branch.",
        ),
        (
            json!({ "state": "SUCCESS" }),
            json!("REVIEW_REQUIRED"),
            "A review is required.",
        ),
        (
            json!({ "state": "SUCCESS" }),
            json!("CHANGES_REQUESTED"),
            "Changes were requested in a review.",
        ),
        (
            json!({ "state": "PENDING" }),
            json!(null),
            "Checks are still running on a protected branch.",
        ),
        (
            json!(null),
            json!(null),
            "The base branch’s rules block merging.",
        ),
    ];
    for (checks, review, reason) in cases {
        let api = FixtureApi::new();
        live_answers(&api, "true", "blocked", "false");
        block_answer(&api, checks, review);

        let live = GitHubLive::new(&api, NOW).pull_live(&repo(), 12).unwrap();

        assert_eq!(live.blocked.as_deref(), Some(reason));
        assert_eq!(live.mergeable_state, "blocked");
    }
}

#[test]
fn a_protected_head_branch_cannot_be_deleted() {
    let api = FixtureApi::new();
    live_answers(&api, "true", "clean", "true");

    let live = GitHubLive::new(&api, NOW).pull_live(&repo(), 12).unwrap();

    assert!(!live.can_delete_branch);
}

#[test]
fn a_gone_fork_leaves_no_head_repository_and_nothing_to_delete() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/7",
        200,
        json!({
            "number": 7, "title": "From a fork", "state": "closed", "merged": true,
            "mergeable": null, "mergeable_state": "unknown",
            "head": { "label": "gone:patch", "ref": "patch", "sha": "ccc", "repo": null },
        }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r",
        200,
        json!({ "default_branch": "main" }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/7/commits?per_page=100&page=1",
        200,
        json!([]),
    );

    let live = GitHubLive::new(&api, NOW).pull_live(&repo(), 7).unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(live.head_repo, None);
    assert!(!live.can_delete_branch);
    assert_eq!(
        live.blocked.as_deref(),
        Some("This pull request was merged.")
    );
    assert_eq!(
        live.merge_methods,
        [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase]
    );
    assert_eq!(live.merge_title, "Merge pull request #7 from gone/patch");
}

fn file(n: usize) -> Value {
    json!({
        "filename": format!("src/f{n}.rs"), "status": "modified", "additions": 1, "deletions": 1,
        "changes": 2, "patch": "@@ -1 +1 @@\n-a\n+b",
        "blob_url": format!("https://github.com/o/r/blob/{HEAD}/src/f{n}.rs"),
    })
}

#[test]
fn files_are_read_page_by_page_and_parsed() {
    let api = FixtureApi::new();
    let first: Vec<Value> = (0..100).map(file).collect();
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/12/files?per_page=100&page=1",
        200,
        json!(first),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/12/files?per_page=100&page=2",
        200,
        json!([{
            "filename": "docs/new.md", "previous_filename": "docs/old.md", "status": "renamed",
            "additions": 0, "deletions": 0, "changes": 0, "blob_url": null,
        }]),
    );

    let files = GitHubLive::new(&api, NOW).pull_files(&repo(), 12).unwrap();

    assert_eq!(files.len(), 101);
    assert_eq!(files[0].path, "src/f0.rs");
    assert_eq!(files[0].hunks[0].lines[1].kind, LineKind::Add);
    assert_eq!(files[0].line_count, 2);
    let renamed = &files[100];
    assert_eq!(renamed.old_path.as_deref(), Some("docs/old.md"));
    assert!(!renamed.binary && !renamed.too_large);
}

#[test]
fn commits_read_their_title_and_author_or_the_git_name() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/12/commits?per_page=100&page=1",
        200,
        json!([
            {
                "sha": "aaa", "html_url": "https://github.com/o/r/commit/aaa",
                "author": { "login": "ada" },
                "commit": { "message": "Add the week grid\n\nSeven columns.",
                    "author": { "name": "Ada", "date": "2026-12-04T09:00:00Z" } },
            },
            {
                "sha": "bbb", "html_url": "https://github.com/o/r/commit/bbb", "author": null,
                "commit": { "message": "Fix the header", "author": { "name": "Ada L", "date": "2026-12-05T09:00:00Z" } },
            },
        ]),
    );

    let commits = GitHubLive::new(&api, NOW)
        .pull_commits(&repo(), 12)
        .unwrap();

    assert_eq!(
        commits,
        [
            PullCommit {
                sha: "aaa".to_owned(),
                title: "Add the week grid".to_owned(),
                author: Some("ada".to_owned()),
                authored_at: "2026-12-04T09:00:00Z".to_owned(),
            },
            PullCommit {
                sha: "bbb".to_owned(),
                title: "Fix the header".to_owned(),
                author: Some("Ada L".to_owned()),
                authored_at: "2026-12-05T09:00:00Z".to_owned(),
            },
        ]
    );
}

#[test]
fn line_comments_mark_outdated_ones_and_replies() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/12/comments?per_page=100&page=1",
        200,
        json!([
            {
                "id": 1, "path": "src/a.rs", "line": 4, "side": "RIGHT", "start_line": 2,
                "in_reply_to_id": null, "user": { "login": "grace" }, "body": "Why?",
                "created_at": "2026-12-05T09:00:00Z",
            },
            {
                "id": 2, "path": "src/a.rs", "line": null, "side": null, "start_line": null,
                "in_reply_to_id": 1, "user": null, "body": "Because.",
                "created_at": "2026-12-05T10:00:00Z",
            },
        ]),
    );

    let comments = GitHubLive::new(&api, NOW)
        .line_comments(&repo(), 12)
        .unwrap();

    assert_eq!(comments[0].line, Some(4));
    assert_eq!(comments[0].start_line, Some(2));
    assert!(!comments[0].outdated);
    assert_eq!(comments[0].author.as_deref(), Some("grace"));
    assert!(comments[1].outdated);
    assert_eq!(comments[1].side, "RIGHT");
    assert_eq!(comments[1].in_reply_to, Some(1));
}

#[test]
fn checks_are_the_runs_of_the_head_commit() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/pulls/12",
        200,
        json!({
            "number": 12, "title": "Add the week view", "state": "open",
            "mergeable": true, "mergeable_state": "clean",
            "head": { "label": "o:week-view", "ref": "week-view", "sha": HEAD, "repo": { "full_name": "o/r" } },
        }),
    );
    answer(
        &api,
        "GET",
        &format!("/repos/o/r/actions/runs?head_sha={HEAD}&per_page=30&page=1"),
        200,
        json!({ "total_count": 1, "workflow_runs": [{
            "id": 9, "name": "CI", "head_branch": "week-view", "event": "pull_request",
            "status": "in_progress", "conclusion": null, "created_at": "2026-12-05T09:00:00Z",
            "html_url": "https://github.com/o/r/actions/runs/9",
        }] }),
    );

    let runs = GitHubLive::new(&api, NOW).pull_checks(&repo(), 12).unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, 9);
}

#[test]
fn one_pull_request_is_refreshed_into_the_mirror_and_the_rest_left_alone() {
    let api = FixtureApi::new();
    let (_dir, mut mirror) = open(&api);
    push(&api, "pulls_first", &[]);
    mirror.refresh_pulls(&[repo()]).unwrap();
    push(&api, "one_pull", &[("state", "MERGED"), ("merged", "true")]);

    mirror.refresh_one_pull(&repo(), 12).unwrap();

    assert_eq!(api.pending(), 0);
    let detail = mirror.pull(&issue("o/r#12")).unwrap();
    assert_eq!(detail.summary.title, "Add the week and agenda views");
    assert_eq!(detail.summary.state, PullState::Merged);
    assert!(!detail.summary.draft);
    assert_eq!(detail.summary.review, Some(Review::Approved));
    assert_eq!(detail.comments.len(), 2);
    assert_eq!(detail.comments[1].body, "Ready now");
    let other = mirror.pull(&issue("o/r#11")).unwrap();
    assert_eq!(other.summary.title, "Fix the share link");
}

#[test]
fn a_pull_request_github_no_longer_has_is_not_found_and_nothing_changes() {
    let api = FixtureApi::new();
    let (_dir, mut mirror) = open(&api);
    let missing = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query OnePull"],
        "response": { "status": 200, "body": { "data": { "repository": {
            "nameWithOwner": "o/r", "pullRequest": null,
        } } } },
    }]);
    api.push_json(&missing.to_string()).unwrap();

    let error = mirror.refresh_one_pull(&repo(), 99).unwrap_err();

    assert!(
        matches!(error, github_sync::Error::NotFound(_)),
        "{error:?}"
    );
    assert!(mirror.pulls(&[repo()], None).unwrap().is_empty());
}
