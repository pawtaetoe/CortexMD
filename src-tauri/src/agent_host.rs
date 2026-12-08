use std::sync::Arc;

use cortex_mcp::{HostFuture, Side, SidesFuture, VaultHost, VaultTask, VaultUnavailable};
use vault_core::VaultQueue;

use crate::sides::Side as AppSide;

// Told the paths an agent's tool call wrote, moved or deleted, as the webview names them.
pub type Changed = Arc<dyn Fn(Vec<String>) + Send + Sync>;

// Local's paths while the Server side is open, which then takes the unprefixed ones as on
// the server's own endpoint (docs/02 §6, Sides Served).
const LOCAL_PREFIX: &str = "@local/";

const LOCAL: u8 = 0;
const SERVER: u8 = 1;

// The agent tools' way to the vaults: the app's own vault threads, so agent and UI writes
// share one serialized VaultWriter per side, and calls follow a vault switch (docs/02 §6).
pub struct AppVaultHost {
    local: VaultQueue,
    server: VaultQueue,
    changed: Changed,
}

impl AppVaultHost {
    pub fn new(local: VaultQueue, server: VaultQueue, changed: Changed) -> Self {
        Self {
            local,
            server,
            changed,
        }
    }
}

impl VaultHost for AppVaultHost {
    // Server first while open, so writes no path addresses go where they sync.
    fn sides(&self) -> SidesFuture<'_> {
        Box::pin(async move {
            let local = |prefix: &str| Side {
                prefix: prefix.to_owned(),
                key: LOCAL,
                writable: true,
            };
            if self.server.run(|_| ()).await.is_ok() {
                let server = Side {
                    prefix: String::new(),
                    key: SERVER,
                    writable: true,
                };
                vec![server, local(LOCAL_PREFIX)]
            } else {
                vec![local("")]
            }
        })
    }

    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        let (queue, app_side) = match side.key {
            SERVER => (&self.server, AppSide::Server),
            _ => (&self.local, AppSide::Local),
        };
        Box::pin(async move {
            let ((), written) = queue
                .run(move |vault| vault.tracking_commits(task))
                .await
                .map_err(|_| VaultUnavailable)?;
            // The window hears of agent edits as of another app's, so open notes refresh.
            if !written.is_empty() {
                let named = written.iter().map(|path| app_side.qualify(path)).collect();
                (self.changed)(named);
            }
            Ok(())
        })
    }
}
