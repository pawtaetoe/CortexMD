use std::io;
use std::thread::{self, JoinHandle};

use tokio::sync::{mpsc, oneshot};
use vault_core::Vault;

// Commands waiting for the vault thread before callers wait to enqueue.
const QUEUE_LEN: usize = 64;

type Task = Box<dyn FnOnce(&mut Vault) + Send>;

// The vault thread has stopped, so nothing can run on it.
#[derive(Debug)]
pub struct VaultGone;

// Owns the open vault on one thread; commands queue work to it in order (docs/03 §2).
pub struct VaultService {
    tasks: Option<mpsc::Sender<Task>>,
    owner: Option<JoinHandle<()>>,
}

impl VaultService {
    pub fn start(vault: Vault) -> io::Result<Self> {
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

    // Runs `work` on the vault thread and returns its result.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Vault) -> T + Send + 'static,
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
