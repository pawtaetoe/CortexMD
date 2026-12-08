// The GitHub Admin tier (docs/04 §5) over app-core's admin commands: every call reaches
// GitHub at once with the admin token, never queued. Secret values, the admin token and a
// webhook's secret go in once and are never read back or logged; app-core seals and wipes
// them. GitHub's ids are numbers that fit in an i64.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{invalid, on_runtime, typed};

// - `token`: none, saved or session; `login`: once GitHub confirmed the token.
// - `locked`: admin calls wait for an unlock (phones only).
#[derive(Deserialize)]
pub struct AdminSettings {
    pub token: String,
    pub login: Option<String>,
    pub locked: bool,
}

// Unix seconds until the unlock lapses.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUnlock {
    pub unlocked_until: i64,
}

#[derive(Deserialize)]
pub struct AdminRepo {
    pub name: String,
    pub private: bool,
    pub description: Option<String>,
}

// Where secrets live: `kind` actions or dependabot; `environment` an Actions environment's,
// None for the repository's own.
pub struct SecretPlace {
    pub kind: String,
    pub environment: Option<String>,
}

// GitHub never returns values; `updated_at` when it last changed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretName {
    pub name: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionsVariable {
    pub name: String,
    pub value: String,
    pub updated_at: String,
}

