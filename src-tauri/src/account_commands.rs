// Settings → Account, Devices, Agent tokens and People (docs/03 §4, docs/06 §3, §4).

use app_core::account_commands::*;
use app_core::server_commands::ServerInfo;
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn server_me(state: State<'_, App>) -> CommandResult<Me> {
    state.server_me().await
}

#[tauri::command]
pub async fn server_devices(state: State<'_, App>) -> CommandResult<Vec<Device>> {
    state.server_devices().await
}

#[tauri::command]
pub async fn server_revoke_device(
    state: State<'_, App>,
    device_id: String,
) -> CommandResult<Option<ServerInfo>> {
    state.server_revoke_device(device_id).await
}

#[tauri::command]
pub async fn server_device_code(state: State<'_, App>) -> CommandResult<DeviceCode> {
    state.server_device_code().await
}

#[tauri::command]
pub async fn server_agent_tokens(state: State<'_, App>) -> CommandResult<Vec<AgentToken>> {
    state.server_agent_tokens().await
}

#[tauri::command]
pub async fn server_create_agent_token(
    state: State<'_, App>,
    name: String,
) -> CommandResult<NewAgentToken> {
    state.server_create_agent_token(name).await
}

#[tauri::command]
pub async fn server_revoke_agent_token(state: State<'_, App>, id: String) -> CommandResult<()> {
    state.server_revoke_agent_token(id).await
}

#[tauri::command]
pub async fn server_people(state: State<'_, App>) -> CommandResult<Vec<Person>> {
    state.server_people().await
}

#[tauri::command]
pub async fn server_invite_person(
    state: State<'_, App>,
    name: String,
    email: String,
) -> CommandResult<Invite> {
    state.server_invite_person(name, email).await
}

#[tauri::command]
pub async fn server_reinvite_person(state: State<'_, App>, user: String) -> CommandResult<Invite> {
    state.server_reinvite_person(user).await
}

#[tauri::command]
pub async fn server_promote_person(state: State<'_, App>, user: String) -> CommandResult<()> {
    state.server_promote_person(user).await
}

#[tauri::command]
pub async fn server_remove_person(state: State<'_, App>, user: String) -> CommandResult<()> {
    state.server_remove_person(user).await
}
