// Settings → GitHub's admin token and the Repository admin tab (docs/04 §5; contract in
// docs/agent/phase5b-plan.md). Every call reaches GitHub at once with the admin token; none
// is queued. Writes to a read-only repository are refused before reaching GitHub.

use std::collections::BTreeMap;
use std::future::Future;

use github_sync::{
    Admin, AdminError, AdminResult, AvailableRepo, Collaborator, Delivery, DeployKey, Enforcement,
    Hook, HookContentType, Invitation, NewHook, RepoChanges, RepoSettings, Role, Ruleset,
    RulesetDetail, Runs, SecretEntry, SecretScope, SecretText, Variable, Workflow,
};
use serde::Serialize;
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::github_admin::{AdminFailure, AdminInfo};
use crate::github_commands::parse_repo;

const NO_TOKEN: &str = "Add an admin token in Settings → GitHub.";
// Also the reason a phone's unlock prompt gives.
pub const LOCKED: &str = "Unlock to manage repositories.";
const WORK_AS_ADMIN: &str = "That’s the work token. Use a separate token for repository admin.";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unlocked {
    unlocked_until: i64,
}

#[derive(Debug, Serialize)]
pub struct CreatedId {
    id: u64,
}

async fn admin<T: Send + 'static>(
    state: &App,
    work: impl FnOnce(&Admin) -> AdminResult<T> + Send + 'static,
) -> CommandResult<T> {
    state.github_admin.run(work).await.map_err(command_error)
}

// The contract's error codes, each with a message written for the user.
fn command_error(failure: AdminFailure) -> CommandError {
    match failure {
        AdminFailure::NoToken => CommandError::new(ErrorCode::NotFound, NO_TOKEN),
        AdminFailure::Locked => CommandError::new(ErrorCode::PolicyDenied, LOCKED),
        AdminFailure::Api(error) => match error {
            AdminError::Unreachable | AdminError::RateLimited { .. } => {
                CommandError::new(ErrorCode::Internal, error.to_string())
            }
            AdminError::BadToken | AdminError::Denied(_) => {
                CommandError::new(ErrorCode::PolicyDenied, error.to_string())
            }
            AdminError::Refused(why) => CommandError::new(ErrorCode::PathInvalid, why),
            AdminError::Invalid(_) => CommandError::internal(error),
        },
        AdminFailure::Failed(why) => CommandError::internal(why),
    }
}

impl App {
    pub async fn github_admin_info(&self) -> CommandResult<AdminInfo> {
        Ok(self.github_admin.info())
    }

    // Never echoed back. The work token is refused, so a leaked work token is never also an
    // admin token (docs/04 §2).
    pub async fn github_set_admin_token(&self, token: String) -> CommandResult<AdminInfo> {
        if self.github.holds_token(token.trim()) {
            return Err(CommandError::new(ErrorCode::PathInvalid, WORK_AS_ADMIN));
        }
        self.github_admin
            .set_token(&token)
            .await
            .map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
    }

    pub async fn github_remove_admin_token(&self) -> CommandResult<AdminInfo> {
        self.github_admin
            .remove_token()
            .await
            .map_err(CommandError::internal)
    }

    // Unlocks for 5 minutes once `present` confirms the person at the device: a biometric or
    // device-credential unlock on mobile; desktop needs none.
    pub async fn github_admin_unlock(
        &self,
        present: impl Future<Output = bool>,
    ) -> CommandResult<Unlocked> {
        if !present.await {
            return Err(CommandError::new(
                ErrorCode::PolicyDenied,
                "Unlock was cancelled.",
            ));
        }
        Ok(Unlocked {
            unlocked_until: self.github_admin.unlock(),
        })
    }

    pub async fn github_admin_repos(&self) -> CommandResult<Vec<AvailableRepo>> {
        admin(self, |admin| admin.repos()).await
    }

