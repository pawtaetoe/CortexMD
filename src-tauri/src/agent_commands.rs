use app_core::agent_endpoint::AgentInfo;
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn agent_access_info(state: State<'_, App>) -> CommandResult<AgentInfo> {
    state.agent_access_info().await
}

#[tauri::command]
pub async fn set_agent_access(state: State<'_, App>, enabled: bool) -> CommandResult<AgentInfo> {
    state.set_agent_access(enabled).await
}

#[tauri::command]
pub async fn set_agent_port(state: State<'_, App>, port: u16) -> CommandResult<AgentInfo> {
    state.set_agent_port(port).await
}

#[tauri::command]
pub async fn new_agent_token(state: State<'_, App>) -> CommandResult<AgentInfo> {
    state.new_agent_token().await
}

#[tauri::command]
pub async fn agent_mcp_config(state: State<'_, App>) -> CommandResult<String> {
    state.agent_mcp_config().await
}
