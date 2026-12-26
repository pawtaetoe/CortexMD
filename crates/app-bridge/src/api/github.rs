// The GitHub Work tier (docs/04 §2–§4) over app-core's mirror commands: Settings → GitHub,
// the Issues view's List and Board, the issue detail with its queued edits, and Task to Issue
// and Issue to Note. Issues are named `owner/repo#12`, or `owner/repo#local-<uuid>` until
// GitHub numbers one made offline. The token goes in and is never read back or logged.

use std::sync::Arc;

use app_core::github_sync::Keep;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{invalid, on_runtime, typed};

// Why the last refresh didn't bring everything in: `kind` is noToken, badToken, missingScope
// (with `repo`), offline, rateLimited or failed (with `message`).
#[derive(Deserialize)]
pub struct GitHubProblem {
    pub kind: String,
    pub repo: Option<String>,
    pub message: Option<String>,
}

// Settings → GitHub: `token` none, saved or session (no credential store, so it lasts until
// CortexMD quits). Never the token itself.
// - `repos`: the mirrored repositories, Local's links then every openable space's.
// - `local_repos`: Local's links, kept on this device.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSettings {
    pub token: String,
    pub repos: Vec<String>,
    pub local_repos: Vec<String>,
    pub agent_repos: Vec<String>,
}

// - `last_refreshed`: unix seconds, None until a refresh finished this session.
// - `status_moves`: the token may move project items between Status columns.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubStatus {
    pub refreshing: bool,
    pub last_refreshed: Option<i64>,
    pub problem: Option<GitHubProblem>,
    pub status_moves: bool,
}

// One repository's read-only lock: `reason` owned, alwaysEditable, unlocked or locked;
// `unlocked_until` unix seconds while an unlock runs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoLockState {
    pub repo: String,
    pub editable: bool,
    pub reason: String,
    pub unlocked_until: Option<i64>,
}

#[derive(Deserialize)]
pub struct RepoChoice {
    pub name: String,
    pub private: bool,
    pub description: Option<String>,
}

// The repositories the token reaches, newest pushed first; `more` when it reaches more than
// were read; `problem` when none could be listed.
#[derive(Deserialize)]
pub struct RepoChoices {
    pub repos: Vec<RepoChoice>,
    pub more: bool,
    pub problem: Option<GitHubProblem>,
}

// A project linked to a mirrored repository; `status_options` its board's columns in order.
#[derive(Deserialize)]
pub struct IssueProject {
    pub id: String,
    pub title: String,
    pub can_update: bool,
    pub status_options: Vec<String>,
}

// An issue as lists show it; `state` open or closed, `pending` while edits wait to send.
#[derive(Clone, Deserialize)]
pub struct IssueSummary {
    pub issue: String,
    pub title: String,
    pub state: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub updated_at: String,
    pub pending: bool,
}

// A repository's label; `color` is hex without the `#`.
#[derive(Deserialize)]
pub struct IssueLabel {
    pub name: String,
    pub color: String,
}

// `name` None gathers items with no Status, or issues with no label.
#[derive(Deserialize)]
pub struct IssueColumn {
    pub name: Option<String>,
    pub issues: Vec<IssueSummary>,
}

#[derive(Deserialize)]
pub struct IssueBoard {
    pub columns: Vec<IssueColumn>,
}

#[derive(Deserialize)]
pub struct IssueStatusIn {
    pub project_id: String,
    pub project: String,
    pub status: String,
}

#[derive(Deserialize)]
pub struct SubIssue {
    pub issue: String,
    pub state: String,
    pub title: String,
}

#[derive(Deserialize)]
pub struct IssueComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    pub pending: bool,
}

// One field GitHub changed while an edit waited, each side in words.
pub struct ChangeConflict {
    pub field: String,
    pub mine: String,
    pub theirs: String,
}