    pub async fn github_admin_environments(&self, repo: String) -> CommandResult<Vec<String>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.environments(&repo)).await
    }

    pub async fn github_admin_secrets(
        &self,
        repo: String,
        scope: SecretScope,
    ) -> CommandResult<Vec<SecretEntry>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.secrets(&repo, &scope)).await
    }

    // `value` is wrapped at once, sealed in Rust and wiped; never logged.
    pub async fn github_admin_set_secret(
        &self,
        repo: String,
        scope: SecretScope,
        name: String,
        value: String,
    ) -> CommandResult<()> {
        let value = SecretText::new(value);
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.set_secret(&repo, &scope, &name, value)
        })
        .await
    }

    pub async fn github_admin_delete_secret(
        &self,
        repo: String,
        scope: SecretScope,
        name: String,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.delete_secret(&repo, &scope, &name)).await
    }

    pub async fn github_admin_variables(
        &self,
        repo: String,
        environment: Option<String>,
    ) -> CommandResult<Vec<Variable>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| {
            admin.variables(&repo, environment.as_deref())
        })
        .await
    }

    pub async fn github_admin_set_variable(
        &self,
        repo: String,
        environment: Option<String>,
        name: String,
        value: String,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.set_variable(&repo, environment.as_deref(), &name, &value)
        })
        .await
    }

    pub async fn github_admin_delete_variable(
        &self,
        repo: String,
        environment: Option<String>,
        name: String,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.delete_variable(&repo, environment.as_deref(), &name)
        })
        .await
    }

    pub async fn github_admin_collaborators(
        &self,
        repo: String,
    ) -> CommandResult<Vec<Collaborator>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.collaborators(&repo)).await
    }

    pub async fn github_admin_invitations(&self, repo: String) -> CommandResult<Vec<Invitation>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.invitations(&repo)).await
    }

    // An existing collaborator gets the role instead.
    pub async fn github_admin_invite(
        &self,
        repo: String,
        login: String,
        role: Role,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.invite(&repo, login.trim(), role)).await
    }

    pub async fn github_admin_set_role(
        &self,
        repo: String,
        login: String,
        role: Role,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.set_role(&repo, &login, role)).await
    }

    pub async fn github_admin_remove_collaborator(
        &self,
        repo: String,
        login: String,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.remove_collaborator(&repo, &login)).await
    }

    pub async fn github_admin_cancel_invitation(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.cancel_invitation(&repo, id)).await
    }

    pub async fn github_admin_rulesets(&self, repo: String) -> CommandResult<Vec<Ruleset>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.rulesets(&repo)).await
    }

    pub async fn github_admin_ruleset(
        &self,
        repo: String,
        id: u64,
    ) -> CommandResult<RulesetDetail> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.ruleset(&repo, id)).await
    }

    pub async fn github_admin_set_enforcement(
        &self,
        repo: String,
        id: u64,
        enforcement: Enforcement,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.set_enforcement(&repo, id, enforcement)
        })
        .await
    }

    pub async fn github_admin_protect_default(
        &self,
        repo: String,
        require_pull_request: bool,
        block_force_push: bool,
    ) -> CommandResult<CreatedId> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        let id = admin(self, move |admin| {
            admin.protect_default(&repo, require_pull_request, block_force_push)
        })
        .await?;
        Ok(CreatedId { id })
    }

    // 30 runs a page, newest first; `page` counts from 1.
    pub async fn github_admin_runs(&self, repo: String, page: u64) -> CommandResult<Runs> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.runs(&repo, page)).await
    }

    pub async fn github_admin_rerun_failed(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.rerun_failed(&repo, id)).await
    }

    pub async fn github_admin_cancel_run(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.cancel_run(&repo, id)).await
    }

    pub async fn github_admin_workflows(&self, repo: String) -> CommandResult<Vec<Workflow>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.workflows(&repo)).await
    }

    // `inputs` maps each input's name to its value as text.
    pub async fn github_admin_dispatch(
        &self,
        repo: String,
        workflow_id: u64,
        r#ref: String,
        inputs: BTreeMap<String, String>,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.dispatch(&repo, workflow_id, r#ref.trim(), &inputs)
        })
        .await
    }

    pub async fn github_admin_hooks(&self, repo: String) -> CommandResult<Vec<Hook>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.hooks(&repo)).await
    }

    // `secret` is wrapped at once and wiped once sent; never logged.
    pub async fn github_admin_add_hook(
        &self,
        repo: String,
        url: String,
        content_type: HookContentType,
        secret: Option<String>,
        events: Vec<String>,
    ) -> CommandResult<CreatedId> {
        let secret = secret.filter(|text| !text.is_empty()).map(SecretText::new);
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        let hook = NewHook {
            url: url.trim().to_owned(),
            content_type,
            secret,
            events,
        };
        let id = admin(self, move |admin| admin.add_hook(&repo, hook)).await?;
        Ok(CreatedId { id })
    }

    pub async fn github_admin_delete_hook(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.delete_hook(&repo, id)).await
    }

    pub async fn github_admin_ping_hook(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.ping_hook(&repo, id)).await
    }

    pub async fn github_admin_deliveries(
        &self,
        repo: String,
        id: u64,
    ) -> CommandResult<Vec<Delivery>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.deliveries(&repo, id)).await
    }

    pub async fn github_admin_redeliver(
        &self,
        repo: String,
        hook_id: u64,
        delivery_id: u64,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| {
            admin.redeliver(&repo, hook_id, delivery_id)
        })
        .await
    }

    pub async fn github_admin_deploy_keys(&self, repo: String) -> CommandResult<Vec<DeployKey>> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.deploy_keys(&repo)).await
    }

    pub async fn github_admin_add_deploy_key(
        &self,
        repo: String,
        title: String,
        key: String,
        read_only: bool,
    ) -> CommandResult<CreatedId> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        let id = admin(self, move |admin| {
            admin.add_deploy_key(&repo, title.trim(), &key, read_only)
        })
        .await?;
        Ok(CreatedId { id })
    }

    pub async fn github_admin_delete_deploy_key(&self, repo: String, id: u64) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.delete_deploy_key(&repo, id)).await
    }

    pub async fn github_admin_repo_settings(&self, repo: String) -> CommandResult<RepoSettings> {
        let repo = parse_repo(&repo)?;
        admin(self, move |admin| admin.repo_settings(&repo)).await
    }

    // The settings after the change.
    pub async fn github_admin_update_repo(
        &self,
        repo: String,
        changes: RepoChanges,
    ) -> CommandResult<RepoSettings> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.update_repo(&repo, &changes)).await
    }

    pub async fn github_admin_set_topics(
        &self,
        repo: String,
        topics: Vec<String>,
    ) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.set_topics(&repo, &topics)).await
    }

    pub async fn github_admin_archive(&self, repo: String) -> CommandResult<()> {
        let repo = parse_repo(&repo)?;
        self.editable(&repo)?;
        admin(self, move |admin| admin.archive(&repo)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coded(failure: AdminFailure) -> (ErrorCode, String) {
        let error = command_error(failure);
        (error.code(), error.message().unwrap_or_default().to_owned())
    }

    #[test]
    fn each_failure_has_the_contracts_code_and_words() {
        let cases = [
            (AdminFailure::NoToken, ErrorCode::NotFound, NO_TOKEN),
            (AdminFailure::Locked, ErrorCode::PolicyDenied, LOCKED),
            (
                AdminFailure::Api(AdminError::Denied(
                    "This needs the admin token's admin:repo_hook scope.".to_owned(),
                )),
                ErrorCode::PolicyDenied,
                "This needs the admin token's admin:repo_hook scope.",
            ),
            (
                AdminFailure::Api(AdminError::Refused("Name must be unique.".to_owned())),
                ErrorCode::PathInvalid,
                "Name must be unique.",
            ),
            (
                AdminFailure::Api(AdminError::Unreachable),
                ErrorCode::Internal,
                "GitHub can't be reached. Nothing was changed.",
            ),
            (
                AdminFailure::Api(AdminError::BadToken),
                ErrorCode::PolicyDenied,
                "GitHub refused the admin token. Replace it in Settings → GitHub.",
            ),
        ];
        for (failure, code, message) in cases {
            assert_eq!(coded(failure), (code, message.to_owned()));
        }
    }

    #[test]
    fn an_answer_not_understood_is_internal_with_the_apps_own_words() {
        let error = command_error(AdminFailure::Api(AdminError::Invalid("x".to_owned())));
        assert_eq!(error.code(), ErrorCode::Internal);
        assert_eq!(error.message(), None);
    }
}
