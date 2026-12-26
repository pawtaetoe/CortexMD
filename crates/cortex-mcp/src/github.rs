// The gh_* tools over an endpoint's GitHub mirror (docs/04 §4). Writes are queued as the
// agent's and return at once; nothing here waits on GitHub.

use std::collections::HashSet;
use std::sync::Arc;

use github_sync::{
    FieldValue, IssueBrief, IssueDraft, IssueEdit, IssueRef, IssueState, IssueSummary, Mirror,
    OpStatus, Origin, OutboxFilter, OutboxOp, Queued, RepoName, StateFilter,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::github_host::GitHubHost;
use crate::params::{
    CommentParams, CreateIssueParams, IssueParams, IssueStateParam, ListIssuesParams,
    SetStatusParams, StateFilterParam, UpdateIssueParams,
};
use crate::reply::{self, ToolError, ToolResult};
use crate::server::CortexMcp;

const MAX_ISSUE_LIMIT: usize = 100;
// Characters of each comment gh_read_issue shows.
const COMMENT_CHARS: usize = 500;
// Unmirrored refs one briefing may fetch (docs/04 §4).
const ON_DEMAND_REFS: usize = 20;
// As vault-core budgets briefings.
const CHARS_PER_TOKEN: usize = 4;
const ISSUES_HEADING: &str = "\n## GitHub Issues\n";
const CUT_NOTE: &str = "… (more issues cut to fit max_tokens)\n";
// The project field a Status move sets.
const STATUS_FIELD: &str = "Status";

#[tool_router(router = github_router, vis = "pub(crate)")]
impl CortexMcp {
    #[tool(
        description = "Issues of a mirrored repository, most recently updated first: one `#n [state] title (labels) · updated <updated_at>` line each, flagged `· pending` while edits are queued and `· conflict` when one needs re-reading."
    )]
    async fn gh_list_issues(
        &self,
        Parameters(params): Parameters<ListIssuesParams>,
    ) -> CallToolResult {
        let repo = repo_name(&params.repo);
        let limit = params.limit.min(MAX_ISSUE_LIMIT);
        let result = self
            .on_mirror(move |mirror| {
                let repo = repo?;
                if !mirror.repos()?.contains(&repo) {
                    return Err(github_sync::Error::NotFound(repo.to_string()).into());
                }
                let state = match params.state {
                    StateFilterParam::Open => StateFilter::Open,
                    StateFilterParam::Closed => StateFilter::Closed,
                    StateFilterParam::All => StateFilter::All,
                };
                let repos = std::slice::from_ref(&repo);
                let issues = mirror.list_issues(repos, state, params.label.as_deref(), limit)?;
                let conflicted = conflicted(mirror)?;
                let lines: Vec<String> = issues
                    .iter()
                    .map(|issue| list_line(issue, conflicted.contains(&issue.issue)))
                    .collect();
                if lines.is_empty() {
                    return Ok(format!("No mirrored issues in {repo} match."));
                }
                Ok(lines.join("\n"))
            })
            .await;
        reply::text(result)
    }

    #[tool(
        description = "One mirrored issue: title, state, labels, assignees, project Status, body, the last 10 comments (truncated), updated_at, and its pending or conflicted ops. Pass its updated_at to gh_update_issue."
    )]
    async fn gh_read_issue(&self, Parameters(params): Parameters<IssueParams>) -> CallToolResult {
        let issue = issue_ref(&params.issue);
        let result = self
            .on_mirror(move |mirror| {
                let detail = mirror.issue(&issue?)?;
                let summary = &detail.summary;
                Ok(json!({
                    "ref": summary.issue,
                    "title": summary.title,
                    "state": summary.state,
                    "labels": summary.labels,
                    "assignees": summary.assignees,
                    "statuses": detail.statuses.iter().map(|status| json!({
                        "project": status.project,
                        "project_id": status.project_id,
                        "status": status.status,
                    })).collect::<Vec<Value>>(),
                    "updated_at": summary.updated_at,
                    "body": detail.body,
                    "comments": detail.comments.iter().map(|comment| json!({
                        "author": comment.author,
                        "created_at": comment.created_at,
                        "body": truncated(&comment.body, COMMENT_CHARS),
                        "pending": comment.pending,
                    })).collect::<Vec<Value>>(),
                    // Agents are told of waiting and conflicted ops only.
                    "ops": detail.ops.iter()
                        .filter(|op| op.status != OpStatus::Failed)
                        .map(op_json)
                        .collect::<Vec<Value>>(),
                }))
            })
            .await;
        reply::json(result)
    }

    #[tool(
        description = "Queues a new issue in an allowlisted repository. Returns op_id, status pending and a temporary owner/repo#local-<uuid> ref until GitHub numbers it."
    )]
    async fn gh_create_issue(
        &self,
        Parameters(params): Parameters<CreateIssueParams>,
    ) -> CallToolResult {
        let result = match repo_name(&params.repo) {
            Ok(repo) => {
                self.on_allowed(&repo.clone(), move |mirror| {
                    let draft = IssueDraft {
                        title: params.title,
                        body: params.body,
                        labels: params.labels,
                        assignees: params.assignees,
                        issue_type: params.issue_type,
                    };
                    Ok(queued(mirror.create_issue(&repo, &draft, Origin::Agent)?))
                })
                .await
            }
            Err(error) => Err(error),
        };
        reply::json(result)
    }

    #[tool(
        description = "Queues edits to an issue in an allowlisted repository; each field is checked against what you read. base_updated_at is the updated_at gh_read_issue gave; if the issue changed since, it fails with STALE_REV: re-read and resubmit. Returns op_id, status pending and ref."
    )]
    async fn gh_update_issue(
        &self,
        Parameters(params): Parameters<UpdateIssueParams>,
    ) -> CallToolResult {
        let result = match issue_ref(&params.issue) {
            Ok(issue) => {
                self.on_allowed(&issue.repo.clone(), move |mirror| {
                    let edit = IssueEdit {
                        title: params.title,
                        body: params.body,
                        state: params.state.map(|state| match state {
                            IssueStateParam::Open => IssueState::Open,
                            IssueStateParam::Closed => IssueState::Closed,
                        }),
                        labels: params.labels,
                        assignees: params.assignees,
                        ..IssueEdit::default()
                    };
                    let base = Some(params.base_updated_at.as_str());
                    Ok(queued(mirror.edit_issue(
                        &issue,
                        &edit,
                        base,
                        Origin::Agent,
                    )?))
                })
                .await
            }
            Err(error) => Err(error),
        };
        reply::json(result)
    }

    #[tool(
        description = "Queues a comment on an issue in an allowlisted repository; comments never conflict. Returns op_id, status pending and ref."
    )]
    async fn gh_comment(&self, Parameters(params): Parameters<CommentParams>) -> CallToolResult {
        let result = match issue_ref(&params.issue) {
            Ok(issue) => {
                self.on_allowed(&issue.repo.clone(), move |mirror| {
                    Ok(queued(mirror.comment(
                        &issue,
                        &params.body,
                        Origin::Agent,
                    )?))
                })
                .await
            }
            Err(error) => Err(error),
        };
        reply::json(result)
    }

    #[tool(
        description = "Queues a project Status move for an issue in an allowlisted repository, when this endpoint's token may move project items (else POLICY_DENIED). Returns op_id, status pending and ref."
    )]
    async fn gh_set_status(
        &self,
        Parameters(params): Parameters<SetStatusParams>,
    ) -> CallToolResult {
        let result = match issue_ref(&params.issue) {
            Ok(issue) => {
                self.on_allowed(&issue.repo.clone(), move |mirror| {
                    if !mirror.capabilities()?.status_moves {
                        return Err(ToolError::StatusMovesOff);
                    }
                    let projects = mirror.projects(std::slice::from_ref(&issue.repo))?;
                    let project = projects
                        .iter()
                        .find(|project| {
                            project.id == params.project
                                || project.title.eq_ignore_ascii_case(&params.project)
                        })
                        .ok_or_else(|| {
                            github_sync::Error::NotFound(format!("project {}", params.project))
                        })?;
                    let status = FieldValue::Option(params.status);
                    let queued_op = mirror.set_field(
                        &issue,
                        &project.id,
                        STATUS_FIELD,
                        status,
                        Origin::Agent,
                    )?;
                    Ok(queued(queued_op))
                })
                .await
            }
            Err(error) => Err(error),
        };
        reply::json(result)
    }
}

