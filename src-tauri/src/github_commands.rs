use app_core::github::{GitHubInfo, GitHubStatus};
use app_core::github_commands::*;
use app_core::github_sync::{Board, IssueBrief, IssueDetail, IssueSummary, Keep, Project, Queued};
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn github_info(state: State<'_, App>) -> CommandResult<GitHubInfo> {
    state.github_info().await
}

#[tauri::command]
pub async fn github_set_token(state: State<'_, App>, token: String) -> CommandResult<GitHubInfo> {
    state.github_set_token(token).await
}

#[tauri::command]
pub async fn github_remove_token(state: State<'_, App>) -> CommandResult<GitHubInfo> {
    state.github_remove_token().await
}

#[tauri::command]
pub async fn github_set_repos(
    state: State<'_, App>,
    repos: Vec<String>,
    agents: bool,
) -> CommandResult<GitHubInfo> {
    state.github_set_repos(repos, agents).await
}

#[tauri::command]
pub async fn github_available_repos(state: State<'_, App>) -> CommandResult<RepoChoices> {
    state.github_available_repos().await
}

#[tauri::command]
pub async fn github_status(state: State<'_, App>) -> CommandResult<GitHubStatus> {
    state.github_status().await
}

#[tauri::command]
pub async fn github_refresh(state: State<'_, App>) -> CommandResult<GitHubStatus> {
    state.github_refresh().await
}

#[tauri::command]
pub async fn github_projects(state: State<'_, App>, repo: String) -> CommandResult<Vec<Project>> {
    state.github_projects(repo).await
}

#[tauri::command]
pub async fn github_issues(
    state: State<'_, App>,
    repo: String,
    status: StateChoice,
    label: Option<String>,
) -> CommandResult<Vec<IssueSummary>> {
    state.github_issues(repo, status, label).await
}

#[tauri::command]
pub async fn github_board(
    state: State<'_, App>,
    repo: String,
    project: Option<String>,
) -> CommandResult<Board> {
    state.github_board(repo, project).await
}

#[tauri::command]
pub async fn github_issue(state: State<'_, App>, issue: String) -> CommandResult<IssueDetail> {
    state.github_issue(issue).await
}

#[tauri::command]
pub async fn github_briefs(
    state: State<'_, App>,
    issues: Vec<String>,
) -> CommandResult<Vec<Option<IssueBrief>>> {
    state.github_briefs(issues).await
}

#[tauri::command]
pub async fn github_create_issue(
    state: State<'_, App>,
    repo: String,
    title: String,
    body: String,
) -> CommandResult<Queued> {
    state.github_create_issue(repo, title, body).await
}

#[tauri::command]
pub async fn github_edit_issue(
    state: State<'_, App>,
    issue: String,
    edit: EditInput,
    base_updated_at: String,
) -> CommandResult<Queued> {
    state.github_edit_issue(issue, edit, base_updated_at).await
}

#[tauri::command]
pub async fn github_comment(
    state: State<'_, App>,
    issue: String,
    body: String,
) -> CommandResult<Queued> {
    state.github_comment(issue, body).await
}

#[tauri::command]
pub async fn github_set_status(
    state: State<'_, App>,
    issue: String,
    project: String,
    status: Option<String>,
) -> CommandResult<Queued> {
    state.github_set_status(issue, project, status).await
}

#[tauri::command]
pub async fn github_resolve(state: State<'_, App>, op_id: String, keep: Keep) -> CommandResult<()> {
    state.github_resolve(op_id, keep).await
}

#[tauri::command]
pub async fn github_issue_note(state: State<'_, App>, issue: String) -> CommandResult<LinkedNote> {
    state.github_issue_note(issue).await
}
