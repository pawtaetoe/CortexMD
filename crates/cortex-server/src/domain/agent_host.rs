// What an agent token reaches through `/mcp` (docs/06 §4): its user's personal vault with
// paths as they are, and each of their spaces whose agent access isn't `none` under
// `@<slug>/`. A space agents may only read, or one the user only views, is served
// read-only. Access is read afresh on every call, so a membership change applies at once.

use std::sync::Arc;

use cortex_mcp::VaultUnavailable;
use cortex_mcp::{HostFuture, Side, SidesFuture, VaultHost as McpVaultHost, VaultTask};

use crate::db::users::UserRow;
use crate::domain::directory::{AgentAccess, Directory, VaultAccess};
use crate::domain::vault_host::VaultHost;

pub struct AgentVaults {
    user: UserRow,
    directory: Arc<Directory>,
    vaults: Arc<VaultHost>,
}

impl AgentVaults {
    pub fn new(user: UserRow, directory: Arc<Directory>, vaults: Arc<VaultHost>) -> Self {
        Self {
            user,
            directory,
            vaults,
        }
    }

    // The user's vaults their agents may reach, each with the prefix that names it.
    async fn served(&self) -> Vec<(String, VaultAccess)> {
        let directory = Arc::clone(&self.directory);
        let user = self.user.clone();
        let vaults = match tokio::task::spawn_blocking(move || directory.vaults_of(&user)).await {
            Ok(Ok(vaults)) => vaults,
            Ok(Err(error)) => {
                tracing::error!(%error, "Couldn't read an agent's vaults");
                return Vec::new();
            }
            Err(error) => {
                tracing::error!(%error, "Agent vault lookup stopped");
                return Vec::new();
            }
        };
        vaults
            .into_iter()
            .filter(|access| access.agent_access != AgentAccess::None)
            .map(|access| (prefix(&access), access))
            .collect()
    }
}

// `@<slug>/` for a space, nothing for the personal vault.
pub fn prefix(access: &VaultAccess) -> String {
    access
        .slug
        .as_ref()
        .map_or_else(String::new, |slug| format!("@{slug}/"))
}

impl McpVaultHost for AgentVaults {
    // The personal vault first, so a capture goes there.
    fn sides(&self) -> SidesFuture<'_> {
        Box::pin(async move {
            self.served()
                .await
                .into_iter()
                .enumerate()
                .map(|(key, (prefix, access))| Side {
                    prefix,
                    key: u8::try_from(key).unwrap_or(u8::MAX),
                    writable: access.agents_write(),
                })
                .collect()
        })
    }

    // Found again by prefix, so a side whose access has gone since never runs.
    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            let served = self.served().await;
            let (_, access) = served
                .into_iter()
                .find(|(prefix, _)| *prefix == side.prefix)
                .ok_or(VaultUnavailable)?;
            let vault = self
                .vaults
                .get_or_open(&access.vault_id)
                .await
                .ok_or(VaultUnavailable)?;
            vault
                .service
                .queue()
                .run(task)
                .await
                .map_err(|_| VaultUnavailable)
        })
    }
}
