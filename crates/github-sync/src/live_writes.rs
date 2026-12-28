// Writes straight to GitHub with the everyday token (github-web plan): branches, pull
// requests, reviews and run actions. Never queued; a host refreshes a pull request into the
// mirror after writing it. `GitHubLive` is also the client the newer live reads share.

use percent_encoding::utf8_percent_encode;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::RepoName;

use crate::admin::{RunAction, plain, run_action};
use crate::api::{ApiRequest, GitHubApi, Method};
use crate::error::ApiError;
use crate::live::{BRANCH_PATH, Branch};
use crate::live_pulls::{LineComment, RestLineComment};
use crate::model::IssueState;
use crate::remote::{Remote, decode};

// GitHub's largest page.
pub(crate) const PAGE_SIZE: usize = 100;

// Live calls over one client, with GitHub's refusals worded as sentences.
pub struct GitHubLive<'a> {
    remote: Remote<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPull {
    pub base: String,
    pub head: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

// The fields an edit changes; one left None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullChanges {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<IssueState>,
    pub base: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

// `sha`: the head the user saw, so GitHub refuses if it moved. `title` and `message` None
// leave GitHub's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeRequest {
    pub method: MergeMethod,
    pub sha: String,
    pub title: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    Comment,
}

// A line comment to post: `line` the last line of a range, `side` LEFT (old) or RIGHT (new).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLineComment {
    pub path: String,
    pub line: i64,
    pub side: String,
    pub start_line: Option<i64>,
    pub start_side: Option<String>,
    pub body: String,
}

// How a branch delete went: deleted, with the sha it pointed at for Restore, or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchDelete {
    Deleted { sha: String },
    IsDefault,
    IsProtected,
}

// A repository's default branch and the merge methods it allows.
#[derive(Deserialize)]
pub(crate) struct RestRepo {
    pub default_branch: String,
    // Absent for tokens that can't push; GitHub then refuses a merge itself.
    #[serde(default = "allowed")]
    pub allow_merge_commit: bool,
    #[serde(default = "allowed")]
    pub allow_squash_merge: bool,
    #[serde(default = "allowed")]
    pub allow_rebase_merge: bool,
}

fn allowed() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct RestBranch {
    name: String,
    pub protected: bool,
    pub commit: RestBranchCommit,
}

#[derive(Deserialize)]
pub(crate) struct RestBranchCommit {
    pub sha: String,
    commit: CommitDates,
}

#[derive(Deserialize)]
struct CommitDates {
    committer: Option<Dated>,
}

#[derive(Deserialize)]
struct Dated {
    date: Option<String>,
}

#[derive(Deserialize)]
struct Created {
    number: u64,
}

#[derive(Deserialize)]
struct GitRef {
    object: GitObject,
}

#[derive(Deserialize)]
struct GitObject {
    sha: String,
}

impl MergeMethod {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "merge" => Some(Self::Merge),
            "squash" => Some(Self::Squash),
            "rebase" => Some(Self::Rebase),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }
}

impl ReviewEvent {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "APPROVE" => Some(Self::Approve),
            "REQUEST_CHANGES" => Some(Self::RequestChanges),
            "COMMENT" => Some(Self::Comment),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Comment => "COMMENT",
        }
    }
}

// Whether git takes `name` as a branch name (`git check-ref-format`).
pub fn branch_name_ok(name: &str) -> bool {
    const BANNED: &[char] = &[' ', '~', '^', ':', '?', '*', '[', '\\'];
    !name.is_empty()
        && name != "@"
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !["..", "//", "@{", "/."]
            .iter()
            .any(|banned| name.contains(banned))
        && !name.chars().any(|c| c.is_control() || BANNED.contains(&c))
}

// A full commit sha, as Restore passes.
fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.chars().all(|c| c.is_ascii_hexdigit())
}

// A branch name for a path, its slashes kept.
pub(crate) fn branch_path(name: &str) -> String {
    utf8_percent_encode(name, BRANCH_PATH).to_string()
}

impl<'a> GitHubLive<'a> {
    pub fn new(api: &'a dyn GitHubApi, now: i64) -> Self {
        Self {
            remote: Remote::new(api, now, None),
        }
    }

