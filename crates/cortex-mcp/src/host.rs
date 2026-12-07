use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use vault_core::{Vault, VaultQueue};

// Work for the vault a tool call acts on.
pub type VaultTask = Box<dyn FnOnce(&mut Vault) + Send>;

pub type HostFuture<'a> = Pin<Box<dyn Future<Output = Result<(), VaultUnavailable>> + Send + 'a>>;

// No vault is open, or its owner has stopped, so the task never ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultUnavailable;

// Resolves the vault a tool call acts on and runs work on it one task at a time, so
// concurrent calls serialize. The server and the desktop app each supply their own: the
// app routes tasks to the thread owning its open vault.
pub trait VaultHost: Send + Sync + 'static {
    // Resolves once `task` has run, or with VaultUnavailable if it never will.
    fn run(&self, task: VaultTask) -> HostFuture<'_>;
}

// A vault's own thread (`VaultService`), so tool calls share its one writer.
impl VaultHost for VaultQueue {
    fn run(&self, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            VaultQueue::run(self, task)
                .await
                .map_err(|_| VaultUnavailable)
        })
    }
}

// One vault behind a lock, each task on Tokio's blocking pool.
#[derive(Clone)]
pub struct SharedVault {
    vault: Arc<Mutex<Vault>>,
}

impl SharedVault {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault: Arc::new(Mutex::new(vault)),
        }
    }
}

impl VaultHost for SharedVault {
    fn run(&self, task: VaultTask) -> HostFuture<'_> {
        let vault = Arc::clone(&self.vault);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                // A panicking task leaves no half-written file: every commit is atomic.
                let mut vault = vault.lock().unwrap_or_else(PoisonError::into_inner);
                task(&mut vault);
            })
            .await
            .map_err(|_| VaultUnavailable)
        })
    }
}
