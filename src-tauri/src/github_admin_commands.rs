// Settings → GitHub's admin token and the Repository admin tab (docs/04 §5; contract in
// docs/agent/phase5b-plan.md). Every call reaches GitHub at once with the admin token; none
// is queued.

use std::collections::BTreeMap;

use github_sync::{
    Admin, AdminError, AdminResult, AvailableRepo, Collaborator, Delivery, DeployKey, Enforcement,
    Hook, HookContentType, Invitation, NewHook, RepoChanges, RepoSettings, Role, Ruleset,
    RulesetDetail, Runs, SecretEntry, SecretScope, SecretText, Variable, Workflow,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use vault_core::ErrorCode;

use crate::AppState;
use crate::commands::{CommandError, CommandResult};
use crate::github_admin::{AdminFailure, AdminInfo};
use crate::github_commands::parse_repo;

const NO_TOKEN: &str = "Add an admin token in Settings → GitHub.";
const LOCKED: &str = "Unlock to manage repositories.";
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

#[tauri::command]
pub async fn github_admin_info(state: State<'_, AppState>) -> CommandResult<AdminInfo> {
    Ok(state.github_admin.info())
}

// Never echoed back. The work token is refused, so a leaked work token is never also an
// admin token (docs/04 §2).
#[tauri::command]
pub async fn github_set_admin_token(
    state: State<'_, AppState>,
    token: String,
) -> CommandResult<AdminInfo> {
    if state.github.holds_token(token.trim()) {
        return Err(CommandError::new(ErrorCode::PathInvalid, WORK_AS_ADMIN));
    }
    state
        .github_admin
        .set_token(&token)
        .await
        .map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
}

#[tauri::command]
pub async fn github_remove_admin_token(state: State<'_, AppState>) -> CommandResult<AdminInfo> {
    state
        .github_admin
        .remove_token()
        .await
        .map_err(CommandError::internal)
}

// A biometric or device-credential unlock on mobile, good for 5 minutes; desktop needs none.
#[tauri::command]
pub async fn github_admin_unlock(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Unlocked> {
    confirm_presence(&app).await?;
    Ok(Unlocked {
        unlocked_until: state.github_admin.unlock(),
    })
}

#[tauri::command]
pub async fn github_admin_repos(state: State<'_, AppState>) -> CommandResult<Vec<AvailableRepo>> {
    admin(&state, |admin| admin.repos()).await
}

#[tauri::command]
pub async fn github_admin_environments(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<String>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.environments(&repo)).await
}

#[tauri::command]
pub async fn github_admin_secrets(
    state: State<'_, AppState>,
    repo: String,
    scope: SecretScope,
) -> CommandResult<Vec<SecretEntry>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.secrets(&repo, &scope)).await
}

