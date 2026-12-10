use std::io;
use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use crate::vault::Vault;

// Commands waiting for the vault thread before callers wait to enqueue.
const QUEUE_LEN: usize = 64;

// How often an open vault re-runs the 30-day Bin purge that opening runs.
const PURGE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

type Task = Box<dyn FnOnce(&mut Option<Vault>) + Send>;

// No vault is open, or the vault thread has stopped, so nothing can run on it.
#[derive(Debug)]
pub struct VaultGone;

// Owns an open vault on one thread; callers queue work to it in order (docs/03 §2). With
// no vault open (none could open at launch), work for a vault fails with VaultGone.
// The desktop app holds one, the server one per hosted vault.
pub struct VaultService {
    tasks: Option<mpsc::Sender<Task>>,
    owner: Option<JoinHandle<()>>,
    // Dropping it wakes the purge timer to stop.
    stop_purges: Option<std_mpsc::Sender<()>>,
    purges: Option<JoinHandle<()>>,
}

impl VaultService {
    pub fn start(vault: Option<Vault>) -> io::Result<Self> {
        Self::start_purging_every(vault, PURGE_EVERY)
    }

    pub(crate) fn start_purging_every(vault: Option<Vault>, every: Duration) -> io::Result<Self> {
        let (tasks, mut queue) = mpsc::channel::<Task>(QUEUE_LEN);
        let owner = thread::Builder::new()
            .name("vault".to_owned())
            .spawn(move || {
                let mut vault = vault;
                while let Some(task) = queue.blocking_recv() {
                    task(&mut vault);
                }
            })?;
        let (stop_purges, stopped) = std_mpsc::channel();
        let queue = tasks.downgrade();
        let purges = thread::Builder::new()
            .name("vault-purge".to_owned())
            .spawn(move || purge_until_stopped(&queue, &stopped, every))?;
        Ok(Self {
            tasks: Some(tasks),
            owner: Some(owner),
            stop_purges: Some(stop_purges),
            purges: Some(purges),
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
        enqueue(self.tasks.as_ref().ok_or(VaultGone)?, work).await
    }

    // A handle queueing to the same thread, for callers outside the app's state (the agent
    // endpoint). It doesn't keep the thread alive, so closing the app still stops it.
    pub fn queue(&self) -> VaultQueue {
        VaultQueue {
            tasks: self.tasks.as_ref().map(mpsc::Sender::downgrade),
        }
    }
}

#[derive(Clone)]
pub struct VaultQueue {
    tasks: Option<mpsc::WeakSender<Task>>,
}

impl VaultQueue {
    // As `VaultService::run`: on whichever vault is open when the work's turn comes.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Vault) -> T + Send + 'static,
    ) -> Result<T, VaultGone> {
        let tasks = self
            .tasks
            .as_ref()
            .and_then(mpsc::WeakSender::upgrade)
            .ok_or(VaultGone)?;
        enqueue(&tasks, |open| open.as_mut().map(work))
            .await?
            .ok_or(VaultGone)
    }
}

async fn enqueue<T: Send + 'static>(
    tasks: &mpsc::Sender<Task>,
    work: impl FnOnce(&mut Option<Vault>) -> T + Send + 'static,
) -> Result<T, VaultGone> {
    let (reply, result) = oneshot::channel();
    let task: Task = Box::new(move |vault| {
        let _ = reply.send(work(vault));
    });
    tasks.send(task).await.map_err(|_| VaultGone)?;
    result.await.map_err(|_| VaultGone)
}

// Queues the Bin purge on whichever vault is open, every `every`, until `stopped` hangs up.
fn purge_until_stopped(
    queue: &mpsc::WeakSender<Task>,
    stopped: &std_mpsc::Receiver<()>,
    every: Duration,
) {
    while let Err(std_mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(every) {
        let Some(tasks) = queue.upgrade() else {
            return;
        };
        let purge: Task = Box::new(|open| {
            if let Some(vault) = open
                && let Err(error) = vault.purge_bin()
            {
                eprintln!("Couldn't empty old pages from the Bin: {error}");
            }
        });
        if tasks.blocking_send(purge).is_err() {
            return;
        }
    }
}

impl Drop for VaultService {
    // Stops the purge timer, finishes queued work, then closes the vault so its workers
    // stop cleanly.
    fn drop(&mut self) {
        drop(self.stop_purges.take());
        if let Some(purges) = self.purges.take() {
            let _ = purges.join();
        }
        drop(self.tasks.take());
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::notes::actor::{Actor, ActorKind};
    use crate::notes::path::VaultPath;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn work_waits_for_a_vault_and_a_switch_fills_the_slot() {
        let dir = tempfile::tempdir().unwrap();
        let service = VaultService::start(None).unwrap();
        block_on(async {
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

    #[test]
    fn a_queue_follows_the_open_vault_and_stops_with_the_service() {
        let service = VaultService::start(None).unwrap();
        let queue = service.queue();
        let root = |queue: VaultQueue| block_on(queue.run(|vault| vault.root().to_path_buf()));
        assert!(root(queue.clone()).is_err());
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), cache.path()).unwrap();
        block_on(service.with_slot(move |open| open.replace(vault))).unwrap();
        let canonical = std::fs::canonicalize(dir.path()).unwrap();
        assert_eq!(root(queue.clone()).unwrap(), canonical);
        // Dropping the service joins its thread: the queue holds it open no longer.
        drop(service);
        assert!(root(queue).is_err());
    }

    // Saves and bins `path`, binned `days_ago`.
    fn bin_aged(vault: &mut Vault, path: &str, days_ago: i64) {
        let human = Actor::new("me", ActorKind::Human);
        let path = VaultPath::parse(path).unwrap();
        let rev = vault
            .save(&path, b"---\ntitle: T\n---\nBody\n", None, &human)
            .unwrap();
        vault.bin_page(&path, &rev, &human).unwrap();
        let conn = vault.writer().unwrap().state().conn();
        conn.execute(
            "UPDATE bin SET binned_at = binned_at - ?1 WHERE path = ?2",
            rusqlite::params![days_ago * 24 * 60 * 60, path.as_str()],
        )
        .unwrap();
    }

    #[test]
    fn an_open_vault_empties_pages_binned_over_30_days_ago_on_its_timer() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path(), cache.path()).unwrap();
        bin_aged(&mut vault, "old.md", 31);
        bin_aged(&mut vault, "new.md", 29);
        let service =
            VaultService::start_purging_every(Some(vault), Duration::from_millis(10)).unwrap();
        let binned = || {
            let entries = block_on(service.run(|vault| vault.bin_entries().unwrap())).unwrap();
            let paths = entries.iter().flat_map(|entry| &entry.pages);
            paths
                .map(|page| page.path.as_str().to_owned())
                .collect::<Vec<_>>()
        };

        let deadline = Instant::now() + Duration::from_secs(5);
        while binned().len() > 1 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(binned(), ["new.md"]);
    }

    #[test]
    fn closing_doesnt_wait_for_the_next_purge() {
        let service = VaultService::start(None).unwrap();
        let started = Instant::now();
        drop(service);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
