// A repository's code live on GitHub with the everyday token (github-web plan, Code):
// commits, the file tree, one file, releases and tags, read-only, and branch create and
// delete. Never mirrored, so offline they fail.

use github_sync::{
    BranchDelete, CodeTree, CommitDetail, CommitPage, FileContent, ReleaseInfo, TagInfo,
};
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::github_commands::parse_repo;
use crate::github_live::{BranchInfo, CREATE_BRANCH, DELETE_BRANCH, LiveFailure};
use crate::github_live_pulls::check_branch;

fn invalid(words: &str) -> CommandError {
    CommandError::new(ErrorCode::PathInvalid, words)
}

// A branch name or sha to read at.
fn check_ref(text: &str) -> CommandResult<()> {
    match text.trim().is_empty() {
        true => Err(invalid("Choose a branch.")),
        false => Ok(()),
    }
}

impl App {
    // `branch` a branch name or sha; `page` from 1, 30 a page.
    pub async fn github_commits(
        &self,
        repo: String,
        branch: String,
        page: i64,
    ) -> CommandResult<CommitPage> {
        let repo = parse_repo(&repo)?;
        check_ref(&branch)?;
        let page = u64::try_from(page)
            .ok()
            .filter(|page| *page > 0)
            .ok_or_else(|| invalid("Pages count from 1."))?;
        self.on_github(move |github, _| {
            github
                .commits(&repo, &branch, page)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    pub async fn github_commit(&self, repo: String, sha: String) -> CommandResult<CommitDetail> {
        let repo = parse_repo(&repo)?;
        check_ref(&sha)?;
        self.on_github(move |github, _| {
            github.commit(&repo, &sha).map_err(LiveFailure::read(&repo))
        })
        .await
    }

    // `path` None for the whole tree, else one folder's children.
    pub async fn github_tree(
        &self,
        repo: String,
        branch: String,
        path: Option<String>,
    ) -> CommandResult<CodeTree> {
        let repo = parse_repo(&repo)?;
        check_ref(&branch)?;
        self.on_github(move |github, _| {
            github
                .tree(&repo, &branch, path.as_deref())
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    pub async fn github_file(
        &self,
        repo: String,
        branch: String,
        path: String,
    ) -> CommandResult<FileContent> {
        let repo = parse_repo(&repo)?;
        check_ref(&branch)?;
        if path.trim_matches('/').is_empty() {
            return Err(invalid("Choose a file."));
        }
        self.on_github(move |github, _| {
            github
                .file(&repo, &branch, &path)
                .map_err(LiveFailure::read(&repo))
        })
        .await
    }

    pub async fn github_releases(&self, repo: String) -> CommandResult<Vec<ReleaseInfo>> {
        let repo = parse_repo(&repo)?;
        self.on_github(move |github, _| github.releases(&repo).map_err(LiveFailure::read(&repo)))
            .await
    }

    pub async fn github_tags(&self, repo: String) -> CommandResult<Vec<TagInfo>> {
        let repo = parse_repo(&repo)?;
        self.on_github(move |github, _| github.tags(&repo).map_err(LiveFailure::read(&repo)))
            .await
    }

    // `from` a branch name or a full sha, as Restore passes; the new branch as listed.
    pub async fn github_create_branch(
        &self,
        repo: String,
        name: String,
        from: String,
    ) -> CommandResult<BranchInfo> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        check_branch(&name, false)?;
        check_ref(&from)?;
        self.on_github(move |github, _| {
            let made = github
                .create_branch(&repo, &name, &from)
                .map_err(LiveFailure::write(&repo, CREATE_BRANCH))?;
            Ok(BranchInfo {
                repo: repo.to_string(),
                name: made.name,
                sha: made.sha,
                committed_at: made.committed_at,
                protected: made.protected,
                is_default: false,
                ahead: None,
                behind: None,
            })
        })
        .await
    }

    // The sha the branch pointed at, for Restore. The default and protected branches stay.
    pub async fn github_delete_branch(&self, repo: String, name: String) -> CommandResult<String> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        check_branch(&name, false)?;
        self.on_github(move |github, _| {
            match github
                .delete_branch(&repo, &name)
                .map_err(LiveFailure::write(&repo, DELETE_BRANCH))?
            {
                BranchDelete::Deleted { sha } => Ok(sha),
                BranchDelete::IsDefault => Err(LiveFailure::Declined(
                    "The default branch can’t be deleted.".to_owned(),
                )),
                BranchDelete::IsProtected => Err(LiveFailure::Declined(format!(
                    "“{name}” is protected, so it can’t be deleted."
                ))),
            }
        })
        .await
    }
}
