// Pull requests live on GitHub with the everyday token (github-web plan): what the Merge box
// needs, files, commits, checks and line comments, and the writes. Never queued, so offline
// they fail. A write refreshes that pull request into the mirror and returns it as mirrored.

use std::path::{Path, PathBuf};

use github_sync::{
    DiffFile, IssueNumber, IssueRef, IssueState, LineComment, MergeMethod, MergeRequest, Mirror,
    NewLineComment, NewPull, PullChanges, PullCommit, PullDetail, PullLive, RepoName, ReviewEvent,
    branch_name_ok,
};
use serde::Deserialize;
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::github_commands::{parse_pull, parse_repo};
use crate::github_live::{
    COMMENT_ON_LINES, DELETE_BRANCH, EDIT_PULL, Live, LiveFailure, MERGE_PULL, OPEN_PULL,
    REVIEW_PULL, RunInfo, command_error, run_infos,
};
use crate::invalid::invalid;

const SIDES: &[&str] = &["LEFT", "RIGHT"];

// The fields an edit changes; one left None stays as it is. `state` open or closed.
#[derive(Debug, Default, Deserialize)]
pub struct PullEditInput {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<String>,
    pub base: Option<String>,
}

// `owner/repo#12` as the repository and a number GitHub gave.
fn pull_number(text: &str) -> CommandResult<(RepoName, u64)> {
    let pull = parse_pull(text)?;
    match pull.number {
        IssueNumber::Real(number) => Ok((pull.repo, number)),
        IssueNumber::Local(_) => Err(invalid("That pull request isn’t on GitHub yet.")),
    }
}

// A branch name; `owner:branch` names a fork's when `forked`.
pub(crate) fn check_branch(name: &str, forked: bool) -> CommandResult<()> {
    let branch = match name.split_once(':') {
        Some((owner, branch)) if forked && !owner.is_empty() => branch,
        _ => name,
    };
    if branch_name_ok(branch) {
        Ok(())
    } else {
        Err(invalid(format!("“{name}” can’t be a branch name.")))
    }
}

fn check_line_comment(comment: &NewLineComment) -> CommandResult<()> {
    let sides_ok = SIDES.contains(&comment.side.as_str())
        && comment
            .start_side
            .as_deref()
            .is_none_or(|side| SIDES.contains(&side));
    if comment.path.trim().is_empty() || !sides_ok {
        return Err(invalid("That line can’t take a comment."));
    }
    if comment.line < 1 || comment.start_line.is_some_and(|start| start < 1) {
        return Err(invalid("Line numbers count from 1."));
    }
    if comment.body.trim().is_empty() {
        return Err(invalid("Write the comment first."));
    }
    Ok(())
}

// Refreshes `number` into the mirror at `db` and reads it back. A failed refresh leaves the
// mirror's last copy, as the write itself went through.
fn mirrored(
    live: &Live,
    db: &Path,
    repo: &RepoName,
    number: u64,
) -> Result<PullDetail, LiveFailure> {
    let api = live.client().map_err(LiveFailure::Client)?;
    let mut mirror = Mirror::open(db, Some(api)).map_err(LiveFailure::Mirror)?;
    if let Err(error) = mirror.refresh_one_pull(repo, number) {
        eprintln!("Refreshing {repo}#{number} after a write failed: {error}");
    }
    let pull = IssueRef {
        repo: repo.clone(),
        number: IssueNumber::Real(number),
    };
    mirror.pull(&pull).map_err(LiveFailure::Mirror)
}

impl App {
    fn mirror_db(&self) -> CommandResult<PathBuf> {
        self.github
            .mirror_path()
            .ok_or_else(|| CommandError::coded(ErrorCode::NoVault))
    }

