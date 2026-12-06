use std::io;
use std::thread::{self, JoinHandle};

use tokio::sync::{mpsc, oneshot};
use vault_core::Vault;

// Commands waiting for the vault thread before callers wait to enqueue.
const QUEUE_LEN: usize = 64;

type Task = Box<dyn FnOnce(&mut Option<Vault>) + Send>;

// No vault is open, or the vault thread has stopped, so nothing can run on it.
#[derive(Debug)]
pub struct VaultGone;

// Owns the open vault on one thread; commands queue work to it in order (docs/03 §2). With
// no vault open (none could open at launch), work for a vault fails with VaultGone.
pub struct VaultService {
    tasks: Option<mpsc::Sender<Task>>,
    owner: Option<JoinHandle<()>>,
}

impl VaultService {
    pub fn start(vault: Option<Vault>) -> io::Result<Self> {
        let (tasks, mut queue) = mpsc::channel::<Task>(QUEUE_LEN);
        let owner = thread::Builder::new()
            .name("vault".to_owned())
            .spawn(move || {
                let mut vault = vault;
                while let Some(task) = queue.blocking_recv() {
                    task(&mut vault);
                }
            })?;
        Ok(Self {
            tasks: Some(tasks),
            owner: Some(owner),
        })
    }

    // Runs `work` on the open vault and returns its result.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Vault) -> T + Send + 'static,
    ) -> Result<T, VaultGone> {
        self.with_slot(|open| open.as_mut().map(work))
            .await?
            .ok_or(VaultGone)
    }

    // Runs `work` on the thread's vault slot, empty while no vault is open; switching
    // vaults swaps what it holds.
    pub async fn with_slot<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Option<Vault>) -> T + Send + 'static,
    ) -> Result<T, VaultGone> {
        let tasks = self.tasks.as_ref().ok_or(VaultGone)?;
        let (reply, result) = oneshot::channel();
        let task: Task = Box::new(move |vault| {
            let _ = reply.send(work(vault));
        });
        tasks.send(task).await.map_err(|_| VaultGone)?;
        result.await.map_err(|_| VaultGone)
    }
}

impl Drop for VaultService {
    // Finishes queued work, then closes the vault so its workers stop cleanly.
    fn drop(&mut self) {
        drop(self.tasks.take());
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_waits_for_a_vault_and_a_switch_fills_the_slot() {
        let dir = tempfile::tempdir().unwrap();
        let service = VaultService::start(None).unwrap();
        tauri::async_runtime::block_on(async {
            assert!(
                service
                    .run(|vault| vault.root().to_path_buf())
                    .await
                    .is_err()
            );
            let cache = tempfile::tempdir().unwrap();
            let vault = Vault::open(dir.path(), cache.path()).unwrap();
            let left = service.with_slot(move |open| open.replace(vault)).await;
            assert!(left.unwrap().is_none());
            let root = service.run(|vault| vault.root().to_path_buf()).await;
            assert_eq!(root.unwrap(), std::fs::canonicalize(dir.path()).unwrap());
        });
    }
}
