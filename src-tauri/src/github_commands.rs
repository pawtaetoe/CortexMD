// Settings → GitHub, the Issues view, issue chips and the issue detail (docs/04 §2–§4), over
// the app's mirror. Reads and writes reach only the mirror; queued writes go to GitHub on
// the next round.

use github_sync::{
    AvailableRepo, Board, BoardScope, Error, FieldValue, IssueBrief, IssueDetail, IssueDraft,
    IssueEdit, IssueRef, IssueState, IssueSummary, Keep, Mirror, Origin, Project, Queued, RepoName,
    StateFilter,
};
use serde::{Deserialize, Serialize};
use tauri::State;
use vault_core::{ErrorCode, NoteDraft, YamlMapping};

use crate::AppState;
use crate::commands::{CommandError, CommandResult, human, page_title};
use crate::github::{GitHubInfo, GitHubStatus, NoMirror, Problem};
use crate::github_settings::parse_repos;

// Most issues a list shows; rows are virtualized, so this is about the mirror's reads.
const LIST_LIMIT: usize = 1000;
// The project field a board's columns are.
const STATUS_FIELD: &str = "Status";
const ADMIN_AS_WORK: &str = "That’s the admin token. Use a separate token for issues and projects.";

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StateChoice {
    Open,
    Closed,
    All,
}

// The fields the issue detail edits; one left out stays as it is.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditInput {
    title: Option<String>,
    state: Option<IssueState>,
    labels: Option<Vec<String>>,
    assignees: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct LinkedNote {
    path: String,
    title: String,
}

#[tauri::command]
pub async fn github_info(state: State<'_, AppState>) -> CommandResult<GitHubInfo> {
    Ok(state.github.info())
}

// Never echoed back: Settings hears only whether a token is kept. The admin token is refused,
// so a leaked work token is never also an admin token (docs/04 §2).
#[tauri::command]
pub async fn github_set_token(
    state: State<'_, AppState>,
    token: String,
) -> CommandResult<GitHubInfo> {
    if state.github_admin.holds_token(token.trim()) {
        return Err(CommandError::new(ErrorCode::PathInvalid, ADMIN_AS_WORK));
    }
    state
        .github
        .set_token(&token)
        .await
        .map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
}

#[tauri::command]
pub async fn github_remove_token(state: State<'_, AppState>) -> CommandResult<GitHubInfo> {
    state
        .github
        .remove_token()
        .await
        .map_err(CommandError::internal)
}

// The repositories to mirror, or with `agents` the ones agents may write to.
#[tauri::command]
pub async fn github_set_repos(
    state: State<'_, AppState>,
    repos: Vec<String>,
    agents: bool,
) -> CommandResult<GitHubInfo> {
    let repos = parse_repos(&repos).map_err(|bad| {
        let message = format!("“{bad}” isn’t a repository. Write it as owner/name.");
        CommandError::new(ErrorCode::PathInvalid, message)
    })?;
    state
        .github
        .set_repos(repos, agents)
        .map_err(CommandError::internal)
}

// Settings' picker: the repositories the token reaches, or the problem that kept them back.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoChoices {
    repos: Vec<AvailableRepo>,
    more: bool,
    problem: Option<Problem>,
}

#[tauri::command]
pub async fn github_available_repos(state: State<'_, AppState>) -> CommandResult<RepoChoices> {
    Ok(match state.github.available_repos().await {
        Ok(found) => RepoChoices {
            repos: found.repos,
            more: found.more,
            problem: None,
        },
        Err(problem) => RepoChoices {
            repos: Vec::new(),
            more: false,
            problem: Some(problem),
        },
    })
}

#[tauri::command]
pub async fn github_status(state: State<'_, AppState>) -> CommandResult<GitHubStatus> {
    Ok(state.github.status())
}

