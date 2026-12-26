// Settings → GitHub, the Issues view, issue chips, the issue detail and pull requests, over
// the app's mirror. Reads and writes reach only the mirror; queued writes go to GitHub on
// the next round.

use github_sync::{
    AvailableRepo, Board, BoardScope, Error, FieldValue, IssueBrief, IssueDetail, IssueDraft,
    IssueEdit, IssueRef, IssueState, IssueSummary, Keep, Label, Mirror, Origin, Project,
    PullDetail, PullState, PullSummary, Queued, RepoName, StateFilter,
};
use serde::{Deserialize, Serialize};
use vault_core::{ErrorCode, NoteDraft, YamlMapping};

use crate::App;
use crate::commands::{CommandError, CommandResult, human, page_title};
use crate::github::{GitHubInfo, GitHubStatus, NoMirror, Problem};
use crate::github_locks::RepoLock;
use crate::github_settings::parse_repos;
use crate::invalid::invalid;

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

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullChoice {
    Open,
    Closed,
    Merged,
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

// Settings' picker: the repositories the token reaches, or the problem that kept them back.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoChoices {
    repos: Vec<AvailableRepo>,
    more: bool,
    problem: Option<Problem>,
}

async fn read<T: Send + 'static>(
    state: &App,
    work: impl FnOnce(&mut Mirror) -> github_sync::Result<T> + Send + 'static,
) -> CommandResult<T> {
    let ran = state.github.handle().run(work).await;
    ran.map_err(no_mirror)?.map_err(command_error)
}

// A queued write, after which views and chips read the mirror again.
async fn write<T: Send + 'static>(
    state: &App,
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

// `typed` as repository names, each once; the first bad one is refused, named.
fn typed_repos(typed: &[String]) -> CommandResult<Vec<RepoName>> {
    parse_repos(typed).map_err(|bad| {
        let message = format!("“{bad}” isn’t a repository. Write it as owner/name.");
        CommandError::new(ErrorCode::PathInvalid, message)
    })
}

fn names(repos: &[RepoName]) -> Vec<String> {
    repos.iter().map(ToString::to_string).collect()
}

// Where a sidebar section's links live: on this device for Local, else on the server.
enum Section<'a> {
    Local,
    Space(&'a str),
}

// `local` or `space:<slug>`, as the sidebar names its sections.
fn parse_section(section: &str) -> CommandResult<Section<'_>> {
    match section.split_once(':') {
        None if section == "local" => Ok(Section::Local),
        Some(("space", slug)) if !slug.is_empty() => Ok(Section::Space(slug)),
        _ => Err(CommandError::new(
            ErrorCode::PathInvalid,
            "That isn’t a sidebar section.",
        )),
    }
}

fn parse_issue(text: &str) -> CommandResult<IssueRef> {
    parse_ref(text, "That isn’t an issue. Write it as owner/name#number.")
}

pub(crate) fn parse_pull(text: &str) -> CommandResult<IssueRef> {
    parse_ref(
        text,
        "That isn’t a pull request. Write it as owner/name#number.",
    )
}

// `owner/name#number`, or `refusal` in the window's words.
fn parse_ref(text: &str, refusal: &str) -> CommandResult<IssueRef> {
    IssueRef::parse(text.trim()).ok_or_else(|| invalid(refusal))
}

impl App {
    pub async fn github_info(&self) -> CommandResult<GitHubInfo> {
        Ok(self.github.info())
    }

    // Never echoed back: Settings hears only whether a token is kept. The admin token is refused,
    // so a leaked work token is never also an admin token (docs/04 §2).
    pub async fn github_set_token(&self, token: String) -> CommandResult<GitHubInfo> {
        if self.github_admin.holds_token(token.trim()) {
            return Err(CommandError::new(ErrorCode::PathInvalid, ADMIN_AS_WORK));
        }
        self.github
            .set_token(&token)
            .await
            .map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
    }

    pub async fn github_remove_token(&self) -> CommandResult<GitHubInfo> {
        self.github
            .remove_token()
            .await
            .map_err(CommandError::internal)
    }

    // The repositories agents may write to.
    pub async fn github_set_agent_repos(&self, repos: Vec<String>) -> CommandResult<GitHubInfo> {
        let repos = typed_repos(&repos)?;
        self.github
            .set_agent_repos(repos)
            .map_err(CommandError::internal)
    }

    // Links `repos` to a sidebar section (`local` or `space:<slug>`); its links after.
    pub async fn github_link_repos(
        &self,
        section: String,
        repos: Vec<String>,
    ) -> CommandResult<Vec<String>> {
        let repos = typed_repos(&repos)?;
        let linked = match parse_section(&section)? {
            Section::Local => self
                .github
                .link_local(repos)
                .map_err(CommandError::internal)?,
            Section::Space(slug) => {
                return self.space_link_repos(slug.to_owned(), names(&repos)).await;
            }
        };
        Ok(names(&linked))
    }

