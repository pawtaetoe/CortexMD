// A pull request read live (github-web plan): what the Merge box needs, its files as parsed
// diffs, its commits, line comments and CI runs. Never mirrored.

use serde::{Deserialize, Serialize};
use serde_json::json;
use vault_core::RepoName;

use crate::admin::{Run, fetch_runs};
use crate::diff::{DiffFile, RestFile, diff_file};
use crate::error::ApiError;
use crate::live_writes::{GitHubLive, MergeMethod};
use crate::remote::Login;

// GitHub lists at most 3,000 files and 250 commits for a pull request.
const FILE_PAGES: usize = 30;
const COMMIT_PAGES: usize = 3;
const COMMENT_PAGES: usize = 10;

const MERGE_BLOCK: &str = "query MergeBlock($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewDecision
      commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
    }
  }
}";

// What the Conversation tab and Merge box need, read now.
// - `merge_methods`: those the repository allows, in order merge, squash, rebase.
// - `blocked`: None when a merge may go ahead, else why not in words.
// - `head_repo`: None when the fork is gone.
// - `merge_title` to `squash_message`: GitHub's own prefills, by method.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PullLive {
    pub head_sha: String,
    pub head_repo: Option<String>,
    pub mergeable: Option<bool>,
    pub mergeable_state: String,
    pub merge_methods: Vec<MergeMethod>,
    pub blocked: Option<String>,
    pub can_delete_branch: bool,
    pub merge_title: String,
    pub merge_message: String,
    pub squash_title: String,
    pub squash_message: String,
}

// The head a pull request is at, and where it lives; `repo` None when the fork is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullHead {
    pub sha: String,
    pub branch: String,
    pub repo: Option<RepoName>,
}

// `title`: the message's first line; `author` the login, else the name git holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PullCommit {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
    pub authored_at: String,
}

// A comment on a diff line; `line` None once the line it was on changed (`outdated`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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

#[derive(Deserialize)]
struct RestPull {
    number: u64,
    title: String,
    state: String,
    #[serde(default)]
    merged: bool,
    mergeable: Option<bool>,
    mergeable_state: Option<String>,
    head: RestHead,
}

#[derive(Deserialize)]
struct RestHead {
    label: String,
    #[serde(rename = "ref")]
    branch: String,
    sha: String,
    repo: Option<FullName>,
}

#[derive(Deserialize)]
struct FullName {
    full_name: String,
}

#[derive(Deserialize)]
pub(crate) struct RestCommit {
    pub sha: String,
    pub html_url: String,
    pub commit: GitCommit,
    pub author: Option<Login>,
}

#[derive(Deserialize)]
pub(crate) struct GitCommit {
    pub message: String,
    pub author: Option<GitAuthor>,
}

#[derive(Deserialize)]
pub(crate) struct GitAuthor {
    pub name: Option<String>,
    pub date: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RestLineComment {
    id: i64,
    path: String,
    line: Option<i64>,
    side: Option<String>,
    start_line: Option<i64>,
    in_reply_to_id: Option<i64>,
    user: Option<Login>,
    body: String,
    created_at: String,
}

impl RestLineComment {
    pub fn into_comment(self) -> LineComment {
        LineComment {
            id: self.id,
            path: self.path,
            outdated: self.line.is_none(),
            line: self.line,
            side: self.side.unwrap_or_else(|| "RIGHT".to_owned()),
            start_line: self.start_line,
            in_reply_to: self.in_reply_to_id,
            author: self.user.map(|user| user.login),
            body: self.body,
            created_at: self.created_at,
        }
    }
}

impl RestCommit {
    // The login GitHub matched, else the name git holds.
    pub fn author(&self) -> Option<String> {
        self.author
            .as_ref()
            .map(|user| user.login.clone())
            .or_else(|| {
                self.commit
                    .author
                    .as_ref()
                    .and_then(|author| author.name.clone())
            })
    }

    pub fn authored_at(&self) -> String {
        self.commit
            .author
            .as_ref()
            .and_then(|author| author.date.clone())
            .unwrap_or_default()
    }

    pub fn title(&self) -> String {
        self.commit
            .message
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    }
}

impl GitHubLive<'_> {
    fn rest_pull(&self, repo: &RepoName, number: u64) -> Result<RestPull, ApiError> {
        self.get(format!("/repos/{repo}/pulls/{number}"))
    }

    pub fn pull_head(&self, repo: &RepoName, number: u64) -> Result<PullHead, ApiError> {
        let pull = self.rest_pull(repo, number)?;
        Ok(PullHead {
            sha: pull.head.sha,
            branch: pull.head.branch,
            repo: pull
                .head
                .repo
                .and_then(|repo| RepoName::parse(&repo.full_name)),
        })
    }