    pub async fn github_pull_live(&self, pull: String) -> CommandResult<PullLive> {
        let (repo, number) = pull_number(&pull)?;
        self.on_github(move |github, _| {
            github
                .pull_live(&repo, number)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    // Opens a pull request; its name, `owner/repo#13`. It is refreshed into the mirror when a
    // vault is open.
    pub async fn github_create_pull(&self, repo: String, pull: NewPull) -> CommandResult<String> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        check_branch(&pull.base, false)?;
        check_branch(&pull.head, true)?;
        if pull.title.trim().is_empty() {
            return Err(invalid("Give the pull request a title."));
        }
        let db = self.github.mirror_path();
        let number = self
            .on_github(move |github, live| {
                let number = github
                    .create_pull(&repo, &pull)
                    .map_err(LiveFailure::write(&repo, OPEN_PULL))?;
                if let Some(db) = db
                    && let Err(failure) = mirrored(live, &db, &repo, number)
                {
                    eprintln!("A new pull request wasn’t mirrored: {failure:?}");
                }
                Ok(format!("{repo}#{number}"))
            })
            .await?;
        self.github.handle().changed();
        Ok(number)
    }

    pub async fn github_edit_pull(
        &self,
        pull: String,
        edit: PullEditInput,
    ) -> CommandResult<PullDetail> {
        let (repo, number) = pull_number(&pull)?;
        self.editable(&repo)?;
        let state = match edit.state.as_deref() {
            None => None,
            Some("open") => Some(IssueState::Open),
            Some("closed") => Some(IssueState::Closed),
            Some(_) => return Err(invalid("A pull request is open or closed.")),
        };
        if edit
            .title
            .as_deref()
            .is_some_and(|title| title.trim().is_empty())
        {
            return Err(invalid("Give the pull request a title."));
        }
        if let Some(base) = &edit.base {
            check_branch(base, false)?;
        }
        let changes = PullChanges {
            title: edit.title.map(|title| title.trim().to_owned()),
            body: edit.body,
            state,
            base: edit.base,
        };
        if changes == PullChanges::default() {
            return Err(invalid("Nothing was changed."));
        }
        let db = self.mirror_db()?;
        let detail = self
            .on_github(move |github, live| {
                github
                    .edit_pull(&repo, number, &changes)
                    .map_err(LiveFailure::write(&repo, EDIT_PULL))?;
                mirrored(live, &db, &repo, number)
            })
            .await?;
        self.github.handle().changed();
        Ok(detail)
    }

    // Merges at `sha`; then deletes the head branch when asked and it is this repository's,
    // not its default and not protected.
    pub async fn github_merge_pull(
        &self,
        pull: String,
        method: String,
        sha: String,
        title: Option<String>,
        message: Option<String>,
        delete_branch: bool,
    ) -> CommandResult<PullDetail> {
        let (repo, number) = pull_number(&pull)?;
        self.editable(&repo)?;
        let method =
            MergeMethod::parse(&method).ok_or_else(|| invalid("Merge, squash or rebase."))?;
        if sha.is_empty() || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid("That isn’t a commit."));
        }
        let given = |text: Option<String>| {
            text.filter(|text| method != MergeMethod::Rebase && !text.trim().is_empty())
        };
        let merge = MergeRequest {
            method,
            sha,
            title: given(title),
            message: given(message),
        };
        let db = self.mirror_db()?;
        let (detail, deleting) = self
            .on_github(move |github, live| {
                let head = match delete_branch {
                    true => Some(
                        github
                            .pull_head(&repo, number)
                            .map_err(LiveFailure::read(&repo))?,
                    ),
                    false => None,
                };
                github
                    .merge_pull(&repo, number, &merge)
                    .map_err(LiveFailure::write(&repo, MERGE_PULL))?;
                let deleting = head
                    .filter(|head| head.repo.as_ref() == Some(&repo))
                    .map(|head| github.delete_branch(&repo, &head.branch))
                    .transpose()
                    .map_err(LiveFailure::write(&repo, DELETE_BRANCH));
                let detail = mirrored(live, &db, &repo, number)?;
                Ok((detail, deleting))
            })
            .await?;
        self.github.handle().changed();
        // A default or protected head is left, as GitHub's own button would.
        match deleting {
            Ok(_) => Ok(detail),
            Err(failure) => {
                Err(command_error(failure).led_by("Merged, but the branch wasn’t deleted."))
            }
        }
    }

