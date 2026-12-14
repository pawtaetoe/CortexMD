// Queued edits and their outcomes (docs/04 §3, Offline Edits).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use vault_core::IssueRef;

use crate::model::IssueState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Human,
    Agent,
}

impl Origin {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            _ => None,
        }
    }
}

// `pending` until GitHub took it (`sent`), refused it (`failed`) or changed what it edits
// (`conflict`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpStatus {
    Pending,
    Sent,
    Conflict,
    Failed,
}

impl OpStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::Conflict => "conflict",
            Self::Failed => "failed",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(Self::Pending),
            "sent" => Some(Self::Sent),
            "conflict" => Some(Self::Conflict),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

// Which side a conflict keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Mine,
    Theirs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueDraft {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    // An issue type's name, as the repository's owner defines them.
    pub issue_type: Option<String>,
}

// The fields to change; `None` leaves one as it is. `Some(None)` clears a milestone or type.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<IssueState>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
    // A milestone's title.
    pub milestone: Option<Option<String>>,
    pub issue_type: Option<Option<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueField {
    Title,
    Body,
    State,
    Labels,
    Assignees,
    Milestone,
    IssueType,
}

impl IssueField {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Body => "body",
            Self::State => "state",
            Self::Labels => "labels",
            Self::Assignees => "assignees",
            Self::Milestone => "milestone",
            Self::IssueType => "issue_type",
        }
    }
}

// One field's change: its value as read when the edit was made, and the new one, as JSON
// (text, `open`/`closed`, a list of names, or `null`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldEdit {
    pub field: IssueField,
    pub base: Value,
    pub value: Value,
}

// A project item field's value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum FieldValue {
    // A single-select option by name, as a Status column.
    Option(String),
    Text(String),
    Number(f64),
    // `YYYY-MM-DD`.
    Date(String),
    Clear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpPayload {
    CreateIssue {
        draft: IssueDraft,
    },
    EditIssue {
        fields: Vec<FieldEdit>,
    },
    // Append-only: it never conflicts.
    Comment {
        body: String,
    },
    SubIssueAdd {
        child: IssueRef,
    },
    SubIssueRemove {
        child: IssueRef,
    },
    // Ids resolved from the mirror when queued; names kept for display.
    SetField {
        project_id: String,
        item_id: String,
        field_id: String,
        field: String,
        base: FieldValue,
        value: FieldValue,
    },
    // On a pull request, whose op targets `owner/repo#number`; append-only like `Comment`.
    CommentOnPull {
        body: String,
    },
}

impl OpPayload {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::CreateIssue { .. } => "create_issue",
            Self::EditIssue { .. } => "edit_issue",
            Self::Comment { .. } => "comment",
            Self::SubIssueAdd { .. } => "sub_issue_add",
            Self::SubIssueRemove { .. } => "sub_issue_remove",
            Self::SetField { .. } => "set_field",
            Self::CommentOnPull { .. } => "comment_on_pull",
        }
    }
}

// A field changed on GitHub since the op's base was read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldConflict {
    pub field: String,
    pub base: Value,
    pub mine: Value,
    pub theirs: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutboxOp {
    pub op_id: String,
    pub origin: Origin,
    pub target: IssueRef,
    pub payload: OpPayload,
    pub status: OpStatus,
    pub error: Option<String>,
    // Set while `status` is `conflict`.
    pub conflicts: Vec<FieldConflict>,
    // Unix seconds.
    pub created_at: i64,
    pub attempts: u32,
    pub next_attempt_at: i64,
}

// What every write returns once its op is queued.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Queued {
    pub op_id: String,
    pub status: OpStatus,
    // The issue it applies to: `owner/repo#local-<uuid>` for a new one until it is pushed.
    pub target: IssueRef,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OutboxFilter<'a> {
    pub status: Option<OpStatus>,
    pub target: Option<&'a IssueRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReplayReport {
    // Op ids, in the order replayed.
    pub sent: Vec<String>,
    pub conflicts: Vec<String>,
    pub failed: Vec<String>,
    // Offline issues and the numbers GitHub gave them, for rewriting note links.
    pub renumbered: Vec<(IssueRef, IssueRef)>,
}
