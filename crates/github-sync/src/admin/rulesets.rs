// Branch rulesets: list, view, toggle enforcement, and the "Protect default branch" template
// (docs/04 §5).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, PAGE_SIZE, REPO_SCOPE, created_id};
use crate::api::Method;

const TEMPLATE_NAME: &str = "Protect default branch";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Enforcement {
    Active,
    Evaluate,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ruleset {
    pub id: u64,
    pub name: String,
    pub target: Option<String>,
    pub enforcement: Enforcement,
}

// `conditions` and `rules` as GitHub's JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RulesetDetail {
    pub id: u64,
    pub name: String,
    pub target: Option<String>,
    pub enforcement: Enforcement,
    #[serde(default)]
    pub conditions: Value,
    #[serde(default)]
    pub rules: Value,
}

impl Admin<'_> {
    // The repository's own rulesets, not those it inherits from its organisation.
    pub fn rulesets(&self, repo: &RepoName) -> AdminResult<Vec<Ruleset>> {
        let path = format!("/repos/{repo}/rulesets?includes_parents=false");
        self.list(repo, REPO_SCOPE, &path, None, PAGE_SIZE)
    }

    pub fn ruleset(&self, repo: &RepoName, id: u64) -> AdminResult<RulesetDetail> {
        self.get(repo, REPO_SCOPE, format!("/repos/{repo}/rulesets/{id}"))
    }

    pub fn set_enforcement(
        &self,
        repo: &RepoName,
        id: u64,
        enforcement: Enforcement,
    ) -> AdminResult<()> {
        let path = format!("/repos/{repo}/rulesets/{id}");
        self.act_with(
            repo,
            Method::Put,
            path,
            json!({ "enforcement": enforcement }),
        )?;
        Ok(())
    }

    // An active ruleset on the default branch with the rules asked for; at least one.
    pub fn protect_default(
        &self,
        repo: &RepoName,
        require_pull_request: bool,
        block_force_push: bool,
    ) -> AdminResult<u64> {
        let mut rules = Vec::new();
        if require_pull_request {
            rules.push(json!({
                "type": "pull_request",
                "parameters": {
                    "required_approving_review_count": 0,
                    "dismiss_stale_reviews_on_push": false,
                    "require_code_owner_review": false,
                    "require_last_push_approval": false,
                    "required_review_thread_resolution": false,
                },
            }));
        }
        if block_force_push {
            rules.push(json!({ "type": "non_fast_forward" }));
        }
        if rules.is_empty() {
            return Err(AdminError::Refused(
                "Pick at least one rule for the default branch.".to_owned(),
            ));
        }
        let body = json!({
            "name": TEMPLATE_NAME,
            "target": "branch",
            "enforcement": "active",
            "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
            "rules": rules,
        });
        created_id(self.act_with(repo, Method::Post, format!("/repos/{repo}/rulesets"), body)?)
    }
}