// A queued edit on the issue: `status` pending, conflict or failed; `kind` as the outbox
// names it (create_issue, edit_issue, comment, set_field, …). `text` is what was written.
pub struct QueuedChange {
    pub op_id: String,
    pub kind: String,
    pub status: String,
    pub text: Option<String>,
    pub error: Option<String>,
    pub conflicts: Vec<ChangeConflict>,
}

pub struct IssueDetail {
    pub summary: IssueSummary,
    pub body: String,
    pub author: Option<String>,
    pub milestone: Option<String>,
    pub issue_type: Option<String>,
    pub created_at: String,
    pub statuses: Vec<IssueStatusIn>,
    pub parent: Option<String>,
    pub sub_issues: Vec<SubIssue>,
    pub comments: Vec<IssueComment>,
    pub changes: Vec<QueuedChange>,
}

// What a queued write returns: `target` the issue it applies to, `owner/repo#local-<uuid>`
// for a new one until it is sent.
#[derive(Deserialize)]
pub struct QueuedWrite {
    pub op_id: String,
    pub status: String,
    pub target: String,
}

// The fields an edit changes; one left None stays as it is. `state` open or closed.
pub struct IssueEdit {
    pub title: Option<String>,
    pub state: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct LinkedNote {
    pub path: String,
    pub title: String,
}

#[derive(Deserialize)]
struct RawConflict {
    field: String,
    mine: Value,
    theirs: Value,
}

// An outbox op as app-core sends it, before `change` words it.
#[derive(Deserialize)]
pub(crate) struct RawOp {
    op_id: String,
    payload: Value,
    status: String,
    error: Option<String>,
    #[serde(default)]
    conflicts: Vec<RawConflict>,
}

#[derive(Deserialize)]
struct RawDetail {
    summary: IssueSummary,
    body: String,
    author: Option<String>,
    milestone: Option<String>,
    issue_type: Option<String>,
    created_at: String,
    statuses: Vec<IssueStatusIn>,
    parent: Option<String>,
    sub_issues: Vec<SubIssue>,
    comments: Vec<IssueComment>,
    ops: Vec<RawOp>,
}

// A field's value in words: lists joined, nothing as "none".
fn field_text(value: &Value) -> String {
    match value {
        Value::Null => "none".to_owned(),
        Value::String(text) if text.is_empty() => "none".to_owned(),
        Value::String(text) => text.clone(),
        Value::Array(items) if items.is_empty() => "none".to_owned(),
        Value::Array(items) => items.iter().map(field_text).collect::<Vec<_>>().join(", "),
        Value::Object(map) => {
            field_text(map.get("value").or(map.get("name")).unwrap_or(&Value::Null))
        }
        other => other.to_string(),
    }
}

// The titles, descriptions and comments an op carries, to copy back if it is refused.
fn written_text(payload: &Value) -> Option<String> {
    let edited = payload["fields"].as_array().into_iter().flatten();
    let edited = edited
        .filter(|edit| edit["field"] == "title" || edit["field"] == "body")
        .map(|edit| &edit["value"]);
    let parts: Vec<&str> = [
        &payload["draft"]["title"],
        &payload["draft"]["body"],
        &payload["body"],
    ]
    .into_iter()
    .chain(edited)
    .filter_map(Value::as_str)
    .filter(|text| !text.is_empty())
    .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

pub(crate) fn change(op: RawOp) -> QueuedChange {
    QueuedChange {
        kind: op.payload["kind"].as_str().unwrap_or_default().to_owned(),
        text: written_text(&op.payload),
        op_id: op.op_id,
        status: op.status,
        error: op.error,
        conflicts: op
            .conflicts
            .into_iter()
            .map(|conflict| ChangeConflict {
                field: conflict.field.replace('_', " "),
                mine: field_text(&conflict.mine),
                theirs: field_text(&conflict.theirs),
            })
            .collect(),
    }
}

fn detail(raw: RawDetail) -> IssueDetail {
    IssueDetail {
        summary: raw.summary,
        body: raw.body,
        author: raw.author,
        milestone: raw.milestone,
        issue_type: raw.issue_type,
        created_at: raw.created_at,
        statuses: raw.statuses,
        parent: raw.parent,
        sub_issues: raw.sub_issues,
        comments: raw.comments,
        changes: raw.ops.into_iter().map(change).collect(),
    }
}

impl CortexApp {
    pub async fn github_settings(&self) -> Result<GitHubSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_info().await?) }).await
    }

    // Keeps the work token and refreshes; an admin token or a paste that isn't a token is
    // refused in words.
    pub async fn github_set_token(&self, token: String) -> Result<GitHubSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_set_token(token).await?) }).await
    }

    pub async fn github_remove_token(&self) -> Result<GitHubSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_remove_token().await?) }).await
    }

    // The repositories agents may write to.
    pub async fn github_set_agent_repos(
        &self,
        repos: Vec<String>,
    ) -> Result<GitHubSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_set_agent_repos(repos).await?) }).await
    }

    // Links `repos` to `section` (`local` or `space:<slug>`); its links after. A bad name is
    // refused in words.
    pub async fn github_link_repos(
        &self,
        section: String,
        repos: Vec<String>,
    ) -> Result<Vec<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_link_repos(section, repos).await?) }).await
    }

    // Unlinks `repo` from `section`; its links after.
    pub async fn github_unlink_repo(
        &self,
        section: String,
        repo: String,
    ) -> Result<Vec<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_unlink_repo(section, repo).await?) }).await
    }

    // The lock of each mirrored repository, then of each of `repos` not among them.
    pub async fn github_lock_state(
        &self,
        repos: Vec<String>,
    ) -> Result<Vec<RepoLockState>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_lock_state(repos).await?) }).await
    }

    // Editable for 30 minutes, or until CortexMD closes.
    pub async fn github_unlock(&self, repo: String) -> Result<RepoLockState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_unlock(repo).await?) }).await
    }

    // Read-only again now.
    pub async fn github_lock(&self, repo: String) -> Result<RepoLockState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_lock(repo).await?) }).await
    }

    // Settings' "Always editable" switch.
    pub async fn github_set_always_editable(
        &self,
        repo: String,
        always: bool,
    ) -> Result<RepoLockState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_set_always_editable(repo, always).await?) }).await
    }

    pub async fn github_available_repos(&self) -> Result<RepoChoices, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_available_repos().await?) }).await
    }

    pub async fn github_status(&self) -> Result<GitHubStatus, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_status().await?) }).await
    }

    // Sends queued edits and refreshes now; the status after.
    pub async fn github_refresh(&self) -> Result<GitHubStatus, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_refresh().await?) }).await
    }

    // The projects linked to any of `repos`, each once; none for no repositories.
    pub async fn github_projects(
        &self,
        repos: Vec<String>,
    ) -> Result<Vec<IssueProject>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_projects(repos).await?) }).await
    }

    // The issues of `repos`; `state` open, closed or all; `label` None for any.
    pub async fn github_issues(
        &self,
        repos: Vec<String>,
        state: String,
        label: Option<String>,
    ) -> Result<Vec<IssueSummary>, BridgeError> {
        let app = Arc::clone(&self.app);
        let state = typed(json!(state)).map_err(|_| invalid("Show open, closed or all issues."))?;
        on_runtime(async move { typed(app.github_issues(repos, state, label).await?) }).await
    }

    // One repository's labels, by name.
    pub async fn github_labels(&self, repo: String) -> Result<Vec<IssueLabel>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_labels(repo).await?) }).await
    }

    // The logins assigned on one repository's issues, by name.
    pub async fn github_assignees(&self, repo: String) -> Result<Vec<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_assignees(repo).await?) }).await
    }

    // A project's items by Status, or with no project the open issues of `repos` by label.
    pub async fn github_board(
        &self,
        repos: Vec<String>,
        project: Option<String>,
    ) -> Result<IssueBoard, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_board(repos, project).await?) }).await
    }

    pub async fn github_issue(&self, issue: String) -> Result<IssueDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(detail(typed(app.github_issue(issue).await?)?)) }).await
    }

    // Task to Issue and New issue: queued until GitHub numbers it.
    pub async fn github_create_issue(
        &self,
        repo: String,
        title: String,
        body: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_create_issue(repo, title, body).await?) }).await
    }

    // Queues `edit` over the issue as read at `base_updated_at`; refused as stale when the
    // mirror has a newer one.
    pub async fn github_edit_issue(
        &self,
        issue: String,
        edit: IssueEdit,
        base_updated_at: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        let edit = typed(json!({
            "title": edit.title,
            "state": edit.state,
            "labels": edit.labels,
            "assignees": edit.assignees,
        }))
        .map_err(|_| invalid("An issue is open or closed."))?;
        on_runtime(async move { typed(app.github_edit_issue(issue, edit, base_updated_at).await?) })
            .await
    }

    pub async fn github_comment(
        &self,
        issue: String,
        body: String,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_comment(issue, body).await?) }).await
    }

    // Moves the issue to `status` on the project's board; None clears it.
    pub async fn github_set_status(
        &self,
        issue: String,
        project: String,
        status: Option<String>,
    ) -> Result<QueuedWrite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_set_status(issue, project, status).await?) }).await
    }

    // Settles a conflicted edit: `mine` sends it again over GitHub's values, else it's dropped.
    pub async fn github_resolve(&self, op_id: String, mine: bool) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let keep = if mine { Keep::Mine } else { Keep::Theirs };
        on_runtime(async move { Ok(app.github_resolve(op_id, keep).await?) }).await
    }

    // Issue to Note: a page titled as the issue, linking back to it, where New page puts one.
    pub async fn github_issue_note(&self, issue: String) -> Result<LinkedNote, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_issue_note(issue).await?) }).await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn field_values_read_as_words() {
        assert_eq!(field_text(&Value::Null), "none");
        assert_eq!(field_text(&json!("")), "none");
        assert_eq!(field_text(&json!([])), "none");
        assert_eq!(field_text(&json!(["bug", "ui"])), "bug, ui");
        assert_eq!(field_text(&json!("closed")), "closed");
        assert_eq!(
            field_text(&json!({ "type": "option", "value": "Done" })),
            "Done"
        );
    }

    #[test]
    fn a_conflicted_edit_names_each_field_with_both_sides() {
        let op: RawOp = serde_json::from_value(json!({
            "op_id": "op-1",
            "payload": { "kind": "edit_issue", "fields": [] },
            "status": "conflict",
            "error": null,
            "conflicts": [
                { "field": "issue_type", "base": "Bug", "mine": "Task", "theirs": null },
            ],
        }))
        .unwrap();
        let shown = change(op);
        assert_eq!(shown.kind, "edit_issue");
        assert_eq!(shown.status, "conflict");
        assert_eq!(shown.conflicts[0].field, "issue type");
        assert_eq!(shown.conflicts[0].mine, "Task");
        assert_eq!(shown.conflicts[0].theirs, "none");
    }

    #[test]
    fn a_change_keeps_the_text_that_was_written() {
        let text = |payload: Value| written_text(&payload);
        assert_eq!(
            text(json!({ "kind": "comment", "body": "On it." })).as_deref(),
            Some("On it.")
        );
        assert_eq!(
            text(json!({ "kind": "create_issue", "draft": { "title": "Plan", "body": "Steps" } }))
                .as_deref(),
            Some("Plan\n\nSteps")
        );
        assert_eq!(
            text(json!({ "kind": "create_issue", "draft": { "title": "Plan", "body": "" } }))
                .as_deref(),
            Some("Plan")
        );
        let edit = json!({ "kind": "edit_issue", "fields": [
            { "field": "state", "base": "open", "value": "closed" },
            { "field": "title", "base": "Old", "value": "New" },
        ] });
        assert_eq!(text(edit).as_deref(), Some("New"));
        assert_eq!(text(json!({ "kind": "set_field" })), None);
    }

    // The code a call failed with; panics when it went through.
    pub(crate) fn code<T>(result: Result<T, BridgeError>) -> String {
        match result {
            Ok(_) => panic!("the call went through"),
            Err(error) => error.code,
        }
    }

    // The mirror lives in the open vault's cache and opens just after launch; waits for it,
    // up to 2 s.
    pub(crate) fn with_vault(dir: &std::path::Path) -> CortexApp {
        std::fs::create_dir(dir.join("CortexMD")).unwrap();
        let app = started(dir);
        for _ in 0..200 {
            let read = runtime().block_on(app.github_issues(
                vec!["octo/notes".to_owned()],
                "all".to_owned(),
                None,
            ));
            if read.is_ok() {
                return app;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the GitHub mirror didn't open");
    }

    #[test]
    fn without_a_token_the_settings_say_so_and_nothing_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let (settings, refused, repos, issues, bad_state) = runtime().block_on(async {
            let settings = app.github_settings().await.unwrap();
            let refused = app
                .github_set_token("not a token".to_owned())
                .await
                .err()
                .unwrap();
            let repos = app
                .github_link_repos("local".to_owned(), vec!["octo/notes".to_owned()])
                .await
                .unwrap();
            let issues = app
                .github_issues(vec!["octo/notes".to_owned()], "open".to_owned(), None)
                .await
                .unwrap();
            let bad_state = app
                .github_issues(vec!["octo/notes".to_owned()], "maybe".to_owned(), None)
                .await
                .err()
                .unwrap();
            (settings, refused, repos, issues, bad_state)
        });
        assert_eq!(settings.token, "none");
        assert!(settings.repos.is_empty());
        assert!(
            refused
                .message
                .starts_with("That doesn’t look like a GitHub token.")
        );
        assert_eq!(repos, ["octo/notes"]);
        assert!(issues.is_empty());
        assert_eq!(bad_state.code, "PATH_INVALID");
    }

    #[test]
    fn local_links_set_the_mirror_and_space_links_go_to_the_space() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let local = || "local".to_owned();
        let notes = || "octo/notes".to_owned();
        runtime().block_on(async {
            let linked = app
                .github_link_repos(local(), vec![notes(), "octo/api".to_owned()])
                .await
                .unwrap();
            assert_eq!(linked, ["octo/notes", "octo/api"]);
            let settings = app.github_settings().await.unwrap();
            assert_eq!(settings.local_repos, linked);
            assert_eq!(settings.repos, linked);

            let left = app.github_unlink_repo(local(), notes()).await.unwrap();
            assert_eq!(left, ["octo/api"]);
            assert_eq!(app.github_settings().await.unwrap().repos, left);

            let bad = app.github_link_repos(local(), vec!["octo notes".to_owned()]);
            assert_eq!(bad.await.err().unwrap().code, "PATH_INVALID");
            let elsewhere = app.github_link_repos("notes".to_owned(), vec![notes()]);
            assert_eq!(elsewhere.await.err().unwrap().code, "PATH_INVALID");
            let space = app.github_unlink_repo("space:".to_owned(), notes());
            assert_eq!(space.await.err().unwrap().code, "PATH_INVALID");
            // A space's links are the server's; with no server, no space is here to link to.
            let space = app.github_link_repos("space:team".to_owned(), vec![notes()]);
            let refused = space.await.err().unwrap();
            assert_eq!(refused.code, "NOT_FOUND");
            assert_eq!(refused.message, "That space isn’t on this device anymore.");
            let space = app.github_unlink_repo("space:team".to_owned(), notes());
            assert_eq!(space.await.err().unwrap().code, "NOT_FOUND");
            assert_eq!(
                app.github_settings().await.unwrap().local_repos,
                ["octo/api"]
            );

            let agents = app.github_set_agent_repos(vec![notes()]).await.unwrap();
            assert_eq!(agents.agent_repos, ["octo/notes"]);
            assert_eq!(agents.local_repos, ["octo/api"]);

            assert!(
                app.github_issues(Vec::new(), "all".to_owned(), None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(app.github_projects(Vec::new()).await.unwrap().is_empty());
            assert!(
                app.github_board(Vec::new(), None)
                    .await
                    .unwrap()
                    .columns
                    .is_empty()
            );
        });
    }

    #[test]
    fn labels_and_assignees_are_read_per_repository_and_a_bad_name_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        runtime().block_on(async {
            assert!(
                app.github_labels("octo/notes".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                app.github_assignees("octo/notes".to_owned())
                    .await
                    .unwrap()
                    .is_empty()
            );
            let bad = app.github_labels("octo notes".to_owned()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
            let bad = app.github_assignees(String::new()).await;
            assert_eq!(bad.err().unwrap().code, "PATH_INVALID");
        });
    }

    #[test]
    fn a_new_issue_is_queued_under_a_local_name_and_listed_pending() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let (queued, listed, shown) = runtime().block_on(async {
            app.github_link_repos("local".to_owned(), vec!["octo/notes".to_owned()])
                .await
                .unwrap();
            app.github_set_always_editable("octo/notes".to_owned(), true)
                .await
                .unwrap();
            let queued = app
                .github_create_issue("octo/notes".to_owned(), "Ship it".to_owned(), String::new())
                .await
                .unwrap();
            let listed = app
                .github_issues(vec!["octo/notes".to_owned()], "all".to_owned(), None)
                .await
                .unwrap();
            let shown = app.github_issue(queued.target.clone()).await.unwrap();
            (queued, listed, shown)
        });
        assert!(queued.target.starts_with("octo/notes#local-"));
        assert_eq!(queued.status, "pending");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Ship it");
        assert!(listed[0].pending);
        assert_eq!(shown.changes.len(), 1);
        assert_eq!(shown.changes[0].kind, "create_issue");
    }

    #[test]
    fn linked_repositories_start_read_only_without_a_login_and_switch_one_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let notes = || "octo/notes".to_owned();
        runtime().block_on(async {
            app.github_link_repos("local".to_owned(), vec![notes(), "octo/api".to_owned()])
                .await
                .unwrap();
            let states = app
                .github_lock_state(vec!["team/site".to_owned()])
                .await
                .unwrap();
            let shown: Vec<(&str, bool, &str)> = states
                .iter()
                .map(|state| (state.repo.as_str(), state.editable, state.reason.as_str()))
                .collect();
            assert_eq!(
                shown,
                [
                    ("octo/notes", false, "locked"),
                    ("octo/api", false, "locked"),
                    ("team/site", false, "locked"),
                ]
            );
            let refused = app
                .github_create_issue(notes(), "Ship it".to_owned(), String::new())
                .await
                .err()
                .unwrap();
            assert_eq!(refused.code, "READ_ONLY");
            assert_eq!(
                refused.message,
                "octo/notes is read-only. Unlock it to make changes."
            );

            let always = app.github_set_always_editable(notes(), true).await.unwrap();
            assert_eq!(
                (always.editable, always.reason.as_str()),
                (true, "alwaysEditable")
            );
            let unlocked = app.github_unlock("octo/api".to_owned()).await.unwrap();
            assert_eq!(unlocked.reason, "unlocked");
            let locked = app.github_lock("octo/api".to_owned()).await.unwrap();
            assert_eq!((locked.editable, locked.unlocked_until), (false, None));
            let off = app
                .github_set_always_editable(notes(), false)
                .await
                .unwrap();
            assert!(!off.editable);
            assert_eq!(
                code(app.github_unlock("octo api".to_owned()).await),
                "PATH_INVALID"
            );
        });
    }
}
