use std::sync::Arc;

use cortex_mcp::{HostFuture, VaultHost, VaultTask, VaultUnavailable};

use crate::vault_service::VaultQueue;

// Told the paths an agent's tool call wrote, moved or deleted.
pub type Changed = Arc<dyn Fn(Vec<String>) + Send + Sync>;

// The agent tools' way to the vault: the app's own vault thread, so agent and UI writes
// share one serialized VaultWriter, and calls follow a vault switch (docs/02 §6).
pub struct AppVaultHost {
    vault: VaultQueue,
    changed: Changed,
}

impl AppVaultHost {
    pub fn new(vault: VaultQueue, changed: Changed) -> Self {
        Self { vault, changed }
    }
}

impl VaultHost for AppVaultHost {
    fn run(&self, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            let ((), written) = self
                .vault
                .run(move |vault| vault.tracking_commits(task))
                .await
                .map_err(|_| VaultUnavailable)?;
            // The window hears of agent edits as of another app's, so open notes refresh.
            if !written.is_empty() {
                (self.changed)(written);
            }
            Ok(())
        })
    }
}
