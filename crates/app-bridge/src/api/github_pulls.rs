// Pull requests (space-repos plan, Phase C; github-web plan): the list, one in full and
// comments queued until the next refresh sends them, from the mirror; and live with the work
// token, what the Merge box needs, files, commits, checks, line comments, reviews and the
// writes. A live write refreshes that pull request into the mirror. Pull requests are named
// `owner/repo#12`; `repo` is `owner/repo`.

use std::sync::Arc;

use app_core::github_live_pulls::PullEditInput;
use app_core::github_sync;
use serde::Deserialize;
use serde_json::json;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::github::{IssueComment, QueuedChange, QueuedWrite, RawOp, change};
use crate::api::github_code::DiffFile;
use crate::api::github_live::RunInfo;
use crate::core_calls::{invalid, on_runtime, typed};

#[derive(Clone, Deserialize)]
pub struct PullSummary {
    pub pull: String, // owner/name#number
    pub title: String,
    pub state: String, // open, closed or merged
    pub draft: bool,
    pub author: Option<String>,
    pub head: String,           // head branch
    pub base: String,           // base branch
    pub review: Option<String>, // approved, changes_requested or review_required
    pub checks: Option<String>, // success, failure or pending
    pub updated_at: String,
    pub pending: bool, // a queued comment waits
}

pub struct PullDetail {
    pub summary: PullSummary,
    pub body: String,
    pub created_at: String,
    pub comments: Vec<IssueComment>, // from api/github.rs
    pub changes: Vec<QueuedChange>,  // from api/github.rs
}

#[derive(Deserialize)]
struct RawPull {
    summary: PullSummary,
    body: String,
    created_at: String,
    comments: Vec<IssueComment>,
    ops: Vec<RawOp>,
}

fn detail(raw: RawPull) -> PullDetail {
    PullDetail {
        summary: raw.summary,
        body: raw.body,
        created_at: raw.created_at,
        comments: raw.comments,
        changes: raw.ops.into_iter().map(change).collect(),
    }
}

// Live facts the Conversation tab and Merge box need.
// - `merge_methods`: merge, squash, rebase in that order, only those the repository allows.
// - `blocked`: None when a merge may go ahead, else why not in words.
// - `mergeable_state`: as GitHub gives it.
// - `head_repo`: None when the fork is gone.
// - `can_delete_branch`: the head is in this repository, not its default, not protected.
// - `merge_title`, `merge_message`, `squash_title`, `squash_message`: GitHub's prefills.
#[derive(Clone, Deserialize)]
pub struct PullLive {
    pub head_sha: String,
    pub head_repo: Option<String>,
    pub mergeable: Option<bool>,
    pub mergeable_state: String,
    pub merge_methods: Vec<String>,
    pub blocked: Option<String>,
    pub can_delete_branch: bool,
    pub merge_title: String,
    pub merge_message: String,
    pub squash_title: String,
    pub squash_message: String,
}

// The fields an edit changes; one left None stays as it is. `state` open or closed.
pub struct PullEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<String>,
    pub base: Option<String>,
}

// A line comment to post: `line` the last line of a range, `side` LEFT (old) or RIGHT (new);
// `start_line` a range's first line, None for one line.
#[derive(Clone)]
pub struct NewLineComment {
    pub path: String,
    pub line: i64,
    pub side: String,
    pub start_line: Option<i64>,
    pub start_side: Option<String>,
    pub body: String,
}

// `line` None once outdated; `in_reply_to` the comment a reply answers.
#[derive(Clone, Deserialize)]
pub struct LineComment {
    pub id: i64,
    pub path: String,
    pub line: Option<i64>,
    pub side: String,
    pub start_line: Option<i64>,
    pub in_reply_to: Option<i64>,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    pub outdated: bool,
}

// `title`: the message's first line.
#[derive(Clone, Deserialize)]
pub struct PullCommit {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
    pub authored_at: String,
}

// Written for a review and not sent: `kind` is the window's own name for it, `code` the lines
// it was written on, `around` those with the lines next to them, `reply_to` the comment a reply
// answers.
#[derive(Clone, Deserialize)]
pub struct ReviewNote {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub side: String,
    pub from_line: i64,
    pub to_line: i64,
    pub code: String,
    pub around: String,
    pub reply_to: Option<i64>,
    pub body: String,
}

// `account` None while the token's user is unknown; nothing is kept then. `sign_in` is the token
// in use, by number: words written now go out only with it.
#[derive(Deserialize)]
pub struct KeptReview {
    pub account: Option<String>,
    pub sign_in: u32,
    pub notes: Vec<ReviewNote>,
}

fn kept_note(note: ReviewNote) -> app_core::review_notes::ReviewNote {
    app_core::review_notes::ReviewNote {
        id: note.id,
        kind: note.kind,
        path: note.path,
        side: note.side,
        from_line: note.from_line,
        to_line: note.to_line,
        code: note.code,
        around: note.around,
        reply_to: note.reply_to,
        body: note.body,
    }
}