// Refresh now: replays queued edits and refreshes, then resolves to the status after.
#[tauri::command]
pub async fn github_refresh(state: State<'_, AppState>) -> CommandResult<GitHubStatus> {
    Ok(state.github.refresh_now().await)
}

#[tauri::command]
pub async fn github_projects(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Project>> {
    let repo = parse_repo(&repo)?;
    read(&state, move |mirror| mirror.projects(&repo)).await
}

#[tauri::command]
pub async fn github_issues(
    state: State<'_, AppState>,
    repo: String,
    status: StateChoice,
    label: Option<String>,
) -> CommandResult<Vec<IssueSummary>> {
    let repo = parse_repo(&repo)?;
    let filter = match status {
        StateChoice::Open => StateFilter::Open,
        StateChoice::Closed => StateFilter::Closed,
        StateChoice::All => StateFilter::All,
    };
    let label = label.filter(|label| !label.trim().is_empty());
    read(&state, move |mirror| {
        mirror.list_issues(&repo, filter, label.as_deref(), LIST_LIMIT)
    })
    .await
}

// A project's items by Status, or with no project the repository's open issues by label.
#[tauri::command]
pub async fn github_board(
    state: State<'_, AppState>,
    repo: String,
    project: Option<String>,
) -> CommandResult<Board> {
    let repo = parse_repo(&repo)?;
    read(&state, move |mirror| match &project {
        Some(project) => mirror.board(BoardScope::Project(project)),
        None => mirror.board(BoardScope::Repo(&repo)),
    })
    .await
}

#[tauri::command]
pub async fn github_issue(state: State<'_, AppState>, issue: String) -> CommandResult<IssueDetail> {
    let issue = parse_issue(&issue)?;
    read(&state, move |mirror| mirror.issue(&issue)).await
}

// What each `[[gh:…]]` chip shows, in the order asked; null for one not mirrored or not an
// issue reference.
#[tauri::command]
pub async fn github_briefs(
    state: State<'_, AppState>,
    issues: Vec<String>,
) -> CommandResult<Vec<Option<IssueBrief>>> {
    read(&state, move |mirror| {
        issues
            .iter()
            .map(|text| match IssueRef::parse(text) {
                Some(issue) => mirror.brief(&issue),
                None => Ok(None),
            })
            .collect()
    })
    .await
}

// Task to Issue and new issues: queued, `owner/repo#local-<uuid>` until GitHub numbers it.
#[tauri::command]
pub async fn github_create_issue(
    state: State<'_, AppState>,
    repo: String,
    title: String,
    body: String,
) -> CommandResult<Queued> {
    let repo = parse_repo(&repo)?;
    let draft = IssueDraft {
        title: title.trim().to_owned(),
        body,
        ..Default::default()
    };
    write(&state, move |mirror| {
        mirror.create_issue(&repo, &draft, Origin::Human)
    })
    .await
}

// `base_updated_at`: when the detail read the issue, so an edit over a newer one is refused.
#[tauri::command]
pub async fn github_edit_issue(
    state: State<'_, AppState>,
    issue: String,
    edit: EditInput,
    base_updated_at: String,
) -> CommandResult<Queued> {
    let issue = parse_issue(&issue)?;
    let edit = IssueEdit {
        title: edit.title.map(|title| title.trim().to_owned()),
        state: edit.state,
        labels: edit.labels,
        assignees: edit.assignees,
        ..Default::default()
    };
    write(&state, move |mirror| {
        mirror.edit_issue(&issue, &edit, Some(&base_updated_at), Origin::Human)
    })
    .await
}

#[tauri::command]
pub async fn github_comment(
    state: State<'_, AppState>,
    issue: String,
    body: String,
) -> CommandResult<Queued> {
    let issue = parse_issue(&issue)?;
    write(&state, move |mirror| {
        mirror.comment(&issue, &body, Origin::Human)
    })
    .await
}

// Moves the issue to `status` on the project's board; null clears it.
#[tauri::command]
pub async fn github_set_status(
    state: State<'_, AppState>,
    issue: String,
    project: String,
    status: Option<String>,
) -> CommandResult<Queued> {
    let issue = parse_issue(&issue)?;
    let value = status
        .filter(|status| !status.is_empty())
        .map_or(FieldValue::Clear, FieldValue::Option);
    write(&state, move |mirror| {
        if !mirror.capabilities()?.status_moves {
            return Err(Error::Invalid(
                "this token can’t move project items; give it the project scope".to_owned(),
            ));
        }
        mirror.set_field(&issue, &project, STATUS_FIELD, value, Origin::Human)
    })
    .await
}

// Settles a conflicted edit: `mine` queues it again over GitHub's values, `theirs` drops it.
#[tauri::command]
pub async fn github_resolve(
    state: State<'_, AppState>,
    op_id: String,
    keep: Keep,
) -> CommandResult<()> {
    write(&state, move |mirror| mirror.resolve(&op_id, keep)).await
}

// Issue to Note: a page titled as the issue, linking back to it, where new pages go.
#[tauri::command]
pub async fn github_issue_note(
    state: State<'_, AppState>,
    issue: String,
) -> CommandResult<LinkedNote> {
    let issue = parse_issue(&issue)?;
    let asked = issue.clone();
    let brief = read(&state, move |mirror| mirror.brief(&asked)).await?;
    let title = page_title(&brief.map_or_else(|| issue.to_string(), |brief| brief.title));
    let draft = NoteDraft {
        title: title.clone(),
        note_type: None,
        body: format!("[[gh:{issue}]]\n"),
        tags: Vec::new(),
        properties: YamlMapping::new(),
    };
    let side = state.sides.creating_side().await;
    let (path, _) = state
        .sides
        .get(&side)
        .run(move |vault| vault.create_titled_note("", &draft, &human()))
        .await??;
    Ok(LinkedNote {
        path: side.qualify(path.as_str()),
        title,
    })
}

async fn read<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&mut Mirror) -> github_sync::Result<T> + Send + 'static,
) -> CommandResult<T> {
    let ran = state.github.handle().run(work).await;
    ran.map_err(no_mirror)?.map_err(command_error)
}

