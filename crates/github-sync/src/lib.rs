// The GitHub Work tier (docs/04 §3): a local mirror of issues, projects and pull requests,
// readable and editable offline, with an outbox of queued edits replayed in order when GitHub
// answers.
// The Admin tier (docs/04 §5) reaches GitHub directly and keeps nothing.

mod admin;
mod api;
mod clock;
mod error;
mod fixture;
mod http;
mod live;
mod mirror;
mod model;
mod ops;
mod outbox;
mod pull_reads;
mod pull_refresh;
mod reads;
mod refresh;
mod remote;
mod replay;
mod repos;
mod schema;
mod tables;
mod writes;

pub use admin::{
    Admin, AdminError, AdminResult, Collaborator, Delivery, DeployKey, Enforcement, Hook,
    HookContentType, InputType, Invitation, NewHook, RepoChanges, RepoSettings, Role, Ruleset,
    RulesetDetail, Run, Runs, SecretEntry, SecretKind, SecretScope, SecretText, Variable,
    Visibility, Workflow, WorkflowInput,
};
pub use api::{ApiRequest, ApiResponse, GitHubApi, Method, NetworkError};
pub use error::{ApiError, Error, Result};
pub use fixture::{Exchange, FixtureApi, Reply};
pub use http::HttpApi;
pub use live::{Branch, Branches, compare_branches, list_branches, list_runs};
pub use mirror::Mirror;
pub use model::{
    Board, BoardColumn, BoardScope, Capabilities, Checks, Comment, IssueBrief, IssueDetail,
    IssueState, IssueSummary, Label, Project, ProjectStatus, PullDetail, PullState, PullSummary,
    RefreshReport, Review, StateFilter,
};
pub use ops::{
    FieldConflict, FieldEdit, FieldValue, IssueDraft, IssueEdit, IssueField, Keep, OpPayload,
    OpStatus, Origin, OutboxFilter, OutboxOp, Queued, ReplayReport,
};
pub use repos::{AvailableRepo, AvailableRepos, available_repos};
pub use vault_core::{IssueNumber, IssueRef, RepoName};
