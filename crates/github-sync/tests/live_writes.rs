mod common;

use common::{answer, repo, sent_body};
use github_sync::{
    ApiError, Branch, BranchDelete, FixtureApi, GitHubLive, IssueState, MergeMethod, MergeRequest,
    Method, NewLineComment, NewPull, PullChanges, ReviewEvent, RunAction,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;
const SHA: &str = "3333333333333333333333333333333333333333";

fn branch_answer(api: &FixtureApi, name: &str, protected: bool) {
    answer(
        api,
        "GET",
        &format!("/repos/o/r/branches/{name}"),
        200,
        json!({
            "name": name, "protected": protected,
            "commit": { "sha": SHA, "commit": { "committer": { "date": "2026-12-14T08:00:00Z" } } },
        }),
    );
}

fn repo_answer(api: &FixtureApi) {
    answer(
        api,
        "GET",
        "/repos/o/r",
        200,
        json!({ "default_branch": "main" }),
    );
}

fn made_branch(name: &str) -> Branch {
    Branch {
        name: name.to_owned(),
        sha: SHA.to_owned(),
        committed_at: "2026-12-14T08:00:00Z".to_owned(),
        protected: false,
    }
}

#[test]
fn a_branch_is_made_from_another_branch_at_its_head() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/git/ref/heads/release/1.0",
        200,
        json!({ "ref": "refs/heads/release/1.0", "object": { "sha": SHA, "type": "commit" } }),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/git/refs",
        201,
        json!({ "ref": "refs/heads/feature/x" }),
    );
    branch_answer(&api, "feature/x", false);

    let made = GitHubLive::new(&api, NOW)
        .create_branch(&repo(), "feature/x", "release/1.0")
        .unwrap();

    assert_eq!(made, made_branch("feature/x"));
    assert_eq!(
        sent_body(&api, 1),
        json!({ "ref": "refs/heads/feature/x", "sha": SHA })
    );
}

#[test]
fn delete_then_restore_brings_the_branch_back_at_the_same_sha() {
    let api = FixtureApi::new();
    repo_answer(&api);
    branch_answer(&api, "feature/x", false);
    answer(
        &api,
        "DELETE",
        "/repos/o/r/git/refs/heads/feature/x",
        204,
        Value::Null,
    );
    answer(&api, "POST", "/repos/o/r/git/refs", 201, json!({}));
    branch_answer(&api, "feature/x", false);
    let live = GitHubLive::new(&api, NOW);

    let deleted = live.delete_branch(&repo(), "feature/x").unwrap();
    let BranchDelete::Deleted { sha } = deleted else {
        panic!("not deleted: {deleted:?}");
    };
    let restored = live.create_branch(&repo(), "feature/x", &sha).unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(sha, SHA);
    assert_eq!(restored, made_branch("feature/x"));
    // Restore sends the sha as is, with no branch lookup.
    assert_eq!(api.requests()[3].method, Method::Post);
    assert_eq!(sent_body(&api, 3)["sha"], SHA);
}

#[test]
fn the_default_and_protected_branches_are_never_deleted() {
    let api = FixtureApi::new();
    repo_answer(&api);
    repo_answer(&api);
    branch_answer(&api, "release", true);
    let live = GitHubLive::new(&api, NOW);

    assert_eq!(
        live.delete_branch(&repo(), "main").unwrap(),
        BranchDelete::IsDefault
    );
    assert_eq!(
        live.delete_branch(&repo(), "release").unwrap(),
        BranchDelete::IsProtected
    );

    assert_eq!(api.pending(), 0);
    assert!(api.requests().iter().all(|sent| sent.method == Method::Get));
}

#[test]
fn a_pull_request_is_opened_and_its_number_returned() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls",
        201,
        json!({ "number": 13, "title": "Agenda" }),
    );
    let pull = NewPull {
        base: "main".to_owned(),
        head: "agenda".to_owned(),
        title: "Agenda".to_owned(),
        body: "Adds it".to_owned(),
        draft: true,
    };

    let number = GitHubLive::new(&api, NOW)
        .create_pull(&repo(), &pull)
        .unwrap();

    assert_eq!(number, 13);
    assert_eq!(
        sent_body(&api, 0),
        json!({ "base": "main", "head": "agenda", "title": "Agenda", "body": "Adds it", "draft": true })
    );
}

#[test]
fn an_edit_sends_only_what_changed() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PATCH",
        "/repos/o/r/pulls/12",
        200,
        json!({ "number": 12 }),
    );
    let changes = PullChanges {
        state: Some(IssueState::Closed),
        base: Some("release".to_owned()),
        ..PullChanges::default()
    };

    GitHubLive::new(&api, NOW)
        .edit_pull(&repo(), 12, &changes)
        .unwrap();

    assert_eq!(
        sent_body(&api, 0),
        json!({ "state": "closed", "base": "release" })
    );
}

#[test]
fn a_merge_names_its_method_and_the_head_it_saw() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/pulls/12/merge",
        200,
        json!({ "merged": true }),
    );
    let merge = MergeRequest {
        method: MergeMethod::Squash,
        sha: SHA.to_owned(),
        title: Some("Add the week view (#12)".to_owned()),
        message: None,
    };

    GitHubLive::new(&api, NOW)
        .merge_pull(&repo(), 12, &merge)
        .unwrap();

    assert_eq!(
        sent_body(&api, 0),
        json!({ "merge_method": "squash", "sha": SHA, "commit_title": "Add the week view (#12)" })
    );
}

