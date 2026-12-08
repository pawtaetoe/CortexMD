use app_core::github_admin::AdminInfo;
use app_core::github_admin_commands::*;
use app_core::github_sync::{
    AvailableRepo, Collaborator, Delivery, DeployKey, Enforcement, Hook, HookContentType,
    Invitation, RepoChanges, RepoSettings, Role, Ruleset, RulesetDetail, Runs, SecretEntry,
    SecretScope, Variable, Workflow,
};
use app_core::{App, CommandResult};
use std::collections::BTreeMap;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn github_admin_info(state: State<'_, App>) -> CommandResult<AdminInfo> {
    state.github_admin_info().await
}

#[tauri::command]
pub async fn github_set_admin_token(
    state: State<'_, App>,
    token: String,
) -> CommandResult<AdminInfo> {
    state.github_set_admin_token(token).await
}

#[tauri::command]
pub async fn github_remove_admin_token(state: State<'_, App>) -> CommandResult<AdminInfo> {
    state.github_remove_admin_token().await
}

#[tauri::command]
pub async fn github_admin_unlock(state: State<'_, App>, app: AppHandle) -> CommandResult<Unlocked> {
    state.github_admin_unlock(confirm_presence(app)).await
}

// The person at the phone, by biometrics or the device's own unlock.
#[cfg(mobile)]
async fn confirm_presence(app: AppHandle) -> bool {
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};

    let prompted = tauri::async_runtime::spawn_blocking(move || {
        let options = AuthOptions {
            allow_device_credential: true,
            title: Some("Manage repositories".to_owned()),
            ..AuthOptions::default()
        };
        app.biometric().authenticate(LOCKED.to_owned(), options)
    })
    .await;
    matches!(prompted, Ok(Ok(())))
}

#[cfg(desktop)]
async fn confirm_presence(_app: AppHandle) -> bool {
    true
}

#[tauri::command]
pub async fn github_admin_repos(state: State<'_, App>) -> CommandResult<Vec<AvailableRepo>> {
    state.github_admin_repos().await
}

