// Settings → Agent access (docs/03 §4): the local MCP endpoint's switch, port and token.

use tauri::State;
use vault_core::ErrorCode;

use crate::AppState;
use crate::agent_endpoint::{AgentInfo, MIN_PORT};
use crate::commands::{CommandError, CommandResult};

#[tauri::command]
pub async fn agent_access_info(state: State<'_, AppState>) -> CommandResult<AgentInfo> {
    Ok(state.agents.info().await)
}

#[tauri::command]
pub async fn set_agent_access(
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<AgentInfo> {
    state
        .agents
        .set_enabled(enabled)
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn set_agent_port(state: State<'_, AppState>, port: u16) -> CommandResult<AgentInfo> {
    if port < MIN_PORT {
        let message = format!("Choose a port from {MIN_PORT} to 65535.");
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    state
        .agents
        .set_port(port)
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn new_agent_token(state: State<'_, AppState>) -> CommandResult<AgentInfo> {
    Ok(state.agents.renew_token().await)
}

// The JSON an MCP client such as Claude Code takes, with the token; only for the clipboard.
#[tauri::command]
pub async fn agent_mcp_config(state: State<'_, AppState>) -> CommandResult<String> {
    Ok(state.agents.mcp_config().await)
}
