// Settings → Advanced → Agent access (docs/02 §6; React's AgentAccessSettings): the local
// MCP endpoint agents on this device use, its switch, port and status, the client config to
// copy, and a new token; and connecting Claude Code to the signed-in server.

use std::sync::Arc;

use serde::Deserialize;

use crate::agent_endpoint as endpoint;
use crate::api::app::{BridgeError, CortexApp};

// The endpoint as Settings shows it: `status` is `off`, `running`, `portInUse` or `failed`;
// `token_saved` false when the token lasts this session only.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    pub enabled: bool,
    pub port: u16,
    pub status: String,
    pub token_saved: bool,
}

// `old_token_kept`: the token an earlier press made still works, as it couldn't be revoked.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeConnected {
    pub old_token_kept: bool,
}

impl CortexApp {
    pub async fn agent_access(&self) -> Result<AgentAccess, BridgeError> {
        endpoint::access(Arc::clone(&self.app)).await
    }

    pub async fn set_agent_access(&self, enabled: bool) -> Result<AgentAccess, BridgeError> {
        endpoint::set_enabled(Arc::clone(&self.app), enabled).await
    }

    pub async fn set_agent_port(&self, port: u16) -> Result<AgentAccess, BridgeError> {
        endpoint::set_port(Arc::clone(&self.app), port).await
    }

    // A new token; agents need the MCP config copied again.
    pub async fn new_agent_token(&self) -> Result<AgentAccess, BridgeError> {
        endpoint::new_token(Arc::clone(&self.app)).await
    }

    // The MCP client config, with the endpoint's address and token, to paste into an agent.
    pub async fn agent_mcp_config(&self) -> Result<String, BridgeError> {
        endpoint::mcp_config(Arc::clone(&self.app)).await
    }

    // Gives Claude Code the signed-in server's `/mcp` with a new agent token named for this device.
    pub async fn connect_claude_code(
        &self,
        device_name: String,
    ) -> Result<ClaudeConnected, BridgeError> {
        endpoint::connect_claude_code(Arc::clone(&self.app), device_name).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn the_isolated_app_reports_the_endpoint_off_and_refuses_a_low_port() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (access, refused, config) = runtime().block_on(async {
            (
                app.agent_access().await.unwrap(),
                app.set_agent_port(80).await.unwrap_err(),
                app.agent_mcp_config().await.unwrap(),
            )
        });
        assert_eq!(access.status, "off");
        assert!(refused.message.contains("1024"), "{}", refused.message);
        assert!(
            config.contains("cortexmd") || config.contains("mcp"),
            "{config}"
        );
    }
}
