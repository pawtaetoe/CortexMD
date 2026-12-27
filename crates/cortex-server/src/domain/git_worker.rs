// One Git auto-commit worker per vault (docs/02 §5): commits 5 minutes after the last
// write, or 30 minutes after the first uncommitted one under steady writes, as the users and
// agents whose writes it holds, then pushes to the backup remote, retrying with backoff up
// to an hour and warning on `/api/v1/events` until a push works.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};
use vault_core::{Committed, VaultService};

use crate::db::users::UserRow;
use crate::domain::directory::Directory;
use crate::domain::events::{EventBus, ServerEvent};
use crate::domain::git::Git;
use crate::domain::staging::{Author, stage_and_commit};

// Commit notices waiting for the worker; past this the writer's notice is dropped and the
// change is committed as the vault owner's.
pub const NOTICE_QUEUE: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub struct WorkerSettings {
    // Quiet time after the last write before committing.
    pub debounce: Duration,
    // Longest wait after the first uncommitted write, so steady writes still get committed.
    pub max_wait: Duration,
    // First wait before retrying a failed push; it doubles up to `retry_max`.
    pub retry_first: Duration,
    pub retry_max: Duration,
    pub push_timeout: Duration,
}

impl Default for WorkerSettings {
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(5 * 60),
            max_wait: Duration::from_secs(30 * 60),
            retry_first: Duration::from_secs(30),
            retry_max: Duration::from_secs(60 * 60),
            push_timeout: Duration::from_secs(120),
        }
    }
}

// What a worker needs from the server.
pub struct WorkerContext {
    pub vault_id: String,
    pub root: PathBuf,
    pub owner: UserRow,
    pub service: Arc<VaultService>,
    pub git: Arc<Git>,
    pub directory: Arc<Directory>,
    pub events: EventBus,
    pub settings: WorkerSettings,
}

// A running worker; `stop` commits what is pending and ends it.
pub struct GitWorker {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl GitWorker {
    // Starts the worker. Whatever changed while the server was down is committed, as the
    // owner's, one quiet time after the start.
    pub fn start(context: WorkerContext, notices: mpsc::Receiver<Committed>) -> Self {
        let (stop, stopped) = watch::channel(false);
        let worker = Worker {
            owner: Author::human(&context.owner.name),
            commit_at: Some(Instant::now() + context.settings.debounce),
            commit_by: None,
            context,
            authors: HashMap::new(),
            push_at: None,
            backoff: None,
            unpushed: true,
        };
        Self {
            stop,
            task: tokio::spawn(worker.run(notices, stopped)),
        }
    }