impl CortexMcp {
    // `briefing` with one line per issue the project note references, from the mirror,
    // within about `max_tokens`; bare refs where there is no mirror or no such issue.
    pub(crate) async fn with_issue_lines(
        &self,
        briefing: String,
        refs: Vec<IssueRef>,
        max_tokens: usize,
    ) -> String {
        if refs.is_empty() {
            return briefing;
        }
        let briefs = self.issue_briefs(refs.clone()).await;
        let lines = refs
            .iter()
            .zip(briefs)
            .map(|(issue, brief)| match brief {
                Some(brief) => format!("- {issue} [{}] {}", brief.state.as_str(), brief.title),
                None => format!("- {issue}"),
            })
            .collect();
        with_section(briefing, lines, max_tokens)
    }

    // Each ref's brief, `None` where it isn't mirrored. Repositories not yet mirrored are
    // fetched first when the host allows; a mirror failure leaves bare refs.
    async fn issue_briefs(&self, refs: Vec<IssueRef>) -> Vec<Option<IssueBrief>> {
        let bare = vec![None; refs.len()];
        let Some(host) = self.mirror_host().cloned() else {
            return bare;
        };
        let first = {
            let refs = refs.clone();
            self.on_mirror(move |mirror| briefs_of(mirror, &refs)).await
        };
        let (briefs, unmirrored) = match first {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(?error, "Briefing without GitHub issues");
                return bare;
            }
        };
        let fetch = host.fetch_on_demand(&unmirrored);
        if fetch.is_empty() {
            return briefs;
        }
        let fetched = self
            .on_mirror(move |mirror| {
                match mirror.refresh(&fetch) {
                    Ok(report) => {
                        for (repo, error) in report.failed {
                            let error = error.to_string();
                            tracing::warn!(%repo, error, "Couldn't fetch a repository a briefing names");
                        }
                    }
                    Err(error) => tracing::warn!(%error, "Couldn't fetch repositories a briefing names"),
                }
                briefs_of(mirror, &refs)
            })
            .await;
        match fetched {
            Ok((fetched, _)) => fetched,
            Err(error) => {
                tracing::warn!(?error, "Briefing with the issues mirrored before");
                briefs
            }
        }
    }

    // Runs `work` on the endpoint's mirror, after the tasks queued before it.
    async fn on_mirror<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Mirror) -> ToolResult<T> + Send + 'static,
    ) -> ToolResult<T> {
        let host = self.mirror_host().ok_or(ToolError::NoMirror)?;
        let (reply, result) = oneshot::channel();
        host.run(Box::new(move |mirror| {
            let _ = reply.send(work(mirror));
        }))
        .await
        .map_err(|_| ToolError::NoMirror)?;
        result.await.map_err(|_| ToolError::NoMirror)?
    }

    // `on_mirror` for a write to `repo`, refused outside the allowlist.
    async fn on_allowed<T: Send + 'static>(
        &self,
        repo: &RepoName,
        work: impl FnOnce(&mut Mirror) -> ToolResult<T> + Send + 'static,
    ) -> ToolResult<T> {
        let host = self.mirror_host().ok_or(ToolError::NoMirror)?;
        if !host.allowlist().contains(repo) {
            return Err(ToolError::RepoNotAllowed(repo.clone()));
        }
        self.on_mirror(work).await
    }

    fn mirror_host(&self) -> Option<&Arc<dyn GitHubHost>> {
        self.github.as_ref().filter(|host| host.has_mirror())
    }
}