// `value` is wrapped at once, sealed in Rust and wiped; never logged.
#[tauri::command]
pub async fn github_admin_set_secret(
    state: State<'_, AppState>,
    repo: String,
    scope: SecretScope,
    name: String,
    value: String,
) -> CommandResult<()> {
    let value = SecretText::new(value);
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.set_secret(&repo, &scope, &name, value)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_delete_secret(
    state: State<'_, AppState>,
    repo: String,
    scope: SecretScope,
    name: String,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.delete_secret(&repo, &scope, &name)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_variables(
    state: State<'_, AppState>,
    repo: String,
    environment: Option<String>,
) -> CommandResult<Vec<Variable>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.variables(&repo, environment.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn github_admin_set_variable(
    state: State<'_, AppState>,
    repo: String,
    environment: Option<String>,
    name: String,
    value: String,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.set_variable(&repo, environment.as_deref(), &name, &value)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_delete_variable(
    state: State<'_, AppState>,
    repo: String,
    environment: Option<String>,
    name: String,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.delete_variable(&repo, environment.as_deref(), &name)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_collaborators(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Collaborator>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.collaborators(&repo)).await
}

#[tauri::command]
pub async fn github_admin_invitations(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Invitation>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.invitations(&repo)).await
}

// An existing collaborator gets the role instead.
#[tauri::command]
pub async fn github_admin_invite(
    state: State<'_, AppState>,
    repo: String,
    login: String,
    role: Role,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.invite(&repo, login.trim(), role)).await
}

#[tauri::command]
pub async fn github_admin_set_role(
    state: State<'_, AppState>,
    repo: String,
    login: String,
    role: Role,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.set_role(&repo, &login, role)).await
}

#[tauri::command]
pub async fn github_admin_remove_collaborator(
    state: State<'_, AppState>,
    repo: String,
    login: String,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.remove_collaborator(&repo, &login)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_cancel_invitation(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.cancel_invitation(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_rulesets(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Ruleset>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.rulesets(&repo)).await
}

#[tauri::command]
pub async fn github_admin_ruleset(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<RulesetDetail> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.ruleset(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_set_enforcement(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
    enforcement: Enforcement,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.set_enforcement(&repo, id, enforcement)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_protect_default(
    state: State<'_, AppState>,
    repo: String,
    require_pull_request: bool,
    block_force_push: bool,
) -> CommandResult<CreatedId> {
    let repo = parse_repo(&repo)?;
    let id = admin(&state, move |admin| {
        admin.protect_default(&repo, require_pull_request, block_force_push)
    })
    .await?;
    Ok(CreatedId { id })
}

// 30 runs a page, newest first; `page` counts from 1.
#[tauri::command]
pub async fn github_admin_runs(
    state: State<'_, AppState>,
    repo: String,
    page: u64,
) -> CommandResult<Runs> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.runs(&repo, page)).await
}

#[tauri::command]
pub async fn github_admin_rerun_failed(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.rerun_failed(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_cancel_run(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.cancel_run(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_workflows(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Workflow>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.workflows(&repo)).await
}

// `inputs` maps each input's name to its value as text.
#[tauri::command]
pub async fn github_admin_dispatch(
    state: State<'_, AppState>,
    repo: String,
    workflow_id: u64,
    r#ref: String,
    inputs: BTreeMap<String, String>,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.dispatch(&repo, workflow_id, r#ref.trim(), &inputs)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_hooks(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<Hook>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.hooks(&repo)).await
}

// `secret` is wrapped at once and wiped once sent; never logged.
#[tauri::command]
pub async fn github_admin_add_hook(
    state: State<'_, AppState>,
    repo: String,
    url: String,
    content_type: HookContentType,
    secret: Option<String>,
    events: Vec<String>,
) -> CommandResult<CreatedId> {
    let secret = secret.filter(|text| !text.is_empty()).map(SecretText::new);
    let repo = parse_repo(&repo)?;
    let hook = NewHook {
        url: url.trim().to_owned(),
        content_type,
        secret,
        events,
    };
    let id = admin(&state, move |admin| admin.add_hook(&repo, hook)).await?;
    Ok(CreatedId { id })
}

#[tauri::command]
pub async fn github_admin_delete_hook(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.delete_hook(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_ping_hook(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.ping_hook(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_deliveries(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<Vec<Delivery>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.deliveries(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_redeliver(
    state: State<'_, AppState>,
    repo: String,
    hook_id: u64,
    delivery_id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| {
        admin.redeliver(&repo, hook_id, delivery_id)
    })
    .await
}

#[tauri::command]
pub async fn github_admin_deploy_keys(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<Vec<DeployKey>> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.deploy_keys(&repo)).await
}

#[tauri::command]
pub async fn github_admin_add_deploy_key(
    state: State<'_, AppState>,
    repo: String,
    title: String,
    key: String,
    read_only: bool,
) -> CommandResult<CreatedId> {
    let repo = parse_repo(&repo)?;
    let id = admin(&state, move |admin| {
        admin.add_deploy_key(&repo, title.trim(), &key, read_only)
    })
    .await?;
    Ok(CreatedId { id })
}

#[tauri::command]
pub async fn github_admin_delete_deploy_key(
    state: State<'_, AppState>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.delete_deploy_key(&repo, id)).await
}

#[tauri::command]
pub async fn github_admin_repo_settings(
    state: State<'_, AppState>,
    repo: String,
) -> CommandResult<RepoSettings> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.repo_settings(&repo)).await
}

// The settings after the change.
#[tauri::command]
pub async fn github_admin_update_repo(
    state: State<'_, AppState>,
    repo: String,
    changes: RepoChanges,
) -> CommandResult<RepoSettings> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.update_repo(&repo, &changes)).await
}

#[tauri::command]
pub async fn github_admin_set_topics(
    state: State<'_, AppState>,
    repo: String,
    topics: Vec<String>,
) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.set_topics(&repo, &topics)).await
}

#[tauri::command]
pub async fn github_admin_archive(state: State<'_, AppState>, repo: String) -> CommandResult<()> {
    let repo = parse_repo(&repo)?;
    admin(&state, move |admin| admin.archive(&repo)).await
}

async fn admin<T: Send + 'static>(
    state: &AppState,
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

// The person at the phone, by biometrics or the device's own unlock.
#[cfg(mobile)]
async fn confirm_presence(app: &AppHandle) -> CommandResult<()> {
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};

    let app = app.clone();
    let prompted = tauri::async_runtime::spawn_blocking(move || {
        let options = AuthOptions {
            allow_device_credential: true,
            title: Some("Manage repositories".to_owned()),
            ..AuthOptions::default()
        };
        app.biometric().authenticate(LOCKED.to_owned(), options)
    })
    .await;
    match prompted {
        Ok(Ok(())) => Ok(()),
        _ => Err(CommandError::new(
            ErrorCode::PolicyDenied,
            "Unlock was cancelled.",
        )),
    }
}

#[cfg(desktop)]
async fn confirm_presence(_app: &AppHandle) -> CommandResult<()> {
    Ok(())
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