    // Unlinks `repo` from a sidebar section; its links after.
    pub async fn github_unlink_repo(
        &self,
        section: String,
        repo: String,
    ) -> CommandResult<Vec<String>> {
        let repo = parse_repo(&repo)?;
        let linked = match parse_section(&section)? {
            Section::Local => self
                .github
                .unlink_local(&repo)
                .map_err(CommandError::internal)?,
            Section::Space(slug) => {
                return self
                    .space_unlink_repo(slug.to_owned(), repo.to_string())
                    .await;
            }
        };
        Ok(names(&linked))
    }

    // Refuses a human write to a read-only repository, before it is queued or sent.
    pub(crate) fn editable(&self, repo: &RepoName) -> CommandResult<()> {
        self.github
            .check_editable(repo)
            .map_err(|locked| CommandError::new(ErrorCode::ReadOnly, locked.to_string()))
    }

    // The lock of each mirrored repository, then of each of `repos` not among them.
    pub async fn github_lock_state(&self, repos: Vec<String>) -> CommandResult<Vec<RepoLock>> {
        let repos = typed_repos(&repos)?;
        Ok(self.github.lock_states(&repos))
    }

    // Editable for 30 minutes, or until the app closes.
    pub async fn github_unlock(&self, repo: String) -> CommandResult<RepoLock> {
        Ok(self.github.unlock_repo(&parse_repo(&repo)?))
    }

    // Read-only again now.
    pub async fn github_lock(&self, repo: String) -> CommandResult<RepoLock> {
        Ok(self.github.relock_repo(&parse_repo(&repo)?))
    }

    pub async fn github_set_always_editable(
        &self,
        repo: String,
        on: bool,
    ) -> CommandResult<RepoLock> {
        let repo = parse_repo(&repo)?;
        self.github
            .set_always_editable(&repo, on)
            .map_err(CommandError::internal)
    }