    pub fn pull_live(&self, repo: &RepoName, number: u64) -> Result<PullLive, ApiError> {
        let pull = self.rest_pull(repo, number)?;
        let facts = self.repo_facts(repo)?;
        let commits = self.rest_commits(repo, number)?;
        let head_repo = pull.head.repo.as_ref().map(|head| head.full_name.clone());
        let same_repo = head_repo
            .as_deref()
            .is_some_and(|head| head.eq_ignore_ascii_case(repo.as_str()));
        let can_delete_branch = same_repo
            && pull.head.branch != facts.default_branch
            && match self.branch(repo, &pull.head.branch) {
                Ok(found) => !found.protected,
                // Already deleted.
                Err(ApiError::Refused { status: 404, .. }) => false,
                Err(error) => return Err(error),
            };
        let merge_methods = [
            (facts.allow_merge_commit, MergeMethod::Merge),
            (facts.allow_squash_merge, MergeMethod::Squash),
            (facts.allow_rebase_merge, MergeMethod::Rebase),
        ]
        .into_iter()
        .filter_map(|(allowed, method)| allowed.then_some(method))
        .collect();
        let mergeable_state = pull
            .mergeable_state
            .clone()
            .unwrap_or_else(|| "unknown".to_owned());
        let blocked = self.blocked(repo, &pull, &mergeable_state)?;
        let squash_message: Vec<String> = commits
            .iter()
            .map(|commit| format!("* {}", commit.commit.message.trim_end()))
            .collect();
        Ok(PullLive {
            head_sha: pull.head.sha,
            head_repo,
            mergeable: pull.mergeable,
            mergeable_state,
            merge_methods,
            blocked,
            can_delete_branch,
            merge_title: format!(
                "Merge pull request #{} from {}",
                pull.number,
                pull.head.label.replacen(':', "/", 1),
            ),
            merge_message: pull.title.clone(),
            squash_title: format!("{} (#{})", pull.title, pull.number),
            squash_message: squash_message.join("\n\n"),
        })
    }

    // Why a merge can't go ahead now, as GitHub's merge state says.
    fn blocked(
        &self,
        repo: &RepoName,
        pull: &RestPull,
        state: &str,
    ) -> Result<Option<String>, ApiError> {
        let reason = if pull.merged {
            "This pull request was merged."
        } else if pull.state != "open" {
            "This pull request is closed."
        } else if state == "dirty" || pull.mergeable == Some(false) {
            "This branch has conflicts."
        } else if state == "unknown" || pull.mergeable.is_none() {
            "GitHub is still checking whether this can merge."
        } else if state == "draft" {
            "This pull request is still a draft."
        } else if state == "behind" {
            "This branch is out of date with its base branch."
        } else if state == "blocked" {
            return self.block_reason(repo, pull.number).map(Some);
        } else {
            return Ok(None);
        };
        Ok(Some(reason.to_owned()))
    }

    // What the base branch's rules wait on: failed checks first, then reviews.
    fn block_reason(&self, repo: &RepoName, number: u64) -> Result<String, ApiError> {
        let variables = json!({ "owner": repo.owner(), "name": repo.name(), "number": number });
        let data = self.graphql(MERGE_BLOCK, variables)?;
        let pull = &data["repository"]["pullRequest"];
        let checks = pull["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"]
            .as_str()
            .unwrap_or_default();
        let review = pull["reviewDecision"].as_str().unwrap_or_default();
        let reason = match (checks, review) {
            ("FAILURE" | "ERROR", _) => "Checks failed on a protected branch.",
            (_, "CHANGES_REQUESTED") => "Changes were requested in a review.",
            (_, "REVIEW_REQUIRED") => "A review is required.",
            ("PENDING" | "EXPECTED", _) => "Checks are still running on a protected branch.",
            _ => "The base branch’s rules block merging.",
        };
        Ok(reason.to_owned())
    }

    fn rest_commits(&self, repo: &RepoName, number: u64) -> Result<Vec<RestCommit>, ApiError> {
        self.pages(
            &format!("/repos/{repo}/pulls/{number}/commits"),
            COMMIT_PAGES,
        )
    }

    pub fn pull_files(&self, repo: &RepoName, number: u64) -> Result<Vec<DiffFile>, ApiError> {
        let files: Vec<RestFile> =
            self.pages(&format!("/repos/{repo}/pulls/{number}/files"), FILE_PAGES)?;
        Ok(files.into_iter().map(diff_file).collect())
    }

    // Oldest first, as GitHub lists them.
    pub fn pull_commits(&self, repo: &RepoName, number: u64) -> Result<Vec<PullCommit>, ApiError> {
        Ok(self
            .rest_commits(repo, number)?
            .into_iter()
            .map(|commit| PullCommit {
                title: commit.title(),
                author: commit.author(),
                authored_at: commit.authored_at(),
                sha: commit.sha,
            })
            .collect())
    }

    // The CI runs for the pull request's head, newest first.
    pub fn pull_checks(&self, repo: &RepoName, number: u64) -> Result<Vec<Run>, ApiError> {
        let head = self.pull_head(repo, number)?;
        let runs = fetch_runs(self.remote(), repo, Some(&head.sha), 1);
        Ok(runs.map_err(|error| self.worded(error))?.runs)
    }

    // Oldest first, replies after what they answer.
    pub fn line_comments(
        &self,
        repo: &RepoName,
        number: u64,
    ) -> Result<Vec<LineComment>, ApiError> {
        let listed: Vec<RestLineComment> = self.pages(
            &format!("/repos/{repo}/pulls/{number}/comments"),
            COMMENT_PAGES,
        )?;
        Ok(listed
            .into_iter()
            .map(RestLineComment::into_comment)
            .collect())
    }
}
