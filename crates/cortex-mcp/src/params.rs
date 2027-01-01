// Tool arguments as agents send them (docs/02 §3); descriptions become the input schema.
use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

pub(crate) const DEFAULT_BRIEFING_TOKENS: usize = 2500;
pub(crate) const DEFAULT_SEARCH_LIMIT: usize = 8;
pub(crate) const DEFAULT_ISSUE_LIMIT: usize = 20;

fn default_briefing_tokens() -> usize {
    DEFAULT_BRIEFING_TOKENS
}

fn default_search_limit() -> usize {
    DEFAULT_SEARCH_LIMIT
}

fn default_issue_limit() -> usize {
    DEFAULT_ISSUE_LIMIT
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct BriefingParams {
    #[schemars(description = "Project name: projects/<project>.md, lowercase kebab-case")]
    pub project: String,
    #[schemars(description = "Rough token budget for the briefing")]
    #[serde(default = "default_briefing_tokens")]
    pub max_tokens: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct SearchParams {
    pub query: String,
    #[schemars(
        description = "Only notes whose frontmatter `type` is this; `attachment` for files"
    )]
    #[serde(rename = "type", default)]
    pub note_type: Option<String>,
    #[schemars(description = "Only notes whose frontmatter `status` is this")]
    #[serde(default)]
    pub status: Option<String>,
    #[schemars(description = "Most hits to return (at most 50)")]
    #[serde(default = "default_search_limit")]
    pub limit: usize,
    #[schemars(
        description = "Only this space's notes: its slug, as in `@<slug>/` paths; omit to search everything"
    )]
    #[serde(default)]
    pub space: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct OutlineParams {
    #[schemars(description = "Note path, with or without .md")]
    pub path: String,
    #[schemars(
        description = "Also list pages naming this note's title without linking it, with each sentence"
    )]
    #[serde(default)]
    pub unlinked: bool,
    #[schemars(description = "Where the unlinked list continues: the unlinked_next a call gave")]
    #[serde(default)]
    pub unlinked_from: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct ReadParams {
    #[schemars(description = "Note path, with or without .md, or an .attachments/ path")]
    pub path: String,
    #[schemars(description = "First line to return, 1-based, as kb_outline numbers lines")]
    #[serde(default)]
    pub start_line: Option<usize>,
    #[schemars(description = "Last line to return, inclusive")]
    #[serde(default)]
    pub end_line: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateNoteParams {
    #[schemars(description = "<slug> or <parent-path>/<slug>, every segment lowercase kebab-case")]
    pub path: String,
    pub title: String,
    #[schemars(description = "Optional label; it never decides where the note lives")]
    #[serde(rename = "type", default)]
    pub note_type: Option<String>,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CaptureParams {
    pub text: String,
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PatchMode {
    Replace,
    Append,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct PatchSectionParams {
    pub path: String,
    #[schemars(
        description = "Heading text, optionally with its #s: `Decisions` or `## Decisions`"
    )]
    pub heading: String,
    pub content: String,
    #[schemars(description = "rev_hash from kb_read or kb_outline")]
    pub rev_hash: String,
    pub mode: PatchMode,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct ReplaceTextParams {
    pub path: String,
    #[schemars(
        description = "Exact text from kb_read, line breaks included, found once in the body; add words around it if it repeats"
    )]
    pub old_text: String,
    #[schemars(description = "Text to put in its place; empty removes it")]
    pub new_text: String,
    #[schemars(description = "rev_hash from kb_read or kb_outline")]
    pub rev_hash: String,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReviewModeParam {
    CommentOnly,
    Suggest,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct AnnotationParams {
    #[schemars(
        description = "Exact text of one passage on one line, unique outside existing marks and code; add 3–5 words of context if it repeats"
    )]
    pub quote: String,
    pub comment: String,
    #[schemars(
        description = "Replacement text for the quote, one line; suggest mode only (comment_only refuses it)"
    )]
    #[serde(default)]
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct ReviewParams {
    pub path: String,
    #[schemars(description = "rev_hash from kb_read or kb_outline")]
    pub rev_hash: String,
    pub mode: ReviewModeParam,
    pub annotations: Vec<AnnotationParams>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveNoteParams {
    pub path: String,
    pub new_path: String,
    pub rev_hash: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct RenameNoteParams {
    pub path: String,
    #[schemars(description = "The new title, one line of plain text")]
    pub title: String,
    pub rev_hash: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct SetPropertiesParams {
    pub path: String,
    #[schemars(
        description = "Each property's new value by its name; null removes it. One left out stays"
    )]
    pub properties: BTreeMap<String, Value>,
    pub rev_hash: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct BinNoteParams {
    pub path: String,
    #[schemars(description = "rev_hash from kb_read or kb_outline")]
    pub rev_hash: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct ListBinParams {
    #[schemars(description = "Most pages to return (at most 500)")]
    #[serde(default = "default_task_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct RestoreNoteParams {
    #[schemars(description = "Where the page was, from kb_list_bin or kb_bin_note")]
    pub path: String,
    #[schemars(description = "bin_id from kb_list_bin or kb_bin_note")]
    pub bin_id: i64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct LogSessionParams {
    #[schemars(description = "Project name: projects/<project>.md must exist")]
    pub project: String,
    pub summary: String,
    #[serde(default)]
    pub changes: Vec<String>,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub blockers: Vec<String>,
    #[serde(default)]
    pub next_steps: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CalListParams {
    #[schemars(description = "First day, YYYY-MM-DD")]
    pub from: String,
    #[schemars(description = "Last day, YYYY-MM-DD, inclusive")]
    pub to: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TaskStatusParam {
    #[default]
    Open,
    Done,
    All,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct TasksParams {
    #[serde(default)]
    pub status: TaskStatusParam,
    #[schemars(description = "Only tasks due on or after this day, YYYY-MM-DD")]
    #[serde(default)]
    pub due_from: Option<String>,
    #[schemars(description = "Only tasks due on or before this day, YYYY-MM-DD")]
    #[serde(default)]
    pub due_to: Option<String>,
    #[schemars(description = "Only tasks without a due date; not with due_from or due_to")]
    #[serde(default)]
    pub no_due: bool,
    #[schemars(description = "Only the tasks on this page")]
    #[serde(default)]
    pub page: Option<String>,
    #[schemars(description = "Only tasks with this #tag, without the #, any case")]
    #[serde(default)]
    pub tag: Option<String>,
    #[schemars(description = "Most tasks to return (at most 500)")]
    #[serde(default = "default_task_limit")]
    pub limit: usize,
}

fn default_task_limit() -> usize {
    100
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct FolderViewParams {
    #[schemars(description = "The page whose sub-pages to list, with or without .md")]
    pub path: String,
    #[schemars(
        description = "A saved view's name, any case; omit for the first saved view, or every sub-page by title when the page has none"
    )]
    #[serde(default)]
    pub view: Option<String>,
    #[schemars(description = "Most pages to return (at most 500)")]
    #[serde(default = "default_task_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateEventParams {
    #[schemars(description = "<slug> or <parent-path>/<slug>, as for kb_create_note")]
    pub path: String,
    pub title: String,
    #[schemars(description = "First day, YYYY-MM-DD")]
    pub date: String,
    #[schemars(description = "Last day, YYYY-MM-DD, inclusive")]
    #[serde(default)]
    pub end: Option<String>,
    #[schemars(description = "Start time HH:MM; without it the event is all-day")]
    #[serde(default)]
    pub time: Option<String>,
    #[schemars(description = "End time HH:MM, only with a time")]
    #[serde(default)]
    pub end_time: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveEventParams {
    pub path: String,
    #[schemars(description = "New first day, YYYY-MM-DD; `end` moves by as many days")]
    pub date: String,
    pub rev_hash: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum StateFilterParam {
    #[default]
    Open,
    Closed,
    All,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum IssueStateParam {
    Open,
    Closed,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct ListIssuesParams {
    #[schemars(description = "owner/repo")]
    pub repo: String,
    #[serde(default)]
    pub state: StateFilterParam,
    #[schemars(description = "Only issues with this label, ignoring case")]
    #[serde(default)]
    pub label: Option<String>,
    #[schemars(description = "Most issues to return (at most 100)")]
    #[serde(default = "default_issue_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct IssueParams {
    #[schemars(description = "owner/repo#n, or owner/repo#local-<uuid> for one not yet sent")]
    #[serde(rename = "ref")]
    pub issue: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateIssueParams {
    #[schemars(description = "owner/repo, in the agent allowlist")]
    pub repo: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[schemars(description = "GitHub usernames")]
    #[serde(default)]
    pub assignees: Vec<String>,
    #[schemars(description = "An issue type's name, as the repository's owner defines them")]
    #[serde(rename = "type", default)]
    pub issue_type: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateIssueParams {
    #[schemars(description = "owner/repo#n")]
    #[serde(rename = "ref")]
    pub issue: String,
    #[schemars(description = "The updated_at gh_read_issue gave")]
    pub base_updated_at: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub state: Option<IssueStateParam>,
    #[schemars(description = "The full new label list")]
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    #[schemars(description = "The full new assignee list")]
    #[serde(default)]
    pub assignees: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct CommentParams {
    #[schemars(description = "owner/repo#n")]
    #[serde(rename = "ref")]
    pub issue: String,
    pub body: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct SetStatusParams {
    #[schemars(description = "owner/repo#n, already an item of the project")]
    #[serde(rename = "ref")]
    pub issue: String,
    #[schemars(description = "The project's title or id, as gh_read_issue lists it")]
    pub project: String,
    #[schemars(description = "One of the project's Status options")]
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct SetTaskDoneParams {
    pub path: String,
    #[schemars(description = "The task's 1-based line, from cal_list")]
    pub line: usize,
    pub done: bool,
    pub rev_hash: String,
}