    pub(crate) fn remote(&self) -> &Remote<'a> {
        &self.remote
    }

    // A refusal with GitHub's own explanation as sentences, for the user to read.
    pub(crate) fn worded(&self, error: ApiError) -> ApiError {
        match error {
            ApiError::Refused { status, message } if status != 200 => {
                let body = self.remote.refusal().map(|answer| answer.body);
                ApiError::Refused {
                    status,
                    message: plain(status, &message, &body.unwrap_or_default()),
                }
            }
            other => other,
        }
    }

    pub(crate) fn send(&self, request: &ApiRequest) -> Result<Value, ApiError> {
        self.remote
            .call(request)
            .map_err(|error| self.worded(error))
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, path: String) -> Result<T, ApiError> {
        decode(self.send(&ApiRequest::get(path))?)
    }

    // A list read page by page, up to `max_pages` of `PAGE_SIZE`.
    pub(crate) fn pages<T: DeserializeOwned>(
        &self,
        path: &str,
        max_pages: usize,
    ) -> Result<Vec<T>, ApiError> {
        let joiner = if path.contains('?') { '&' } else { '?' };
        let mut found = Vec::new();
        for page in 1..=max_pages {
            let listed: Vec<T> =
                self.get(format!("{path}{joiner}per_page={PAGE_SIZE}&page={page}"))?;
            let full = listed.len() == PAGE_SIZE;
            found.extend(listed);
            if !full {
                break;
            }
        }
        Ok(found)
    }

    // GraphQL `data`; a name GitHub can't resolve is a 404, as REST gives it.
    pub(crate) fn graphql(&self, query: &str, variables: Value) -> Result<Value, ApiError> {
        self.remote
            .graphql(query, variables)
            .map_err(|error| match error {
                ApiError::Refused {
                    status: 200,
                    message,
                } if message.starts_with("Could not resolve") => ApiError::Refused {
                    status: 404,
                    message,
                },
                other => other,
            })
    }

    pub(crate) fn repo_facts(&self, repo: &RepoName) -> Result<RestRepo, ApiError> {
        self.get(format!("/repos/{repo}"))
    }

    pub(crate) fn branch(&self, repo: &RepoName, name: &str) -> Result<RestBranch, ApiError> {
        self.get(format!("/repos/{repo}/branches/{}", branch_path(name)))
    }

    // A new branch `name` at `from`, a branch name or a full sha; the branch as listed.
    pub fn create_branch(
        &self,
        repo: &RepoName,
        name: &str,
        from: &str,
    ) -> Result<Branch, ApiError> {
        let sha = if is_sha(from) {
            from.to_owned()
        } else {
            let found: GitRef =
                self.get(format!("/repos/{repo}/git/ref/heads/{}", branch_path(from)))?;
            found.object.sha
        };
        let body = json!({ "ref": format!("refs/heads/{name}"), "sha": sha });
        self.send(&ApiRequest::with_body(
            Method::Post,
            format!("/repos/{repo}/git/refs"),
            body,
        ))?;
        let made = self.branch(repo, name)?;
        Ok(Branch {
            name: made.name,
            sha: made.commit.sha,
            committed_at: made
                .commit
                .commit
                .committer
                .and_then(|committer| committer.date)
                .unwrap_or_default(),
            protected: made.protected,
        })
    }

    // Deletes `name` unless it is the default or a protected branch.
    pub fn delete_branch(&self, repo: &RepoName, name: &str) -> Result<BranchDelete, ApiError> {
        if self.repo_facts(repo)?.default_branch == name {
            return Ok(BranchDelete::IsDefault);
        }
        let found = self.branch(repo, name)?;
        if found.protected {
            return Ok(BranchDelete::IsProtected);
        }
        let path = format!("/repos/{repo}/git/refs/heads/{}", branch_path(name));
        self.send(&ApiRequest::bare(Method::Delete, path))?;
        Ok(BranchDelete::Deleted {
            sha: found.commit.sha,
        })
    }

    // Opens a pull request; its number.
    pub fn create_pull(&self, repo: &RepoName, pull: &NewPull) -> Result<u64, ApiError> {
        let body = json!({
            "base": pull.base,
            "head": pull.head,
            "title": pull.title,
            "body": pull.body,
            "draft": pull.draft,
        });
        let path = format!("/repos/{repo}/pulls");
        let created: Created =
            decode(self.send(&ApiRequest::with_body(Method::Post, path, body))?)?;
        Ok(created.number)
    }

    pub fn edit_pull(
        &self,
        repo: &RepoName,
        number: u64,
        changes: &PullChanges,
    ) -> Result<(), ApiError> {
        let mut body = json!({});
        if let Some(title) = &changes.title {
            body["title"] = json!(title);
        }
        if let Some(text) = &changes.body {
            body["body"] = json!(text);
        }
        if let Some(state) = changes.state {
            body["state"] = json!(state.as_str());
        }
        if let Some(base) = &changes.base {
            body["base"] = json!(base);
        }
        let path = format!("/repos/{repo}/pulls/{number}");
        self.send(&ApiRequest::with_body(Method::Patch, path, body))?;
        Ok(())
    }

    pub fn merge_pull(
        &self,
        repo: &RepoName,
        number: u64,
        merge: &MergeRequest,
    ) -> Result<(), ApiError> {
        let mut body = json!({ "merge_method": merge.method.as_str(), "sha": merge.sha });
        if let Some(title) = &merge.title {
            body["commit_title"] = json!(title);
        }
        if let Some(message) = &merge.message {
            body["commit_message"] = json!(message);
        }
        let path = format!("/repos/{repo}/pulls/{number}/merge");
        self.send(&ApiRequest::with_body(Method::Put, path, body))?;
        Ok(())
    }

    // One review holding every pending line comment; an empty `body` is left out. The comments
    // go on the diff read at `sha`, or GitHub would put them on the newest commit's lines.
    pub fn review_pull(
        &self,
        repo: &RepoName,
        number: u64,
        sha: &str,
        event: ReviewEvent,
        body: &str,
        comments: &[NewLineComment],
    ) -> Result<(), ApiError> {
        let mut review = json!({ "event": event.as_str() });
        if !body.trim().is_empty() {
            review["body"] = json!(body);
        }
        if !comments.is_empty() {
            let lines: Vec<Value> = comments.iter().map(comment_fields).collect();
            review["comments"] = json!(lines);
            review["commit_id"] = json!(sha);
        }
        let path = format!("/repos/{repo}/pulls/{number}/reviews");
        self.send(&ApiRequest::with_body(Method::Post, path, review))?;
        Ok(())
    }

    // One line comment posted at once, on the diff read at `sha`.
    pub fn line_comment(
        &self,
        repo: &RepoName,
        number: u64,
        sha: &str,
        comment: &NewLineComment,
    ) -> Result<LineComment, ApiError> {
        let mut fields = comment_fields(comment);
        fields["commit_id"] = json!(sha);
        let path = format!("/repos/{repo}/pulls/{number}/comments");
        let posted: RestLineComment =
            decode(self.send(&ApiRequest::with_body(Method::Post, path, fields))?)?;
        Ok(posted.into_comment())
    }

    pub fn reply_line_comment(
        &self,
        repo: &RepoName,
        number: u64,
        id: i64,
        body: &str,
    ) -> Result<LineComment, ApiError> {
        let path = format!("/repos/{repo}/pulls/{number}/comments/{id}/replies");
        let request = ApiRequest::with_body(Method::Post, path, json!({ "body": body }));
        let posted: RestLineComment = decode(self.send(&request)?)?;
        Ok(posted.into_comment())
    }

    // Re-runs a run, only its failed jobs, or cancels it.
    pub fn run_action(&self, repo: &RepoName, run: u64, action: RunAction) -> Result<(), ApiError> {
        run_action(&self.remote, repo, run, action).map_err(|error| self.worded(error))
    }
}

fn comment_fields(comment: &NewLineComment) -> Value {
    let mut fields = json!({
        "path": comment.path,
        "line": comment.line,
        "side": comment.side,
        "body": comment.body,
    });
    if let Some(start) = comment.start_line {
        fields["start_line"] = json!(start);
        fields["start_side"] = json!(comment.start_side.as_deref().unwrap_or(&comment.side));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_follow_git_rules() {
        for good in ["main", "feature/login", "fix-1.2", "user/x_y"] {
            assert!(branch_name_ok(good), "{good}");
        }
        for bad in [
            "", "@", "-x", "/x", ".x", "x/", "x.", "x.lock", "a..b", "a//b", "a@{b", "a/.b", "a b",
            "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "a\tb",
        ] {
            assert!(!branch_name_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_sha_is_forty_or_sixty_four_hex_digits() {
        assert!(is_sha(&"a1".repeat(20)));
        assert!(is_sha(&"0f".repeat(32)));
        assert!(!is_sha(&"a1".repeat(19)));
        assert!(!is_sha(&format!("{}g", "a".repeat(39))));
        assert!(!is_sha("main"));
    }
}
