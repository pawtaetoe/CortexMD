// Settings → Agent access (docs/03 §4): the local MCP endpoint's switch, port and token.
use vault_core::ErrorCode;

use crate::App;
use crate::agent_endpoint::{AgentInfo, MIN_PORT, OldTokenKept};
use crate::commands::{CommandError, CommandResult};

const OLD_TOKEN_KEPT: &str = "Made a new token, but this computer’s password store still holds the old one, so it would work again after a restart. Try New token again.";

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
        self.agents
            .renew_token()
            .await
            .map_err(|OldTokenKept| CommandError::new(ErrorCode::Internal, OLD_TOKEN_KEPT))
    }

    // The JSON an MCP client such as Claude Code takes, with the token; only for the clipboard.
    pub async fn agent_mcp_config(&self) -> CommandResult<String> {
        Ok(self.agents.mcp_config().await)
    }
}