// A queued write, after which views and chips read the mirror again.
async fn write<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&mut Mirror) -> github_sync::Result<T> + Send + 'static,
) -> CommandResult<T> {
    let handle = state.github.handle();
    let done = handle.run(work).await.map_err(no_mirror)?;
    let done = done.map_err(command_error)?;
    handle.changed();
    Ok(done)
}

fn no_mirror(_: NoMirror) -> CommandError {
    CommandError::coded(ErrorCode::NoVault)
}

fn command_error(error: Error) -> CommandError {
    match error {
        Error::NotFound(_) => CommandError::new(
            ErrorCode::NotFound,
            "That isn’t in the GitHub mirror yet. Refresh, then try again.",
        ),
        Error::Invalid(why) => CommandError::new(ErrorCode::PathInvalid, sentence(&why)),
        Error::Stale { .. } => CommandError::new(
            ErrorCode::StaleRev,
            "This issue changed on GitHub since it was shown. Try again on the version now shown.",
        ),
        error => CommandError::internal(error),
    }
}

// github-sync's lower-case reasons as a sentence for the user.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), chars.as_str())
}

pub(crate) fn parse_repo(text: &str) -> CommandResult<RepoName> {
    RepoName::parse(text.trim()).ok_or_else(|| {
        CommandError::new(
            ErrorCode::PathInvalid,
            "That isn’t a repository. Write it as owner/name.",
        )
    })
}

fn parse_issue(text: &str) -> CommandResult<IssueRef> {
    IssueRef::parse(text.trim()).ok_or_else(|| {
        CommandError::new(
            ErrorCode::PathInvalid,
            "That isn’t an issue. Write it as owner/name#number.",
        )
    })
}
