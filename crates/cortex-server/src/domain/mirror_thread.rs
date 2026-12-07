// A GitHub mirror owned by one thread, as `VaultService` owns a vault: tasks run in order,
// and the blocking HTTP client is made, used and dropped off the async runtime.

use std::thread;

use cortex_mcp::{MirrorTask, MirrorUnavailable};
use github_sync::Mirror;
use tokio::sync::{mpsc, oneshot};

// Tasks waiting for the mirror thread before callers wait to enqueue.
const QUEUE_LEN: usize = 64;

// Dropping it closes the queue; the thread ends after the task it is running.
pub struct MirrorThread {
    tasks: mpsc::Sender<MirrorTask>,
}

impl MirrorThread {
    // Opens the mirror with `open` on a new thread, or fails as `open` does.
    pub async fn start(
        open: impl FnOnce() -> github_sync::Result<Mirror> + Send + 'static,
    ) -> Result<Self, MirrorOpenError> {
        let (tasks, mut queue) = mpsc::channel::<MirrorTask>(QUEUE_LEN);
        let (opened, result) = oneshot::channel();
        thread::Builder::new()
            .name("github-mirror".to_owned())
            .spawn(move || {
                let mut mirror = match open() {
                    Ok(mirror) => mirror,
                    Err(error) => {
                        let _ = opened.send(Err(MirrorOpenError::Mirror(error)));
                        return;
                    }
                };
                let _ = opened.send(Ok(()));
                while let Some(task) = queue.blocking_recv() {
                    task(&mut mirror);
                }
            })
            .map_err(MirrorOpenError::Thread)?;
        result.await.map_err(|_| MirrorOpenError::Gone)??;
        Ok(Self { tasks })
    }

    // Runs `work` on the mirror after the tasks queued before it.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Mirror) -> T + Send + 'static,
    ) -> Result<T, MirrorUnavailable> {
        let (reply, result) = oneshot::channel();
        let task: MirrorTask = Box::new(move |mirror| {
            let _ = reply.send(work(mirror));
        });
        self.tasks.send(task).await.map_err(|_| MirrorUnavailable)?;
        result.await.map_err(|_| MirrorUnavailable)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MirrorOpenError {
    #[error("the GitHub mirror didn't open: {0}")]
    Mirror(github_sync::Error),
    #[error("the GitHub mirror thread didn't start: {0}")]
    Thread(std::io::Error),
    #[error("the GitHub mirror thread stopped while opening")]
    Gone,
}
