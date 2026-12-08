use app_core::server_commands::*;
use app_core::sync_runner::SyncStatus;
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn server_info(state: State<'_, App>) -> CommandResult<ServerInfo> {
    state.server_info().await
}

#[tauri::command]
pub async fn set_server(
    state: State<'_, App>,
    enabled: bool,
    url: Option<String>,
) -> CommandResult<ServerInfo> {
    state.set_server(enabled, url).await
}

#[tauri::command]
pub async fn pair_server(
    state: State<'_, App>,
    code: String,
    device_name: String,
) -> CommandResult<ServerInfo> {
    state.pair_server(code, device_name).await
}

#[tauri::command]
pub async fn join_server(
    state: State<'_, App>,
    url: String,
    code: String,
    device_name: String,
) -> CommandResult<ServerInfo> {
    state.join_server(url, code, device_name).await
}

#[tauri::command]
pub async fn server_sign_in(
    state: State<'_, App>,
    url: String,
    email: String,
) -> CommandResult<()> {
    state.server_sign_in(url, email).await
}

#[tauri::command]
pub async fn server_status(state: State<'_, App>) -> CommandResult<SyncStatus> {
    state.server_status().await
}

#[tauri::command]
pub async fn sync_now(state: State<'_, App>) -> CommandResult<SyncStatus> {
    state.sync_now().await
}