// Each ref's brief, and the unmirrored repositories of the first ON_DEMAND_REFS refs the
// mirror lacks. Offline-made refs are never fetched: GitHub doesn't know them.
fn briefs_of(
    mirror: &Mirror,
    refs: &[IssueRef],
) -> ToolResult<(Vec<Option<IssueBrief>>, Vec<RepoName>)> {
    let briefs = refs
        .iter()
        .map(|issue| mirror.brief(issue))
        .collect::<Result<Vec<_>, _>>()?;
    let mirrored = mirror.repos()?;
    let missing = refs
        .iter()
        .zip(&briefs)
        .filter(|(issue, brief)| brief.is_none() && !issue.number.is_local())
        .take(ON_DEMAND_REFS);
    let mut unmirrored: Vec<RepoName> = Vec::new();
    for (issue, _) in missing {
        if !mirrored.contains(&issue.repo) && !unmirrored.contains(&issue.repo) {
            unmirrored.push(issue.repo.clone());
        }
    }
    Ok((briefs, unmirrored))
}

// `briefing` with a GitHub Issues section of as many `lines` as fit in about `max_tokens`;
// none at all if not one fits.
fn with_section(mut briefing: String, lines: Vec<String>, max_tokens: usize) -> String {
    let limit = max_tokens.saturating_mul(CHARS_PER_TOKEN);
    let used = briefing.chars().count() + ISSUES_HEADING.chars().count();
    let sizes: Vec<usize> = lines.iter().map(|line| line.chars().count() + 1).collect();
    let all_fit = used + sizes.iter().sum::<usize>() <= limit;
    let room = if all_fit {
        limit
    } else {
        limit.saturating_sub(CUT_NOTE.chars().count())
    };
    let mut section = String::from(ISSUES_HEADING);
    let mut total = used;
    let mut kept = 0;
    for (line, size) in lines.iter().zip(&sizes) {
        if total + size > room {
            break;
        }
        section.push_str(line);
        section.push('\n');
        total += size;
        kept += 1;
    }
    if kept == 0 {
        return briefing;
    }
    if !all_fit {
        section.push_str(CUT_NOTE);
    }
    briefing.push_str(&section);
    briefing
}