    pub async fn github_available_repos(&self) -> CommandResult<RepoChoices> {
        Ok(match self.github.available_repos().await {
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

    pub async fn github_status(&self) -> CommandResult<GitHubStatus> {
        Ok(self.github.status())
    }

    // Refresh now: replays queued edits and refreshes, then resolves to the status after.
    pub async fn github_refresh(&self) -> CommandResult<GitHubStatus> {
        Ok(self.github.refresh_now().await)
    }

    // The projects linked to any of `repos`, each once.
    pub async fn github_projects(&self, repos: Vec<String>) -> CommandResult<Vec<Project>> {
        let repos = typed_repos(&repos)?;
        read(self, move |mirror| mirror.projects(&repos)).await
    }

    pub async fn github_issues(
        &self,
        repos: Vec<String>,
        status: StateChoice,
        label: Option<String>,
    ) -> CommandResult<Vec<IssueSummary>> {
        let repos = typed_repos(&repos)?;
        let filter = match status {
            StateChoice::Open => StateFilter::Open,
            StateChoice::Closed => StateFilter::Closed,
            StateChoice::All => StateFilter::All,
        };
        let label = label.filter(|label| !label.trim().is_empty());
        read(self, move |mirror| {
            mirror.list_issues(&repos, filter, label.as_deref(), LIST_LIMIT)
        })
        .await
    }

    // One repository's labels, for the issue screen's label picker.
    pub async fn github_labels(&self, repo: String) -> CommandResult<Vec<Label>> {
        let repo = parse_repo(&repo)?;
        read(self, move |mirror| mirror.labels(&repo)).await
    }

    // The logins already assigned on one repository's issues, for the assignee picker.
    pub async fn github_assignees(&self, repo: String) -> CommandResult<Vec<String>> {
        let repo = parse_repo(&repo)?;
        read(self, move |mirror| mirror.assignee_logins(&repo)).await
    }

    // A project's items by Status, or with no project the repositories' open issues by label.
    // No repositories, no columns.
    pub async fn github_board(
        &self,
        repos: Vec<String>,
        project: Option<String>,
    ) -> CommandResult<Board> {
        let repos = typed_repos(&repos)?;
        read(self, move |mirror| match &project {
            Some(project) if !repos.is_empty() => mirror.board(BoardScope::Project(project)),
            _ => mirror.board(BoardScope::Repos(&repos)),
        })
        .await
    }

    pub async fn github_issue(&self, issue: String) -> CommandResult<IssueDetail> {
        let issue = parse_issue(&issue)?;
        read(self, move |mirror| mirror.issue(&issue)).await
    }

    // What each `[[gh:…]]` chip shows, in the order asked; null for one not mirrored or not an
    // issue reference.
    pub async fn github_briefs(
        &self,
        issues: Vec<String>,
    ) -> CommandResult<Vec<Option<IssueBrief>>> {
        read(self, move |mirror| {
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
    pub async fn github_create_issue(
        &self,
        repo: String,
        title: String,
        body: String,
    ) -> CommandResult<Queued> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        let draft = IssueDraft {
            title: title.trim().to_owned(),
            body,
            ..Default::default()
        };
        write(self, move |mirror| {
            mirror.create_issue(&repo, &draft, Origin::Human)
        })
        .await
    }

    // `base_updated_at`: when the detail read the issue, so an edit over a newer one is refused.
    pub async fn github_edit_issue(
        &self,
        issue: String,
        edit: EditInput,
        base_updated_at: String,
    ) -> CommandResult<Queued> {
        let issue = parse_issue(&issue)?;
        self.editable(&issue.repo)?;
        let edit = IssueEdit {
            title: edit.title.map(|title| title.trim().to_owned()),
            state: edit.state,
            labels: edit.labels,
            assignees: edit.assignees,
            ..Default::default()
        };
        write(self, move |mirror| {
            mirror.edit_issue(&issue, &edit, Some(&base_updated_at), Origin::Human)
        })
        .await
    }

    pub async fn github_comment(&self, issue: String, body: String) -> CommandResult<Queued> {
        let issue = parse_issue(&issue)?;
        self.editable(&issue.repo)?;
        write(self, move |mirror| {
            mirror.comment(&issue, &body, Origin::Human)
        })
        .await
    }

    // Moves the issue to `status` on the project's board; null clears it.
    pub async fn github_set_status(
        &self,
        issue: String,
        project: String,
        status: Option<String>,
    ) -> CommandResult<Queued> {
        let issue = parse_issue(&issue)?;
        self.editable(&issue.repo)?;
        let value = status
            .filter(|status| !status.is_empty())
            .map_or(FieldValue::Clear, FieldValue::Option);
        write(self, move |mirror| {
            if !mirror.capabilities()?.status_moves {
                return Err(Error::Invalid(
                    "this token can’t move project items; give it the project scope".to_owned(),
                ));
            }
            mirror.set_field(&issue, &project, STATUS_FIELD, value, Origin::Human)
        })
        .await
    }

    // The pull requests of `repos`, newest updated first. No repositories, none.
    pub async fn github_pulls(
        &self,
        repos: Vec<String>,
        state: PullChoice,
    ) -> CommandResult<Vec<PullSummary>> {
        let repos = typed_repos(&repos)?;
        let state = match state {
            PullChoice::Open => Some(PullState::Open),
            PullChoice::Closed => Some(PullState::Closed),
            PullChoice::Merged => Some(PullState::Merged),
            PullChoice::All => None,
        };
        read(self, move |mirror| mirror.pulls(&repos, state)).await
    }

    pub async fn github_pull(&self, pull: String) -> CommandResult<PullDetail> {
        let pull = parse_pull(&pull)?;
        read(self, move |mirror| mirror.pull(&pull)).await
    }

    // Queued; shown pending on the pull request until the next round sends it.
    pub async fn github_comment_on_pull(
        &self,
        pull: String,
        body: String,
    ) -> CommandResult<Queued> {
        let pull = parse_pull(&pull)?;
        self.editable(&pull.repo)?;
        write(self, move |mirror| {
            mirror.comment_on_pull(&pull, &body, Origin::Human)
        })
        .await
    }

    // Settles a conflicted edit: `mine` queues it again over GitHub's values, `theirs` drops it.
    // Open on a read-only repository too, as it only settles an edit queued while editable.
    pub async fn github_resolve(&self, op_id: String, keep: Keep) -> CommandResult<()> {
        write(self, move |mirror| mirror.resolve(&op_id, keep)).await
    }

    // Issue to Note: a page titled as the issue, linking back to it, where new pages go.
    pub async fn github_issue_note(&self, issue: String) -> CommandResult<LinkedNote> {
        let issue = parse_issue(&issue)?;
        let asked = issue.clone();
        let brief = read(self, move |mirror| mirror.brief(&asked)).await?;
        let title = page_title(&brief.map_or_else(|| issue.to_string(), |brief| brief.title));
        let draft = NoteDraft {
            title: title.clone(),
            note_type: None,
            body: format!("[[gh:{issue}]]\n"),
            tags: Vec::new(),
            properties: YamlMapping::new(),
        };
        let side = self.sides.creating_side().await;
        let (path, _) = self
            .sides
            .get(&side)
            .run(move |vault| vault.create_titled_note("", &draft, &human()))
            .await??;
        Ok(LinkedNote {
            path: side.qualify(path.as_str()),
            title,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ref_that_cant_be_read_is_refused_as_what_was_asked_for() {
        let words = |refused: CommandResult<IssueRef>| {
            serde_json::to_value(refused.unwrap_err()).unwrap()["message"].clone()
        };
        assert_eq!(
            words(parse_issue("o/r")),
            "That isn’t an issue. Write it as owner/name#number."
        );
        assert_eq!(
            words(parse_pull("o/r")),
            "That isn’t a pull request. Write it as owner/name#number."
        );
        assert_eq!(parse_pull(" o/r#1 ").unwrap().to_string(), "o/r#1");
    }
}
