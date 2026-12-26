// What the mirror's reads return (docs/04 §3, §4).

use serde::{Deserialize, Serialize};
use vault_core::{IssueRef, RepoName};

use crate::error::ApiError;
use crate::ops::OutboxOp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IssueState {
    Open,
    Closed,
}

impl IssueState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }

    // `open` as stored and sent over REST, or `OPEN` as GraphQL has it.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFilter {
    Open,
    Closed,
    All,
}

// An issue as lists show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueSummary {
    pub issue: IssueRef,
    pub title: String,
    pub state: IssueState,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub updated_at: String,
    // Edits are queued on it and not yet on GitHub.
    pub pending: bool,
}

// What a `[[gh:…]]` chip and the agent briefing show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueBrief {
    pub issue: IssueRef,
    pub state: IssueState,
    pub title: String,
    pub assignees: Vec<String>,
    pub updated_at: String,
}

// One issue in full, as `gh_read_issue` and the issue detail show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueDetail {
    pub summary: IssueSummary,
    pub body: String,
    pub author: Option<String>,
    pub milestone: Option<String>,
    pub issue_type: Option<String>,
    pub created_at: String,
    // Its Status in each project holding it.
    pub statuses: Vec<ProjectStatus>,
    pub parent: Option<IssueRef>,
    pub sub_issues: Vec<IssueBrief>,
    // The last 10, oldest first.
    pub comments: Vec<Comment>,
    // Its pending and conflicted ops, oldest first.
    pub ops: Vec<OutboxOp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectStatus {
    pub project_id: String,
    pub project: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Comment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    // Queued and not yet on GitHub.
    pub pending: bool,
}

// A repository's label; `color` is GitHub's hex without the `#`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Label {
    pub name: String,
    pub color: String,
}

// A ProjectV2 linked to a mirrored repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Project {
    pub id: String,
    pub owner: String,
    pub number: u64,
    pub title: String,
    // GitHub lets this token change its items.
    pub can_update: bool,
    // The options of its Status field, in board order.
    pub status_options: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum BoardScope<'a> {
    // The repositories' open issues grouped by label.
    Repos(&'a [RepoName]),
    // A project's items grouped by its Status field; the id from `projects`.
    Project(&'a str),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Board {
    pub columns: Vec<BoardColumn>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BoardColumn {
    // `None` gathers items without a Status, or issues without a label.
    pub name: Option<String>,
    pub issues: Vec<IssueSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PullState {
    Open,
    Closed,
    Merged,
}

impl PullState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }

    // `open` as stored, or `OPEN` as GraphQL has it.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            "merged" => Some(Self::Merged),
            _ => None,
        }
    }
}

// GitHub's review decision on a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

impl Review {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::ReviewRequired => "review_required",
        }
    }

    // `approved` as stored, or `APPROVED` as GraphQL has it.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "approved" => Some(Self::Approved),
            "changes_requested" => Some(Self::ChangesRequested),
            "review_required" => Some(Self::ReviewRequired),
            _ => None,
        }
    }
}

// The head commit's checks, all rolled into one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Checks {
    Success,
    Failure,
    Pending,
}

impl Checks {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Pending => "pending",
        }
    }

    // As stored, or GitHub's rollup state: ERROR counts as failure, EXPECTED as pending.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "success" => Some(Self::Success),
            "failure" | "error" => Some(Self::Failure),
            "pending" | "expected" => Some(Self::Pending),
            _ => None,
        }
    }
}

// A pull request as lists show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PullSummary {
    pub pull: IssueRef,
    pub title: String,
    pub state: PullState,
    pub draft: bool,
    pub author: Option<String>,
    // Branch names.
    pub head: String,
    pub base: String,
    pub review: Option<Review>,
    pub checks: Option<Checks>,
    pub updated_at: String,
    // A queued comment waits to be sent.
    pub pending: bool,
}

// One pull request in full.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PullDetail {
    pub summary: PullSummary,
    pub body: String,
    pub created_at: String,
    // The last 10, oldest first.
    pub comments: Vec<Comment>,
    // Its pending and conflicted ops, oldest first.
    pub ops: Vec<OutboxOp>,
}

// What the token may do, as last seen by refresh (docs/04 §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    // Some mirrored project's items can be moved, so `gh_set_status` is offered.
    pub status_moves: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefreshReport {
    // Issues, project items and pull requests written to the mirror.
    pub issues: usize,
    pub items: usize,
    pub pulls: usize,
    // Repositories not brought fully up to date, and why; their cursors keep what was done.
    pub failed: Vec<(RepoName, ApiError)>,
}