// `#n [state] title (labels) · updated <at>`, with its queued and conflicted flags.
fn list_line(issue: &IssueSummary, conflicted: bool) -> String {
    let mut line = format!(
        "#{} [{}] {}",
        issue.issue.number,
        issue.state.as_str(),
        issue.title,
    );
    if !issue.labels.is_empty() {
        line.push_str(&format!(" ({})", issue.labels.join(", ")));
    }
    line.push_str(&format!(" · updated {}", issue.updated_at));
    if issue.pending {
        line.push_str(" · pending");
    }
    if conflicted {
        line.push_str(" · conflict");
    }
    line
}

// Issues holding a conflicted op, which the agent must re-read.
fn conflicted(mirror: &Mirror) -> ToolResult<HashSet<IssueRef>> {
    let filter = OutboxFilter {
        status: Some(OpStatus::Conflict),
        target: None,
    };
    let ops = mirror.outbox(filter)?;
    Ok(ops.into_iter().map(|op| op.target).collect())
}

fn op_json(op: &OutboxOp) -> Value {
    json!({
        "op_id": op.op_id,
        "kind": op.payload.kind(),
        "origin": op.origin,
        "status": op.status,
        "error": op.error,
        "conflicts": op.conflicts,
    })
}

fn queued(queued: Queued) -> Value {
    json!({ "op_id": queued.op_id, "status": queued.status, "ref": queued.target })
}

fn repo_name(input: &str) -> ToolResult<RepoName> {
    RepoName::parse(input.trim())
        .ok_or_else(|| ToolError::Invalid(format!("{input} isn't owner/repo")))
}

fn issue_ref(input: &str) -> ToolResult<IssueRef> {
    IssueRef::parse(input.trim()).ok_or_else(|| {
        ToolError::Invalid(format!(
            "{input} isn't owner/repo#n or owner/repo#local-<uuid>"
        ))
    })
}

// The first `max` characters of `text`, marked when cut.
fn truncated(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}
