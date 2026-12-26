// Keeps the admin's GitHub mirror current (docs/04 §4): at start and every 10 minutes it
// refreshes the repositories their notes reference plus the agent allowlist, replays the
// outbox, and points note links at issues GitHub has numbered since.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use github_sync::{IssueRef, RepoName};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use vault_core::{Actor, ActorKind, VaultService};

use crate::domain::mirror_thread::MirrorThread;

pub const REFRESH_EVERY: Duration = Duration::from_secs(10 * 60);

// What a worker needs from the server.
pub struct GitHubWorkerContext {
    // Its own connection to the mirror, so a slow refresh never holds up the tools'.
    pub mirror: MirrorThread,
    // The admin's vault, whose notes name the repositories.
    pub vault: Arc<VaultService>,
    pub owner: String,
    pub allowlist: Vec<RepoName>,
    pub every: Duration,
}

// A running worker; `stop` ends it after the round in progress.
pub struct GitHubWorker {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl GitHubWorker {
    pub fn start(context: GitHubWorkerContext) -> Self {
        let (stop, stopped) = watch::channel(false);
        Self {
            stop,
            task: tokio::spawn(run(context, stopped)),
        }
    }

    pub async fn stop(self) {
        let _ = self.stop.send(true);
        if let Err(error) = self.task.await {
            tracing::error!(%error, "GitHub worker ended abnormally");
        }
    }
}

async fn run(context: GitHubWorkerContext, mut stopped: watch::Receiver<bool>) {
    // The first tick is at once.
    let mut ticker = tokio::time::interval(context.every);
    loop {
        tokio::select! {
            _ = ticker.tick() => sync(&context).await,
            _ = stopped.changed() => break,
        }
    }
}

// One round; each failure is logged and the next round tries again.
async fn sync(context: &GitHubWorkerContext) {
    let referenced = match context.vault.run(|vault| vault.gh_repos()).await {
        Ok(Ok(repos)) => repos,
        Ok(Err(error)) => {
            tracing::error!(%error, "Couldn't list the repositories notes reference");
            return;
        }
        Err(_) => return,
    };
    let mut repos = context.allowlist.clone();
    for repo in referenced {
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    let synced = context
        .mirror
        .run(move |mirror| {
            match mirror.refresh(&repos) {
                Ok(report) => {
                    for (repo, error) in &report.failed {
                        let error = error.to_string();
                        tracing::warn!(%repo, error, "GitHub refresh left a repository behind");
                    }
                }
                Err(error) => tracing::error!(%error, "GitHub refresh failed"),
            }
            mirror.replay(now_secs())
        })
        .await;
    let report = match synced {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => {
            tracing::error!(%error, "GitHub replay failed");
            return;
        }
        Err(_) => return,
    };
    if !report.conflicts.is_empty() || !report.failed.is_empty() {
        tracing::warn!(
            conflicts = report.conflicts.len(),
            failed = report.failed.len(),
            "GitHub refused or conflicted with queued edits",
        );
    }
    renumber(context, report.renumbered).await;
}

// Rewrites `[[gh:…#local-<uuid>]]` links to the numbers GitHub gave, as the admin.
async fn renumber(context: &GitHubWorkerContext, renumbered: Vec<(IssueRef, IssueRef)>) {
    if renumbered.is_empty() {
        return;
    }
    let actor = Actor::new(&context.owner, ActorKind::Human);
    let rewritten = context
        .vault
        .run(move |vault| {
            for (old, new) in renumbered {
                match vault.rewrite_gh_ref(&old, &new, &actor) {
                    Ok(skipped) => {
                        for (path, error) in skipped {
                            tracing::warn!(path, %error, "Left an issue link as it was");
                        }
                    }
                    Err(error) => tracing::error!(%error, "Couldn't rewrite issue links"),
                }
            }
        })
        .await;
    if rewritten.is_err() {
        tracing::error!("The vault closed before issue links were rewritten");
    }
}

fn now_secs() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |elapsed| elapsed.as_secs() as i64)
}