#[test]
fn refusals_carry_githubs_own_words() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/pulls/12/merge",
        409,
        json!({ "message": "Head branch was modified. Review and try merging again." }),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls",
        422,
        json!({ "message": "Validation Failed", "errors": [{
            "resource": "PullRequest", "code": "custom",
            "message": "A pull request already exists for o:agenda.",
        }] }),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/5/cancel",
        403,
        json!({ "message": "Resource not accessible by personal access token" }),
    );
    let live = GitHubLive::new(&api, NOW);
    let merge = MergeRequest {
        method: MergeMethod::Merge,
        sha: SHA.to_owned(),
        title: None,
        message: None,
    };
    let pull = NewPull {
        base: "main".to_owned(),
        head: "agenda".to_owned(),
        title: "Agenda".to_owned(),
        body: String::new(),
        draft: false,
    };

    let moved = live.merge_pull(&repo(), 12, &merge).unwrap_err();
    let exists = live.create_pull(&repo(), &pull).unwrap_err();
    let denied = live.run_action(&repo(), 5, RunAction::Cancel).unwrap_err();

    assert_eq!(
        moved,
        ApiError::Refused {
            status: 409,
            message: "Head branch was modified. Review and try merging again.".to_owned(),
        }
    );
    assert_eq!(
        exists,
        ApiError::Refused {
            status: 422,
            message: "A pull request already exists for o:agenda.".to_owned(),
        }
    );
    assert!(matches!(denied, ApiError::Refused { status: 403, .. }));
}

fn pending(path: &str, line: i64, start: Option<i64>) -> NewLineComment {
    NewLineComment {
        path: path.to_owned(),
        line,
        side: "RIGHT".to_owned(),
        start_line: start,
        start_side: None,
        body: format!("About line {line}"),
    }
}

#[test]
fn a_review_with_two_pending_line_comments_posts_one_review_with_both() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls/12/reviews",
        200,
        json!({ "id": 80 }),
    );
    let comments = [
        pending("src/a.rs", 4, Some(2)),
        pending("src/b.rs", 9, None),
    ];

    GitHubLive::new(&api, NOW)
        .review_pull(
            &repo(),
            12,
            "abc",
            ReviewEvent::RequestChanges,
            "Two things",
            &comments,
        )
        .unwrap();

    assert_eq!(api.requests().len(), 1);
    assert_eq!(
        sent_body(&api, 0),
        json!({
            "event": "REQUEST_CHANGES",
            "body": "Two things",
            "commit_id": "abc",
            "comments": [
                { "path": "src/a.rs", "line": 4, "side": "RIGHT", "start_line": 2, "start_side": "RIGHT", "body": "About line 4" },
                { "path": "src/b.rs", "line": 9, "side": "RIGHT", "body": "About line 9" },
            ],
        })
    );
}

#[test]
fn an_approval_without_words_sends_no_body() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls/12/reviews",
        200,
        json!({ "id": 81 }),
    );

    GitHubLive::new(&api, NOW)
        .review_pull(&repo(), 12, "abc", ReviewEvent::Approve, " ", &[])
        .unwrap();

    assert_eq!(
        sent_body(&api, 0),
        json!({ "event": "APPROVE", "commit_id": "abc" }),
    );
}

fn posted(id: i64, reply_to: Option<i64>) -> Value {
    json!({
        "id": id, "path": "src/a.rs", "line": 4, "side": "RIGHT", "start_line": null,
        "in_reply_to_id": reply_to, "user": { "login": "o" }, "body": "Noted",
        "created_at": "2026-12-14T09:00:00Z",
    })
}

#[test]
fn a_single_comment_is_posted_at_the_sha_read_and_a_reply_under_its_thread() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls/12/comments",
        201,
        posted(5, None),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/pulls/12/comments/5/replies",
        201,
        posted(6, Some(5)),
    );
    let live = GitHubLive::new(&api, NOW);

    let single = live
        .line_comment(&repo(), 12, SHA, &pending("src/a.rs", 4, None))
        .unwrap();
    let reply = live.reply_line_comment(&repo(), 12, 5, "Noted").unwrap();

    assert_eq!(sent_body(&api, 0)["commit_id"], SHA);
    assert_eq!(sent_body(&api, 0)["line"], 4);
    assert_eq!(single.id, 5);
    assert_eq!(sent_body(&api, 1), json!({ "body": "Noted" }));
    assert_eq!(reply.in_reply_to, Some(5));
}

#[test]
fn run_actions_post_to_the_run() {
    let api = FixtureApi::new();
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/7/rerun",
        201,
        json!({}),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/7/rerun-failed-jobs",
        201,
        json!({}),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/actions/runs/7/cancel",
        202,
        json!({}),
    );
    let live = GitHubLive::new(&api, NOW);

    for action in [RunAction::Rerun, RunAction::RerunFailed, RunAction::Cancel] {
        live.run_action(&repo(), 7, action).unwrap();
    }

    assert_eq!(api.pending(), 0);
}