// `role` as GitHub names it, which may be an organisation's own.
#[derive(Deserialize)]
pub struct RepoCollaborator {
    pub login: String,
    pub role: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInvitation {
    pub id: i64,
    pub login: Option<String>,
    pub role: String,
    pub created_at: String,
}

// `enforcement` active, evaluate or disabled.
#[derive(Deserialize)]
pub struct RepoRuleset {
    pub id: i64,
    pub name: String,
    pub target: Option<String>,
    pub enforcement: String,
}

// A ruleset in full: its conditions and rules as GitHub's JSON, laid out to read.
pub struct RulesetView {
    pub ruleset: RepoRuleset,
    pub conditions: String,
    pub rules: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub id: i64,
    pub name: Option<String>,
    pub branch: Option<String>,
    pub event: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub created_at: String,
    pub url: String,
}

// 30 runs a page, newest first; `more` when a later page holds more.
#[derive(Deserialize)]
pub struct WorkflowRuns {
    pub runs: Vec<WorkflowRun>,
    pub more: bool,
}

// `input_type` string, boolean, choice, number or environment.
#[derive(Deserialize)]
pub struct DispatchInput {
    pub name: String,
    pub description: Option<String>,
    pub required: bool,
    pub default: Option<String>,
    #[serde(rename = "type")]
    pub input_type: String,
    pub options: Vec<String>,
}

// `dispatchable`: active and taking `workflow_dispatch`.
#[derive(Deserialize)]
pub struct RepoWorkflow {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub dispatchable: bool,
    pub inputs: Vec<DispatchInput>,
}

// A webhook; `content_type` json or form, `last_status` its last delivery's HTTP status.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoHook {
    pub id: i64,
    pub url: Option<String>,
    pub events: Vec<String>,
    pub active: bool,
    pub content_type: Option<String>,
    pub last_status: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDelivery {
    pub id: i64,
    pub event: String,
    pub status_code: Option<i32>,
    pub delivered_at: String,
    pub redelivery: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoDeployKey {
    pub id: i64,
    pub title: String,
    pub read_only: bool,
    pub created_at: String,
}

// `visibility` public, private or internal; `branches` at most 100, for the default branch.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettingsView {
    pub description: Option<String>,
    pub topics: Vec<String>,
    pub visibility: String,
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

// The settings to change; one left None stays as it is.
pub struct RepoSettingsChange {
    pub description: Option<String>,
    pub visibility: Option<String>,
    pub default_branch: Option<String>,
    pub has_issues: Option<bool>,
    pub has_wiki: Option<bool>,
    pub has_projects: Option<bool>,
    pub has_discussions: Option<bool>,
    pub allow_merge_commit: Option<bool>,
    pub allow_squash_merge: Option<bool>,
    pub allow_rebase_merge: Option<bool>,
    pub delete_branch_on_merge: Option<bool>,
}

#[derive(Deserialize)]
struct CreatedId {
    id: i64,
}

#[derive(Deserialize)]
struct RawRuleset {
    id: i64,
    name: String,
    target: Option<String>,
    enforcement: String,
    #[serde(default)]
    conditions: Value,
    #[serde(default)]
    rules: Value,
}

// An app-core enum from the word the window names it by, or why that word won't do.
fn word<T: DeserializeOwned>(text: &str, why: &str) -> Result<T, BridgeError> {
    typed(json!(text)).map_err(|_| invalid(why))
}

fn place<T: DeserializeOwned>(place: SecretPlace) -> Result<T, BridgeError> {
    typed(json!({ "kind": place.kind, "environment": place.environment }))
        .map_err(|_| invalid("Secrets are Actions or Dependabot secrets."))
}

fn role<T: DeserializeOwned>(text: &str) -> Result<T, BridgeError> {
    word(text, "A role is read, triage, write, maintain or admin.")
}

fn id(number: i64) -> Result<u64, BridgeError> {
    u64::try_from(number).map_err(|_| invalid("That isn’t one of GitHub’s ids."))
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

impl CortexApp {
    pub async fn github_admin_settings(&self) -> Result<AdminSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_info().await?) }).await
    }

    // Keeps the admin token once GitHub takes it; the work token is refused in words.
    pub async fn github_set_admin_token(
        &self,
        token: String,
    ) -> Result<AdminSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_set_admin_token(token).await?) }).await
    }

    pub async fn github_remove_admin_token(&self) -> Result<AdminSettings, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_remove_admin_token().await?) }).await
    }

    // Unlocks for 5 minutes once `present` says the person at the device passed the phone's
    // biometric or device-credential prompt; refused when it says not.
    pub async fn github_admin_unlock(&self, present: bool) -> Result<AdminUnlock, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_unlock(async move { present }).await?) })
            .await
    }

    pub async fn github_admin_repos(&self) -> Result<Vec<AdminRepo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_repos().await?) }).await
    }

    pub async fn github_admin_environments(
        &self,
        repo: String,
    ) -> Result<Vec<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_admin_environments(repo).await?) }).await
    }

    pub async fn github_admin_secrets(
        &self,
        repo: String,
        place: SecretPlace,
    ) -> Result<Vec<SecretName>, BridgeError> {
        let app = Arc::clone(&self.app);
        let scope = self::place(place)?;
        on_runtime(async move { typed(app.github_admin_secrets(repo, scope).await?) }).await
    }

    // Creates or replaces a secret; `value` is sealed in app-core and wiped, never logged.
    pub async fn github_admin_set_secret(
        &self,
        repo: String,
        place: SecretPlace,
        name: String,
        value: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let scope = self::place(place)?;
        on_runtime(async move {
            Ok(app
                .github_admin_set_secret(repo, scope, name, value)
                .await?)
        })
        .await
    }

    pub async fn github_admin_delete_secret(
        &self,
        repo: String,
        place: SecretPlace,
        name: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let scope = self::place(place)?;
        on_runtime(async move { Ok(app.github_admin_delete_secret(repo, scope, name).await?) })
            .await
    }

    pub async fn github_admin_variables(
        &self,
        repo: String,
        environment: Option<String>,
    ) -> Result<Vec<ActionsVariable>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_variables(repo, environment).await?) }).await
    }

    pub async fn github_admin_set_variable(
        &self,
        repo: String,
        environment: Option<String>,
        name: String,
        value: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            Ok(app
                .github_admin_set_variable(repo, environment, name, value)
                .await?)
        })
        .await
    }

    pub async fn github_admin_delete_variable(
        &self,
        repo: String,
        environment: Option<String>,
        name: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            Ok(app
                .github_admin_delete_variable(repo, environment, name)
                .await?)
        })
        .await
    }

    pub async fn github_admin_collaborators(
        &self,
        repo: String,
    ) -> Result<Vec<RepoCollaborator>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_collaborators(repo).await?) }).await
    }

    pub async fn github_admin_invitations(
        &self,
        repo: String,
    ) -> Result<Vec<RepoInvitation>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_invitations(repo).await?) }).await
    }

    // Invites `login` with `role`; an existing collaborator gets the role instead.
    pub async fn github_admin_invite(
        &self,
        repo: String,
        login: String,
        role: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let role = self::role(&role)?;
        on_runtime(async move { Ok(app.github_admin_invite(repo, login, role).await?) }).await
    }

    pub async fn github_admin_set_role(
        &self,
        repo: String,
        login: String,
        role: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let role = self::role(&role)?;
        on_runtime(async move { Ok(app.github_admin_set_role(repo, login, role).await?) }).await
    }

    pub async fn github_admin_remove_collaborator(
        &self,
        repo: String,
        login: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_admin_remove_collaborator(repo, login).await?) })
            .await
    }

    pub async fn github_admin_cancel_invitation(
        &self,
        repo: String,
        id: i64,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_cancel_invitation(repo, id).await?) }).await
    }

    pub async fn github_admin_rulesets(
        &self,
        repo: String,
    ) -> Result<Vec<RepoRuleset>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_rulesets(repo).await?) }).await
    }

    pub async fn github_admin_ruleset(
        &self,
        repo: String,
        id: i64,
    ) -> Result<RulesetView, BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move {
            let raw: RawRuleset = typed(app.github_admin_ruleset(repo, id).await?)?;
            Ok(RulesetView {
                conditions: pretty(&raw.conditions),
                rules: pretty(&raw.rules),
                ruleset: RepoRuleset {
                    id: raw.id,
                    name: raw.name,
                    target: raw.target,
                    enforcement: raw.enforcement,
                },
            })
        })
        .await
    }

    // `enforcement` active, evaluate or disabled.
    pub async fn github_admin_set_enforcement(
        &self,
        repo: String,
        id: i64,
        enforcement: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        let enforcement = word(&enforcement, "A ruleset is active, evaluate or disabled.")?;
        on_runtime(async move {
            Ok(app
                .github_admin_set_enforcement(repo, id, enforcement)
                .await?)
        })
        .await
    }

    // The "Protect default branch" template; the new ruleset's id.
    pub async fn github_admin_protect_default(
        &self,
        repo: String,
        require_pull_request: bool,
        block_force_push: bool,
    ) -> Result<i64, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let made: CreatedId = typed(
                app.github_admin_protect_default(repo, require_pull_request, block_force_push)
                    .await?,
            )?;
            Ok(made.id)
        })
        .await
    }

    // `page` counts from 1.
    pub async fn github_admin_runs(
        &self,
        repo: String,
        page: u32,
    ) -> Result<WorkflowRuns, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_runs(repo, u64::from(page)).await?) }).await
    }

    pub async fn github_admin_rerun_failed(
        &self,
        repo: String,
        id: i64,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_rerun_failed(repo, id).await?) }).await
    }

    pub async fn github_admin_cancel_run(&self, repo: String, id: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_cancel_run(repo, id).await?) }).await
    }

    pub async fn github_admin_workflows(
        &self,
        repo: String,
    ) -> Result<Vec<RepoWorkflow>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_workflows(repo).await?) }).await
    }

    // Runs the workflow on `git_ref` with `inputs`, each input's name to its value as text.
    pub async fn github_admin_dispatch(
        &self,
        repo: String,
        workflow_id: i64,
        git_ref: String,
        inputs: Vec<(String, String)>,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let workflow_id = self::id(workflow_id)?;
        let inputs: BTreeMap<String, String> = inputs.into_iter().collect();
        on_runtime(async move {
            Ok(app
                .github_admin_dispatch(repo, workflow_id, git_ref, inputs)
                .await?)
        })
        .await
    }

    pub async fn github_admin_hooks(&self, repo: String) -> Result<Vec<RepoHook>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_hooks(repo).await?) }).await
    }

    // Adds a webhook; `secret` is wiped once sent and never logged. Its id.
    pub async fn github_admin_add_hook(
        &self,
        repo: String,
        url: String,
        content_type: String,
        secret: Option<String>,
        events: Vec<String>,
    ) -> Result<i64, BridgeError> {
        let app = Arc::clone(&self.app);
        let content_type = word(&content_type, "A webhook sends json or form.")?;
        on_runtime(async move {
            let made: CreatedId = typed(
                app.github_admin_add_hook(repo, url, content_type, secret, events)
                    .await?,
            )?;
            Ok(made.id)
        })
        .await
    }

    pub async fn github_admin_delete_hook(&self, repo: String, id: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_delete_hook(repo, id).await?) }).await
    }

    pub async fn github_admin_ping_hook(&self, repo: String, id: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_ping_hook(repo, id).await?) }).await
    }

    pub async fn github_admin_deliveries(
        &self,
        repo: String,
        id: i64,
    ) -> Result<Vec<HookDelivery>, BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { typed(app.github_admin_deliveries(repo, id).await?) }).await
    }

    pub async fn github_admin_redeliver(
        &self,
        repo: String,
        hook_id: i64,
        delivery_id: i64,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let (hook_id, delivery_id) = (self::id(hook_id)?, self::id(delivery_id)?);
        on_runtime(async move {
            Ok(app
                .github_admin_redeliver(repo, hook_id, delivery_id)
                .await?)
        })
        .await
    }

    pub async fn github_admin_deploy_keys(
        &self,
        repo: String,
    ) -> Result<Vec<RepoDeployKey>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_deploy_keys(repo).await?) }).await
    }

    // `key` is the public half, as `ssh-ed25519 AAAA…`; the new key's id.
    pub async fn github_admin_add_deploy_key(
        &self,
        repo: String,
        title: String,
        key: String,
        read_only: bool,
    ) -> Result<i64, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let made: CreatedId = typed(
                app.github_admin_add_deploy_key(repo, title, key, read_only)
                    .await?,
            )?;
            Ok(made.id)
        })
        .await
    }

    pub async fn github_admin_delete_deploy_key(
        &self,
        repo: String,
        id: i64,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let id = self::id(id)?;
        on_runtime(async move { Ok(app.github_admin_delete_deploy_key(repo, id).await?) }).await
    }

    pub async fn github_admin_repo_settings(
        &self,
        repo: String,
    ) -> Result<RepoSettingsView, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_admin_repo_settings(repo).await?) }).await
    }

    // The settings after the change.
    pub async fn github_admin_update_repo(
        &self,
        repo: String,
        change: RepoSettingsChange,
    ) -> Result<RepoSettingsView, BridgeError> {
        let app = Arc::clone(&self.app);
        let changes = typed(json!({
            "description": change.description,
            "visibility": change.visibility,
            "defaultBranch": change.default_branch,
            "hasIssues": change.has_issues,
            "hasWiki": change.has_wiki,
            "hasProjects": change.has_projects,
            "hasDiscussions": change.has_discussions,
            "allowMergeCommit": change.allow_merge_commit,
            "allowSquashMerge": change.allow_squash_merge,
            "allowRebaseMerge": change.allow_rebase_merge,
            "deleteBranchOnMerge": change.delete_branch_on_merge,
        }))
        .map_err(|_| invalid("A repository is public, private or internal."))?;
        on_runtime(async move { typed(app.github_admin_update_repo(repo, changes).await?) }).await
    }

    pub async fn github_admin_set_topics(
        &self,
        repo: String,
        topics: Vec<String>,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_admin_set_topics(repo, topics).await?) }).await
    }

    pub async fn github_admin_archive(&self, repo: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_admin_archive(repo).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn without_an_admin_token_admin_calls_say_where_to_add_one() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (settings, refused) = runtime().block_on(async {
            let settings = app.github_admin_settings().await.unwrap();
            let refused = app
                .github_admin_collaborators("octo/notes".to_owned())
                .await
                .err()
                .unwrap();
            (settings, refused)
        });
        assert_eq!(settings.token, "none");
        assert!(!settings.locked);
        assert_eq!(refused.code, "NOT_FOUND");
        assert_eq!(refused.message, "Add an admin token in Settings → GitHub.");
    }

    #[test]
    fn words_that_arent_choices_are_refused_before_github() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (role, place, enforcement, ruleset_id) = runtime().block_on(async {
            let repo = || "octo/notes".to_owned();
            let role = app
                .github_admin_invite(repo(), "ada".to_owned(), "owner".to_owned())
                .await
                .err()
                .unwrap();
            let place = app
                .github_admin_secrets(
                    repo(),
                    SecretPlace {
                        kind: "vault".to_owned(),
                        environment: None,
                    },
                )
                .await
                .err()
                .unwrap();
            let enforcement = app
                .github_admin_set_enforcement(repo(), 1, "on".to_owned())
                .await
                .err()
                .unwrap();
            let ruleset_id = app.github_admin_ruleset(repo(), -1).await.err().unwrap();
            (role, place, enforcement, ruleset_id)
        });
        assert_eq!(
            role.message,
            "A role is read, triage, write, maintain or admin."
        );
        assert_eq!(place.message, "Secrets are Actions or Dependabot secrets.");
        assert_eq!(
            enforcement.message,
            "A ruleset is active, evaluate or disabled."
        );
        assert_eq!(ruleset_id.message, "That isn’t one of GitHub’s ids.");
    }

    #[test]
    fn a_desktop_unlock_is_refused_only_when_the_person_wasnt_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (cancelled, unlocked) = runtime().block_on(async {
            (
                app.github_admin_unlock(false).await.err().unwrap(),
                app.github_admin_unlock(true).await.unwrap(),
            )
        });
        assert_eq!(cancelled.message, "Unlock was cancelled.");
        assert!(unlocked.unlocked_until > 0);
    }
}
