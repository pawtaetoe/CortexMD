// Repository settings: description, topics, visibility, default branch, features, merge
// options and archiving (docs/04 §5). Deletion and transfer are left to github.com.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, PAGE_SIZE, REPO_SCOPE};
use crate::api::Method;
use crate::remote::decode;

// `internal` only exists in enterprise organisations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Visibility {
    Public,
    Private,
    Internal,
}

// `branches`: at most 100 names, for picking the default branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettings {
    pub description: Option<String>,
    pub topics: Vec<String>,
    pub visibility: Visibility,
    pub default_branch: String,
    pub branches: Vec<String>,
    pub has_issues: bool,
    pub has_wiki: bool,
    pub has_projects: bool,
    pub has_discussions: bool,
    pub allow_merge_commit: bool,
    pub allow_squash_merge: bool,
    pub allow_rebase_merge: bool,
    pub delete_branch_on_merge: bool,
    pub archived: bool,
}

// The settings to change; one left out stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "snake_case", deserialize = "camelCase"))]
pub struct RepoChanges {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_issues: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_wiki: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_projects: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_discussions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_merge_commit: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_squash_merge: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_rebase_merge: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete_branch_on_merge: Option<bool>,
}

// The merge options only come back to a token with admin rights.
#[derive(Deserialize)]
struct RestRepo {
    description: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
    visibility: Visibility,
    default_branch: String,
    #[serde(default)]
    has_issues: bool,
    #[serde(default)]
    has_wiki: bool,
    #[serde(default)]
    has_projects: bool,
    #[serde(default)]
    has_discussions: bool,
    #[serde(default)]
    allow_merge_commit: bool,
    #[serde(default)]
    allow_squash_merge: bool,
    #[serde(default)]
    allow_rebase_merge: bool,
    #[serde(default)]
    delete_branch_on_merge: bool,
    #[serde(default)]
    archived: bool,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
}

impl Admin<'_> {
    pub fn repo_settings(&self, repo: &RepoName) -> AdminResult<RepoSettings> {
        let answer = self.get(repo, REPO_SCOPE, format!("/repos/{repo}"))?;
        self.settings_from(repo, answer)
    }

    // The settings after the change, as GitHub answered it.
    pub fn update_repo(&self, repo: &RepoName, changes: &RepoChanges) -> AdminResult<RepoSettings> {
        let body = serde_json::to_value(changes)
            .map_err(|error| AdminError::Invalid(error.to_string()))?;
        let answer = self.act_with(repo, Method::Patch, format!("/repos/{repo}"), body)?;
        self.settings_from(repo, answer)
    }

    // Replaces every topic.
    pub fn set_topics(&self, repo: &RepoName, topics: &[String]) -> AdminResult<()> {
        let path = format!("/repos/{repo}/topics");
        self.act_with(repo, Method::Put, path, json!({ "names": topics }))?;
        Ok(())
    }

    pub fn archive(&self, repo: &RepoName) -> AdminResult<()> {
        let body = json!({ "archived": true });
        self.act_with(repo, Method::Patch, format!("/repos/{repo}"), body)?;
        Ok(())
    }

    fn settings_from(&self, repo: &RepoName, answer: Value) -> AdminResult<RepoSettings> {
        let rest: RestRepo = decode(answer).map_err(AdminError::from_decode)?;
        let path = format!("/repos/{repo}/branches?per_page={PAGE_SIZE}");
        let branches: Vec<Branch> = self.get(repo, REPO_SCOPE, path)?;
        Ok(RepoSettings {
            description: rest.description,
            topics: rest.topics,
            visibility: rest.visibility,
            default_branch: rest.default_branch,
            branches: branches.into_iter().map(|branch| branch.name).collect(),
            has_issues: rest.has_issues,
            has_wiki: rest.has_wiki,
            has_projects: rest.has_projects,
            has_discussions: rest.has_discussions,
            allow_merge_commit: rest.allow_merge_commit,
            allow_squash_merge: rest.allow_squash_merge,
            allow_rebase_merge: rest.allow_rebase_merge,
            delete_branch_on_merge: rest.delete_branch_on_merge,
            archived: rest.archived,
        })
    }
}
