// MCP tool handlers over `vault-core` (docs/02 §3), mounted unchanged by the server's
// `/mcp` route and the desktop app's loopback endpoint. Authentication is the mounting
// side's job.
mod bin;
mod builders;
mod clock;
mod folder_view;
mod github;
mod github_host;
mod guest;
mod host;
pub mod links;
mod params;
mod properties;
mod reply;
mod server;

use rmcp::transport::streamable_http_server::StreamableHttpService;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;

pub use clock::{Clock, LocalMinute, SystemClock};
pub use github_host::{GitHubHost, MirrorFuture, MirrorTask, MirrorUnavailable};
pub use host::{
    GuestLens, HostFuture, LensTask, SharedVault, Side, SidesFuture, VaultHost, VaultTask,
    VaultUnavailable,
};
pub use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
pub use server::{AgentIdentity, CortexMcp};

// The tools served over Streamable HTTP, holding their sessions.
pub type McpHttpService = StreamableHttpService<CortexMcp, LocalSessionManager>;

// The tools as a Streamable-HTTP tower service, mounted in one line:
// `Router::new().route_service("/mcp", streamable_http_service(server, config))`.
// `config` carries the mounting side's allowed hosts and origins.
pub fn streamable_http_service(
    server: CortexMcp,
    config: StreamableHttpServerConfig,
) -> McpHttpService {
    StreamableHttpService::new(move || Ok(server.clone()), Default::default(), config)
}