    pub async fn stop(self) {
        let _ = self.stop.send(true);
        if let Err(error) = self.task.await {
            tracing::error!(%error, "Git worker ended abnormally");
        }
    }
}

struct Worker {
    context: WorkerContext,
    owner: Author,
    // Each pending path's latest writer.
    authors: HashMap<String, Author>,
    commit_at: Option<Instant>,
    // `max_wait` after the first uncommitted write; later writes never move it.
    commit_by: Option<Instant>,
    push_at: Option<Instant>,
    // The current wait between failed pushes, while they fail.
    backoff: Option<Duration>,
    unpushed: bool,
}

impl Worker {
    async fn run(
        mut self,
        mut notices: mpsc::Receiver<Committed>,
        mut stopped: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                notice = notices.recv() => match notice {
                    Some(committed) => self.record(&committed),
                    None => break,
                },
                () = wait_until(self.commit_at) => {
                    self.commit().await;
                    self.push().await;
                }
                () = wait_until(self.push_at) => self.push().await,
                _ = stopped.changed() => break,
            }
        }
        // Writes since the last commit go in before the server stops; a failed push is
        // retried at the next start.
        while let Ok(committed) = notices.try_recv() {
            self.record(&committed);
        }
        if self.commit_at.is_some() {
            self.commit().await;
        }
    }

    fn record(&mut self, committed: &Committed) {
        let author = Author::of(&committed.actor);
        for path in &committed.paths {
            self.authors.insert(path.clone(), author.clone());
        }
        let now = Instant::now();
        let settings = self.context.settings;
        let commit_by = *self.commit_by.get_or_insert(now + settings.max_wait);
        self.commit_at = Some((now + settings.debounce).min(commit_by));
    }

    async fn commit(&mut self) {
        self.commit_at = None;
        self.commit_by = None;
        let authors = std::mem::take(&mut self.authors);
        let git = Arc::clone(&self.context.git);
        let owner = self.owner.clone();
        let emails = self.emails(&authors).await;
        let pending = authors.clone();
        let result = self
            .context
            .service
            .run(move |vault| {
                vault.with_git_commit(|root, deleted| {
                    stage_and_commit(&git, root, deleted, &pending, &owner, |user| {
                        emails.get(user).cloned()
                    })
                })
            })
            .await;
        let error = match result {
            Ok(Ok(Ok(commits))) => {
                self.unpushed |= commits > 0;
                return;
            }
            Ok(Ok(Err(error))) => error.to_string(),
            Ok(Err(error)) => error.to_string(),
            Err(_) => "the vault is closed".to_owned(),
        };
        tracing::error!(vault_id = %self.context.vault_id, %error, "Git commit failed");
        // Kept for the next try, unless a newer write has named a path since.
        for (path, author) in authors {
            self.authors.entry(path).or_insert(author);
        }
        // New writes don't postpone the retry.
        self.commit_at = Some(Instant::now() + self.context.settings.debounce);
        self.commit_by = self.commit_at;
    }

    // The email of the owner and of each author still on the server, as a space has many.
    async fn emails(&self, authors: &HashMap<String, Author>) -> HashMap<String, String> {
        let owner = &self.context.owner;
        let mut emails = HashMap::from([(owner.name.clone(), owner.email.clone())]);
        let others: Vec<String> = authors
            .values()
            .map(|author| author.user.clone())
            .filter(|user| !emails.contains_key(user))
            .collect();
        if others.is_empty() {
            return emails;
        }
        let directory = Arc::clone(&self.context.directory);
        let found = tokio::task::spawn_blocking(move || {
            others
                .into_iter()
                .filter_map(|user| directory.user(&user).ok())
                .map(|user| (user.name, user.email))
                .collect::<Vec<_>>()
        })
        .await;
        match found {
            Ok(found) => emails.extend(found),
            Err(error) => tracing::warn!(%error, "Couldn't look up commit authors' emails"),
        }
        emails
    }

    async fn push(&mut self) {
        self.push_at = None;
        if !self.unpushed {
            return;
        }
        let directory = Arc::clone(&self.context.directory);
        let vault_id = self.context.vault_id.clone();
        let remote = tokio::task::spawn_blocking(move || directory.backup_remote(&vault_id)).await;
        let url = match remote {
            Ok(Ok(Some(url))) => url,
            Ok(Ok(None)) => {
                self.unpushed = false;
                return;
            }
            Ok(Err(error)) => {
                self.push_failed(&error.to_string());
                return;
            }
            Err(error) => {
                self.push_failed(&error.to_string());
                return;
            }
        };
        let pushed = self
            .context
            .git
            .push(&self.context.root, &url, self.context.settings.push_timeout)
            .await;
        match pushed {
            Ok(()) => {
                self.unpushed = false;
                if self.backoff.take().is_some() {
                    tracing::info!(vault_id = %self.context.vault_id, "Backup push works again");
                    self.context.events.publish(ServerEvent::BackupOk {
                        vault_id: self.context.vault_id.clone(),
                    });
                }
            }
            Err(error) => self.push_failed(&error.to_string()),
        }
    }

    fn push_failed(&mut self, error: &str) {
        let settings = self.context.settings;
        let wait = match self.backoff {
            Some(last) => (last * 2).min(settings.retry_max),
            None => settings.retry_first,
        };
        self.backoff = Some(wait);
        self.push_at = Some(Instant::now() + wait);
        tracing::warn!(
            vault_id = %self.context.vault_id,
            error,
            retry_in_secs = wait.as_secs(),
            "Backup push failed",
        );
        self.context.events.publish(ServerEvent::BackupFailing {
            vault_id: self.context.vault_id.clone(),
            retry_in_secs: wait.as_secs(),
        });
    }
}

// Waits until `at`, or forever without one.
async fn wait_until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}