#[tauri::command]
pub async fn github_admin_environments(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<String>> {
    state.github_admin_environments(repo).await
}

#[tauri::command]
pub async fn github_admin_secrets(
    state: State<'_, App>,
    repo: String,
    scope: SecretScope,
) -> CommandResult<Vec<SecretEntry>> {
    state.github_admin_secrets(repo, scope).await
}

#[tauri::command]
pub async fn github_admin_set_secret(
    state: State<'_, App>,
    repo: String,
    scope: SecretScope,
    name: String,
    value: String,
) -> CommandResult<()> {
    state
        .github_admin_set_secret(repo, scope, name, value)
        .await
}

#[tauri::command]
pub async fn github_admin_delete_secret(
    state: State<'_, App>,
    repo: String,
    scope: SecretScope,
    name: String,
) -> CommandResult<()> {
    state.github_admin_delete_secret(repo, scope, name).await
}

#[tauri::command]
pub async fn github_admin_variables(
    state: State<'_, App>,
    repo: String,
    environment: Option<String>,
) -> CommandResult<Vec<Variable>> {
    state.github_admin_variables(repo, environment).await
}

#[tauri::command]
pub async fn github_admin_set_variable(
    state: State<'_, App>,
    repo: String,
    environment: Option<String>,
    name: String,
    value: String,
) -> CommandResult<()> {
    state
        .github_admin_set_variable(repo, environment, name, value)
        .await
}

#[tauri::command]
pub async fn github_admin_delete_variable(
    state: State<'_, App>,
    repo: String,
    environment: Option<String>,
    name: String,
) -> CommandResult<()> {
    state
        .github_admin_delete_variable(repo, environment, name)
        .await
}

#[tauri::command]
pub async fn github_admin_collaborators(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<Collaborator>> {
    state.github_admin_collaborators(repo).await
}

#[tauri::command]
pub async fn github_admin_invitations(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<Invitation>> {
    state.github_admin_invitations(repo).await
}

#[tauri::command]
pub async fn github_admin_invite(
    state: State<'_, App>,
    repo: String,
    login: String,
    role: Role,
) -> CommandResult<()> {
    state.github_admin_invite(repo, login, role).await
}

#[tauri::command]
pub async fn github_admin_set_role(
    state: State<'_, App>,
    repo: String,
    login: String,
    role: Role,
) -> CommandResult<()> {
    state.github_admin_set_role(repo, login, role).await
}

#[tauri::command]
pub async fn github_admin_remove_collaborator(
    state: State<'_, App>,
    repo: String,
    login: String,
) -> CommandResult<()> {
    state.github_admin_remove_collaborator(repo, login).await
}

#[tauri::command]
pub async fn github_admin_cancel_invitation(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_cancel_invitation(repo, id).await
}

#[tauri::command]
pub async fn github_admin_rulesets(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<Ruleset>> {
    state.github_admin_rulesets(repo).await
}

#[tauri::command]
pub async fn github_admin_ruleset(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<RulesetDetail> {
    state.github_admin_ruleset(repo, id).await
}

#[tauri::command]
pub async fn github_admin_set_enforcement(
    state: State<'_, App>,
    repo: String,
    id: u64,
    enforcement: Enforcement,
) -> CommandResult<()> {
    state
        .github_admin_set_enforcement(repo, id, enforcement)
        .await
}

#[tauri::command]
pub async fn github_admin_protect_default(
    state: State<'_, App>,
    repo: String,
    require_pull_request: bool,
    block_force_push: bool,
) -> CommandResult<CreatedId> {
    state
        .github_admin_protect_default(repo, require_pull_request, block_force_push)
        .await
}

#[tauri::command]
pub async fn github_admin_runs(
    state: State<'_, App>,
    repo: String,
    page: u64,
) -> CommandResult<Runs> {
    state.github_admin_runs(repo, page).await
}

#[tauri::command]
pub async fn github_admin_rerun_failed(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_rerun_failed(repo, id).await
}

#[tauri::command]
pub async fn github_admin_cancel_run(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_cancel_run(repo, id).await
}

#[tauri::command]
pub async fn github_admin_workflows(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<Workflow>> {
    state.github_admin_workflows(repo).await
}

#[tauri::command]
pub async fn github_admin_dispatch(
    state: State<'_, App>,
    repo: String,
    workflow_id: u64,
    r#ref: String,
    inputs: BTreeMap<String, String>,
) -> CommandResult<()> {
    state
        .github_admin_dispatch(repo, workflow_id, r#ref, inputs)
        .await
}

#[tauri::command]
pub async fn github_admin_hooks(state: State<'_, App>, repo: String) -> CommandResult<Vec<Hook>> {
    state.github_admin_hooks(repo).await
}

#[tauri::command]
pub async fn github_admin_add_hook(
    state: State<'_, App>,
    repo: String,
    url: String,
    content_type: HookContentType,
    secret: Option<String>,
    events: Vec<String>,
) -> CommandResult<CreatedId> {
    state
        .github_admin_add_hook(repo, url, content_type, secret, events)
        .await
}

#[tauri::command]
pub async fn github_admin_delete_hook(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_delete_hook(repo, id).await
}

#[tauri::command]
pub async fn github_admin_ping_hook(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_ping_hook(repo, id).await
}

#[tauri::command]
pub async fn github_admin_deliveries(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<Vec<Delivery>> {
    state.github_admin_deliveries(repo, id).await
}

#[tauri::command]
pub async fn github_admin_redeliver(
    state: State<'_, App>,
    repo: String,
    hook_id: u64,
    delivery_id: u64,
) -> CommandResult<()> {
    state
        .github_admin_redeliver(repo, hook_id, delivery_id)
        .await
}

#[tauri::command]
pub async fn github_admin_deploy_keys(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<Vec<DeployKey>> {
    state.github_admin_deploy_keys(repo).await
}

#[tauri::command]
pub async fn github_admin_add_deploy_key(
    state: State<'_, App>,
    repo: String,
    title: String,
    key: String,
    read_only: bool,
) -> CommandResult<CreatedId> {
    state
        .github_admin_add_deploy_key(repo, title, key, read_only)
        .await
}

#[tauri::command]
pub async fn github_admin_delete_deploy_key(
    state: State<'_, App>,
    repo: String,
    id: u64,
) -> CommandResult<()> {
    state.github_admin_delete_deploy_key(repo, id).await
}

#[tauri::command]
pub async fn github_admin_repo_settings(
    state: State<'_, App>,
    repo: String,
) -> CommandResult<RepoSettings> {
    state.github_admin_repo_settings(repo).await
}

#[tauri::command]
pub async fn github_admin_update_repo(
    state: State<'_, App>,
    repo: String,
    changes: RepoChanges,
) -> CommandResult<RepoSettings> {
    state.github_admin_update_repo(repo, changes).await
}

#[tauri::command]
pub async fn github_admin_set_topics(
    state: State<'_, App>,
    repo: String,
    topics: Vec<String>,
) -> CommandResult<()> {
    state.github_admin_set_topics(repo, topics).await
}

#[tauri::command]
pub async fn github_admin_archive(state: State<'_, App>, repo: String) -> CommandResult<()> {
    state.github_admin_archive(repo).await
}