fn line_comment(comment: NewLineComment) -> github_sync::NewLineComment {
    github_sync::NewLineComment {
        path: comment.path,
        line: comment.line,
        side: comment.side,
        start_line: comment.start_line,
        start_side: comment.start_side,
        body: comment.body,
    }
}

impl CortexApp {
    // The pull requests of `repos`, newest updated first; `state` open, closed, merged or all.
    // An empty list returns nothing.
    pub async fn github_pulls(
        &self,
        repos: Vec<String>,
        state: String,
    ) -> Result<Vec<PullSummary>, BridgeError> {
        let app = Arc::clone(&self.app);
        let state = typed(json!(state))
            .map_err(|_| invalid("Show open, closed or merged pull requests."))?;
        on_runtime(async move { typed(app.github_pulls(repos, state).await?) }).await
    }

    // One pull request with its last comments and queued changes.
    pub async fn github_pull(&self, pull: String) -> Result<PullDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(detail(typed(app.github_pull(pull).await?)?)) }).await
    }

    // Queues a comment; it shows pending on the pull request until it is sent.
    pub async fn github_comment_on_pull(
        &self,
        pull: String,
        body: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_comment_on_pull(pull, body).await?) }).await
    }

    pub async fn github_pull_live(&self, pull: String) -> Result<PullLive, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_pull_live(pull).await?) }).await
    }

    // Live; refreshes the new pull request into the mirror and returns its name.
    pub async fn github_create_pull(
        &self,
        repo: String,
        base: String,
        head: String,
        title: String,
        body: String,
        draft: bool,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let pull = github_sync::NewPull {
            base,
            head,
            title,
            body,
            draft,
        };
        on_runtime(async move { Ok(app.github_create_pull(repo, pull).await?) }).await
    }

    // Live; the pull request as mirrored after the write.
    pub async fn github_edit_pull(
        &self,
        pull: String,
        edit: PullEdit,
    ) -> Result<PullDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        let edit = PullEditInput {
            title: edit.title,
            body: edit.body,
            state: edit.state,
            base: edit.base,
        };
        on_runtime(async move { Ok(detail(typed(app.github_edit_pull(pull, edit).await?)?)) }).await
    }

    // Live. `method` merge, squash or rebase; `sha` the head the user saw (CONFLICT if it
    // moved); `title` and `message` None for GitHub's own, ignored for rebase. Deletes the
    // head branch after when `delete_branch` and allowed.
    pub async fn github_merge_pull(
        &self,
        pull: String,
        method: String,
        sha: String,
        title: Option<String>,
        message: Option<String>,
        delete_branch: bool,
    ) -> Result<PullDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let merged = app
                .github_merge_pull(pull, method, sha, title, message, delete_branch)
                .await?;
            Ok(detail(typed(merged)?))
        })
        .await
    }

    pub async fn github_pull_files(&self, pull: String) -> Result<Vec<DiffFile>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_pull_files(pull).await?) }).await
    }

    pub async fn github_pull_commits(&self, pull: String) -> Result<Vec<PullCommit>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_pull_commits(pull).await?) }).await
    }

    // The CI runs for the pull request's head, as github_runs lists them.
    pub async fn github_pull_checks(&self, pull: String) -> Result<Vec<RunInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_pull_checks(pull).await?) }).await
    }

    pub async fn github_line_comments(
        &self,
        pull: String,
    ) -> Result<Vec<LineComment>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_line_comments(pull).await?) }).await
    }

    // Live: one review, on the diff read at `sha`. `event` APPROVE, REQUEST_CHANGES or COMMENT;
    // `body` may be empty for APPROVE or when `comments` isn't. Refused, as the two below are,
    // once another token than that of `sign_in` is in use.
    pub async fn github_review_pull(
        &self,
        sign_in: u32,
        pull: String,
        sha: String,
        event: String,
        body: String,
        comments: Vec<NewLineComment>,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let comments = comments.into_iter().map(line_comment).collect();
        on_runtime(async move {
            Ok(app
                .github_review_pull(sign_in, pull, sha, event, body, comments)
                .await?)
        })
        .await
    }

    // What was written for `pull`'s review on this device and not sent, for the signed-in
    // account.
    pub async fn github_review_notes(&self, pull: String) -> Result<KeptReview, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_review_notes(pull).await?) }).await
    }

    // Keeps `note` on this device, over the one with its id; refused unless `account` is the
    // signed-in one.
    pub async fn github_keep_review_note(
        &self,
        account: String,
        pull: String,
        note: ReviewNote,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let note = kept_note(note);
        on_runtime(async move { Ok(app.github_keep_review_note(account, pull, note).await?) }).await
    }

    pub async fn github_drop_review_note(
        &self,
        account: String,
        pull: String,
        id: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_drop_review_note(account, pull, id).await?) }).await
    }

    // Live: "Add single comment", at `sha`, the head the diff was read at.
    pub async fn github_line_comment(
        &self,
        sign_in: u32,
        pull: String,
        sha: String,
        comment: NewLineComment,
    ) -> Result<LineComment, BridgeError> {
        let app = Arc::clone(&self.app);
        let comment = line_comment(comment);
        on_runtime(
            async move { typed(app.github_line_comment(sign_in, pull, sha, comment).await?) },
        )
        .await
    }

    pub async fn github_reply_line_comment(
        &self,
        sign_in: u32,
        pull: String,
        id: i64,
        body: String,
    ) -> Result<LineComment, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            typed(
                app.github_reply_line_comment(sign_in, pull, id, body)
                    .await?,
            )
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use app_core::github_sync::{FixtureApi, Mirror, RepoName};

    use crate::api::github::tests::{code, with_vault};
    use crate::runtime::runtime;

    // Brings github-sync's recorded pull requests of `o/r` into the vault's mirror, through a
    // second connection as a refresh round would: draft #12, merged #11, closed #10, open #9.
    fn mirror_pulls(dir: &std::path::Path) {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../github-sync/tests/fixtures/pulls_first.json");
        let api = FixtureApi::new();
        api.push_json(&std::fs::read_to_string(fixture).unwrap())
            .unwrap();
        let db = dir.join("CortexMD/.cortex/github.db");
        let mut mirror = Mirror::open(&db, Some(Box::new(api))).unwrap();
        let repo = RepoName::parse("o/r").unwrap();
        let report = mirror.refresh_pulls(&[repo]).unwrap();
        assert_eq!(report.pulls, 4);
    }

    fn repos() -> Vec<String> {
        vec!["o/r".to_owned()]
    }

    fn line(side: &str, body: &str) -> super::NewLineComment {
        super::NewLineComment {
            path: "src/a.rs".to_owned(),
            line: 4,
            side: side.to_owned(),
            start_line: None,
            start_side: None,
            body: body.to_owned(),
        }
    }

    fn edit(state: Option<&str>) -> super::PullEdit {
        super::PullEdit {
            title: None,
            body: None,
            state: state.map(str::to_owned),
            base: None,
        }
    }

    #[test]
    fn live_pull_calls_refuse_bad_input_in_words_before_needing_a_token() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let pull = || "o/r#12".to_owned();
        let review = |event: &str, comments| {
            app.github_review_pull(
                0,
                pull(),
                "abc".to_owned(),
                event.to_owned(),
                String::new(),
                comments,
            )
        };
        runtime().block_on(async {
            let no_token = app.github_pull_live(pull()).await.err().unwrap();
            assert_eq!(no_token.code, "NOT_FOUND");
            assert!(no_token.message.contains("GitHub token"));
            assert_eq!(code(app.github_pull_files(pull()).await), "NOT_FOUND");
            assert_eq!(code(app.github_pull_commits(pull()).await), "NOT_FOUND");
            assert_eq!(code(app.github_pull_checks(pull()).await), "NOT_FOUND");
            assert_eq!(code(app.github_line_comments(pull()).await), "NOT_FOUND");
            assert_eq!(code(review("APPROVE", Vec::new()).await), "READ_ONLY");
            app.github_set_always_editable("o/r".to_owned(), true)
                .await
                .unwrap();

            let untitled = app.github_create_pull(
                "o/r".to_owned(),
                "main".to_owned(),
                "agenda".to_owned(),
                " ".to_owned(),
                String::new(),
                false,
            );
            assert_eq!(code(untitled.await), "PATH_INVALID");
            let bad_head = app.github_create_pull(
                "o/r".to_owned(),
                "main".to_owned(),
                "two words".to_owned(),
                "Agenda".to_owned(),
                String::new(),
                false,
            );
            assert_eq!(code(bad_head.await), "PATH_INVALID");
            assert_eq!(
                code(app.github_edit_pull(pull(), edit(Some("merged"))).await),
                "PATH_INVALID"
            );
            assert_eq!(
                code(app.github_edit_pull(pull(), edit(None)).await),
                "PATH_INVALID"
            );
            let merge = |method: &str, sha: &str| {
                app.github_merge_pull(pull(), method.to_owned(), sha.to_owned(), None, None, true)
            };
            assert_eq!(code(merge("fast-forward", "abc").await), "PATH_INVALID");
            assert_eq!(code(merge("squash", "not a sha").await), "PATH_INVALID");
            assert_eq!(code(review("COMMENT", Vec::new()).await), "PATH_INVALID");
            assert_eq!(code(review("LGTM", Vec::new()).await), "PATH_INVALID");
            let sideless = vec![line("RIGHT", "Why?"), line("UP", "Why?")];
            assert_eq!(code(review("COMMENT", sideless).await), "PATH_INVALID");
            let empty = app.github_line_comment(0, pull(), "abc".to_owned(), line("RIGHT", " "));
            assert_eq!(code(empty.await), "PATH_INVALID");
            let reply = app.github_reply_line_comment(0, pull(), 5, String::new());
            assert_eq!(code(reply.await), "PATH_INVALID");
            assert_eq!(code(review("APPROVE", Vec::new()).await), "NOT_FOUND");
            // Nobody is signed in, so nothing is kept.
            let kept = app.github_review_notes(pull()).await.ok().unwrap();
            assert!(kept.account.is_none() && kept.notes.is_empty());
        });
    }

    #[test]
    fn nothing_mirrored_lists_nothing_and_bad_input_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        runtime().block_on(async {
            assert!(
                app.github_pulls(repos(), "open".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                app.github_pulls(Vec::new(), "all".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            let bad = app.github_pulls(repos(), "draft".to_owned()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
            let bad = app.github_pulls(vec!["o r".to_owned()], "open".to_owned());
            assert_eq!(bad.await.err().unwrap().code, "PATH_INVALID");
            let missing = app.github_pull("o/r#3".to_owned()).await;
            assert_eq!(missing.err().unwrap().code, "NOT_FOUND");
            let bad = app.github_pull("o/r".to_owned()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
            let locked = app.github_comment_on_pull("o/r#3".to_owned(), "Hi".to_owned());
            assert_eq!(locked.await.err().unwrap().code, "READ_ONLY");
            app.github_unlock("o/r".to_owned()).await.unwrap();
            let missing = app.github_comment_on_pull("o/r#3".to_owned(), "Hi".to_owned());
            assert_eq!(missing.await.err().unwrap().code, "NOT_FOUND");
        });
    }

    #[test]
    fn pull_requests_are_listed_by_state_read_in_full_and_commented_on() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        mirror_pulls(dir.path());
        runtime().block_on(async {
            let all = app.github_pulls(repos(), "all".to_owned()).await.unwrap();
            let names: Vec<&str> = all.iter().map(|pull| pull.pull.as_str()).collect();
            assert_eq!(names, ["o/r#12", "o/r#11", "o/r#10", "o/r#9"]);
            let open = app.github_pulls(repos(), "open".to_owned()).await.unwrap();
            assert_eq!(open.len(), 2);
            let merged = app
                .github_pulls(repos(), "merged".to_owned())
                .await
                .unwrap();
            assert_eq!(merged.len(), 1);
            let merged = &merged[0];
            assert_eq!(merged.pull, "o/r#11");
            assert_eq!(merged.state, "merged");
            assert_eq!(merged.review.as_deref(), Some("approved"));
            assert_eq!(merged.checks.as_deref(), Some("success"));
            let closed = app
                .github_pulls(repos(), "closed".to_owned())
                .await
                .unwrap();
            assert_eq!(closed[0].review.as_deref(), Some("changes_requested"));
            assert_eq!(closed[0].checks.as_deref(), Some("failure"));

            let week = app.github_pull("o/r#12".to_owned()).await.unwrap();
            assert!(week.summary.draft);
            assert_eq!(week.summary.review.as_deref(), Some("review_required"));
            assert_eq!(week.summary.checks.as_deref(), Some("pending"));
            assert_eq!(
                (week.summary.head.as_str(), week.summary.base.as_str()),
                ("week-view", "main")
            );
            assert_eq!(week.body, "Closes #1");
            assert_eq!(week.created_at, "2026-12-04T09:00:00Z");
            assert_eq!(week.comments.len(), 1);
            assert!(week.changes.is_empty());

            app.github_set_always_editable("o/r".to_owned(), true)
                .await
                .unwrap();
            let empty = app.github_comment_on_pull("o/r#12".to_owned(), " ".to_owned());
            assert_eq!(empty.await.err().unwrap().code, "PATH_INVALID");
            let queued = app
                .github_comment_on_pull("o/r#12".to_owned(), "Ship it".to_owned())
                .await
                .unwrap();
            assert_eq!(queued.status, "pending");
            assert_eq!(queued.target, "o/r#12");
            let week = app.github_pull("o/r#12".to_owned()).await.unwrap();
            assert!(week.summary.pending);
            assert_eq!(week.comments.len(), 2);
            assert!(week.comments[1].pending);
            assert_eq!(week.changes.len(), 1);
            assert_eq!(week.changes[0].kind, "comment_on_pull");
            assert_eq!(week.changes[0].status, "pending");
            let listed = app.github_pulls(repos(), "open".to_owned()).await.unwrap();
            assert!(listed[0].pending);
        });
    }
}
