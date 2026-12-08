// Settings → Agent access (docs/03 §4): the local MCP endpoint's switch, port and token.
use vault_core::ErrorCode;

use crate::App;
use crate::agent_endpoint::{AgentInfo, MIN_PORT};
use crate::commands::{CommandError, CommandResult};

impl App {
    pub async fn agent_access_info(&self) -> CommandResult<AgentInfo> {
        Ok(self.agents.info().await)
    }

    pub async fn set_agent_access(&self, enabled: bool) -> CommandResult<AgentInfo> {
        self.agents
            .set_enabled(enabled)
            .await
            .map_err(CommandError::internal)
    }

    pub async fn set_agent_port(&self, port: u16) -> CommandResult<AgentInfo> {
        if port < MIN_PORT {
            let message = format!("Choose a port from {MIN_PORT} to 65535.");
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
        self.agents
            .set_port(port)
            .await
            .map_err(CommandError::internal)
    }

    pub async fn new_agent_token(&self) -> CommandResult<AgentInfo> {
        Ok(self.agents.renew_token().await)
    }

    // The JSON an MCP client such as Claude Code takes, with the token; only for the clipboard.
    pub async fn agent_mcp_config(&self) -> CommandResult<String> {
        Ok(self.agents.mcp_config().await)
    }
}
