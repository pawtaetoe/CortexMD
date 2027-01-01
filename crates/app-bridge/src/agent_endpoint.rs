// The local MCP endpoint behind Settings → Advanced → Agent access (api/agents.rs). It is
// desktop only (docs/02 §6, Not on Mobile), so a phone build reports it off and refuses
// changes instead of calling app-core methods its build leaves out.

use std::sync::Arc;

use app_core::App;

use crate::api::agents::{AgentAccess, ClaudeConnected};
use crate::api::app::BridgeError;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod platform {
    use super::*;
    use crate::core_calls::{on_runtime, typed};

    pub(crate) async fn access(app: Arc<App>) -> Result<AgentAccess, BridgeError> {
        on_runtime(async move { typed(app.agent_access_info().await?) }).await
    }

    pub(crate) async fn set_enabled(
        app: Arc<App>,
        enabled: bool,
    ) -> Result<AgentAccess, BridgeError> {
        on_runtime(async move { typed(app.set_agent_access(enabled).await?) }).await
    }

    pub(crate) async fn set_port(app: Arc<App>, port: u16) -> Result<AgentAccess, BridgeError> {
        on_runtime(async move { typed(app.set_agent_port(port).await?) }).await
    }

    pub(crate) async fn new_token(app: Arc<App>) -> Result<AgentAccess, BridgeError> {
        on_runtime(async move { typed(app.new_agent_token().await?) }).await
    }

    pub(crate) async fn mcp_config(app: Arc<App>) -> Result<String, BridgeError> {
        on_runtime(async move { Ok(app.agent_mcp_config().await?) }).await
    }

    pub(crate) async fn connect_claude_code(
        app: Arc<App>,
        device_name: String,
    ) -> Result<ClaudeConnected, BridgeError> {
        on_runtime(async move { typed(app.connect_claude_code(device_name).await?) }).await
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod platform {
    use super::*;

    fn not_on_phone() -> BridgeError {
        BridgeError {
            code: "NOT_ON_PHONE".to_owned(),
            message: "Agent access works on a computer, not on a phone.".to_owned(),
        }
    }

    pub(crate) async fn access(_app: Arc<App>) -> Result<AgentAccess, BridgeError> {
        Ok(AgentAccess {
            enabled: false,
            port: 0,
            status: "off".to_owned(),
            token_saved: false,
        })
    }

    pub(crate) async fn set_enabled(
        _app: Arc<App>,
        _enabled: bool,
    ) -> Result<AgentAccess, BridgeError> {
        Err(not_on_phone())
    }

    pub(crate) async fn set_port(_app: Arc<App>, _port: u16) -> Result<AgentAccess, BridgeError> {
        Err(not_on_phone())
    }

    pub(crate) async fn new_token(_app: Arc<App>) -> Result<AgentAccess, BridgeError> {
        Err(not_on_phone())
    }

    pub(crate) async fn mcp_config(_app: Arc<App>) -> Result<String, BridgeError> {
        Err(not_on_phone())
    }

    pub(crate) async fn connect_claude_code(
        _app: Arc<App>,
        _device_name: String,
    ) -> Result<ClaudeConnected, BridgeError> {
        Err(not_on_phone())
    }
}

pub(crate) use platform::*;
