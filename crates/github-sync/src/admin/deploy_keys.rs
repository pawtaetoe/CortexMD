// Deploy keys: list, add, delete (docs/04 §5).

use serde::{Deserialize, Serialize};
use serde_json::json;
use vault_core::RepoName;

use super::{Admin, AdminResult, PAGE_SIZE, REPO_SCOPE, created_id};
use crate::api::Method;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct DeployKey {
    pub id: u64,
    pub title: String,
    pub read_only: bool,
    pub created_at: String,
}

impl Admin<'_> {
    pub fn deploy_keys(&self, repo: &RepoName) -> AdminResult<Vec<DeployKey>> {
        self.list(
            repo,
            REPO_SCOPE,
            &format!("/repos/{repo}/keys"),
            None,
            PAGE_SIZE,
        )
    }

    // `key` is the public half, as `ssh-ed25519 AAAA…`.
    pub fn add_deploy_key(
        &self,
        repo: &RepoName,
        title: &str,
        key: &str,
        read_only: bool,
    ) -> AdminResult<u64> {
        let body = json!({ "title": title, "key": key.trim(), "read_only": read_only });
        created_id(self.act_with(repo, Method::Post, format!("/repos/{repo}/keys"), body)?)
    }

    pub fn delete_deploy_key(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        self.act(repo, Method::Delete, format!("/repos/{repo}/keys/{id}"))?;
        Ok(())
    }
}