    pub async fn github_pull_files(&self, pull: String) -> CommandResult<Vec<DiffFile>> {
        let (repo, number) = pull_number(&pull)?;
        self.on_github(move |github, _| {
            github
                .pull_files(&repo, number)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    pub async fn github_pull_commits(&self, pull: String) -> CommandResult<Vec<PullCommit>> {
        let (repo, number) = pull_number(&pull)?;
        self.on_github(move |github, _| {
            github
                .pull_commits(&repo, number)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    // The CI runs for the pull request's head, as `github_runs` lists them.
    pub async fn github_pull_checks(&self, pull: String) -> CommandResult<Vec<RunInfo>> {
        let (repo, number) = pull_number(&pull)?;
        self.on_github(move |github, _| {
            let runs = github
                .pull_checks(&repo, number)
                .map_err(LiveFailure::read(&repo))?;
            Ok(run_infos(&repo, runs))
        })
        .await
    }

    pub async fn github_line_comments(&self, pull: String) -> CommandResult<Vec<LineComment>> {
        let (repo, number) = pull_number(&pull)?;
        self.on_github(move |github, _| {
            github
                .line_comments(&repo, number)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    // One review with every pending line comment, on the diff read at `sha`. It reads nothing
    // after, so an error always means the review itself failed. This and the two below go out
    // only with the token of `sign_in`, the one they were written under.
    pub async fn github_review_pull(
        &self,
        sign_in: u32,
        pull: String,
        sha: String,
        event: String,
        body: String,
        comments: Vec<NewLineComment>,
    ) -> CommandResult<()> {
        let (repo, number) = pull_number(&pull)?;
        self.editable(&repo)?;
        let event = ReviewEvent::parse(&event)
            .ok_or_else(|| invalid("Approve, request changes or comment."))?;
        if event != ReviewEvent::Approve && comments.is_empty() && body.trim().is_empty() {
            return Err(invalid("Write a comment, or add one to a line."));
        }
        comments.iter().try_for_each(check_line_comment)?;
        self.on_github_as(Some(sign_in), move |github, _| {
            github
                .review_pull(&repo, number, &sha, event, &body, &comments)
                .map_err(LiveFailure::write(&repo, REVIEW_PULL))
        })
        .await
    }

    // "Add single comment": posted at once on the diff read at `sha`.
    pub async fn github_line_comment(
        &self,
        sign_in: u32,
        pull: String,
        sha: String,
        comment: NewLineComment,
    ) -> CommandResult<LineComment> {
        let (repo, number) = pull_number(&pull)?;
        self.editable(&repo)?;
        check_line_comment(&comment)?;
        if sha.trim().is_empty() {
            return Err(invalid("That isn’t a commit."));
        }
        self.on_github_as(Some(sign_in), move |github, _| {
            github
                .line_comment(&repo, number, &sha, &comment)
                .map_err(LiveFailure::write(&repo, COMMENT_ON_LINES))
        })
        .await
    }

    pub async fn github_reply_line_comment(
        &self,
        sign_in: u32,
        pull: String,
        id: i64,
        body: String,
    ) -> CommandResult<LineComment> {
        let (repo, number) = pull_number(&pull)?;
        self.editable(&repo)?;
        if body.trim().is_empty() {
            return Err(invalid("Write the reply first."));
        }
        self.on_github_as(Some(sign_in), move |github, _| {
            github
                .reply_line_comment(&repo, number, id, &body)
                .map_err(LiveFailure::write(&repo, COMMENT_ON_LINES))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use github_sync::{FixtureApi, GitHubApi, PullState};

    use super::*;
    use crate::github::ApiFactory;

    fn comment(side: &str, line: i64, start: Option<i64>, body: &str) -> NewLineComment {
        NewLineComment {
            path: "src/a.rs".to_owned(),
            line,
            side: side.to_owned(),
            start_line: start,
            start_side: None,
            body: body.to_owned(),
        }
    }

    fn live_over(api: &FixtureApi) -> Live {
        let given = api.clone();
        let connect: ApiFactory =
            Arc::new(move |_| Ok(Box::new(given.clone()) as Box<dyn GitHubApi>));
        Live::with(connect)
    }

    fn push(api: &FixtureApi, name: &str, vars: &[(&str, &str)]) {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../github-sync/tests/fixtures/{name}.json"));
        let mut json = std::fs::read_to_string(file).unwrap();
        for (key, value) in vars {
            json = json.replace(&format!("{{{{{key}}}}}"), value);
        }
        api.push_json(&json).unwrap();
    }

    #[test]
    fn pull_requests_are_named_by_a_number_github_gave() {
        assert_eq!(pull_number("o/r#12").unwrap().1, 12);
        let local = pull_number("o/r#local-6f1c1a52-2b5e-4c8a-9f43-6c1d5b1e2a10");
        assert_eq!(local.unwrap_err().code(), ErrorCode::PathInvalid);
        assert_eq!(
            pull_number("o/r").unwrap_err().code(),
            ErrorCode::PathInvalid
        );
    }

    #[test]
    fn branch_names_follow_git_and_a_head_may_name_its_fork() {
        assert!(check_branch("feature/x", false).is_ok());
        assert!(check_branch("ada:feature/x", true).is_ok());
        assert!(check_branch("ada:feature/x", false).is_err());
        assert!(check_branch(":x", true).is_err());
        let refused = check_branch("two words", false).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::PathInvalid);
        assert_eq!(
            refused.message(),
            Some("“two words” can’t be a branch name.")
        );
    }

    #[test]
    fn a_line_comment_needs_a_side_a_line_and_words() {
        assert!(check_line_comment(&comment("RIGHT", 4, Some(2), "Why?")).is_ok());
        assert!(check_line_comment(&comment("LEFT", 1, None, "Why?")).is_ok());
        for bad in [
            comment("right", 4, None, "Why?"),
            comment("RIGHT", 0, None, "Why?"),
            comment("RIGHT", 4, Some(0), "Why?"),
            comment("RIGHT", 4, None, "  "),
        ] {
            assert_eq!(
                check_line_comment(&bad).unwrap_err().code(),
                ErrorCode::PathInvalid
            );
        }
        let mut odd_start = comment("RIGHT", 4, Some(2), "Why?");
        odd_start.start_side = Some("MIDDLE".to_owned());
        assert!(check_line_comment(&odd_start).is_err());
    }

    #[test]
    fn a_write_brings_that_pull_request_into_the_mirror() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("github.db");
        let api = FixtureApi::new();
        push(&api, "one_pull", &[("state", "OPEN"), ("merged", "false")]);

        let detail = mirrored(&live_over(&api), &db, &RepoName::parse("o/r").unwrap(), 12).unwrap();

        assert_eq!(api.pending(), 0);
        assert_eq!(detail.summary.title, "Add the week and agenda views");
        assert_eq!(detail.summary.state, PullState::Open);
        assert_eq!(detail.comments.len(), 2);
    }

    #[test]
    fn a_refresh_that_fails_after_the_write_reads_the_mirrors_last_copy() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("github.db");
        let api = FixtureApi::new();
        let dropped = r#"[{ "method": "POST", "path": "/graphql", "network_error": "timed out" }]"#;
        api.push_json(dropped).unwrap();

        let failure =
            mirrored(&live_over(&api), &db, &RepoName::parse("o/r").unwrap(), 12).unwrap_err();

        assert_eq!(command_error(failure).code(), ErrorCode::NotFound);
    }
}
