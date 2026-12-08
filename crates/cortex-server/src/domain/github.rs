// The admin's GitHub mirror for their agent tokens (docs/04 §4): the gh_* tools and
// briefing lines, with GITHUB_AGENT_REPOS as the allowlist. Other users' agents get none.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use cortex_mcp::{GitHubHost, MirrorFuture, MirrorTask};
use github_sync::RepoName;

use crate::domain::mirror_thread::MirrorThread;

pub struct ServerGitHub {
    // The admin whose token it is, the only user whose agents it serves.
    owner: String,
    mirror: MirrorThread,
    allowlist: Vec<RepoName>,
    // Repositories already offered to a briefing, so each is fetched on demand once.
    offered: Mutex<HashSet<RepoName>>,
}

impl ServerGitHub {
    pub fn new(owner: &str, mirror: MirrorThread, allowlist: Vec<RepoName>) -> Self {
        Self {
            owner: owner.to_owned(),
            mirror,
            allowlist,
            offered: Mutex::new(HashSet::new()),
        }
    }

    // Whether `user`'s agent tokens reach this mirror.
    pub fn serves(&self, user: &str) -> bool {
        user == self.owner
    }
}

impl GitHubHost for ServerGitHub {
    fn has_mirror(&self) -> bool {
        true
    }

    fn allowlist(&self) -> Vec<RepoName> {
        self.allowlist.clone()
    }

    fn run(&self, task: MirrorTask) -> MirrorFuture<'_> {
        Box::pin(self.mirror.run(task))
    }

    // The repositories never offered before; the 10-minute refresh covers them after.
    fn fetch_on_demand(&self, unmirrored: &[RepoName]) -> Vec<RepoName> {
        let mut offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        unmirrored
            .iter()
            .filter(|repo| offered.insert((*repo).clone()))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use github_sync::Mirror;

    use super::*;

    async fn github() -> (tempfile::TempDir, ServerGitHub) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("github.db");
        let mirror = MirrorThread::start(move || Mirror::open(&db, None))
            .await
            .unwrap();
        (dir, ServerGitHub::new("alice", mirror, Vec::new()))
    }

    fn repos(names: &[&str]) -> Vec<RepoName> {
        names
            .iter()
            .map(|name| RepoName::parse(name).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn each_unmirrored_repository_is_fetched_on_demand_once() {
        let (_dir, github) = github().await;
        assert_eq!(
            github.fetch_on_demand(&repos(&["o/a", "o/b"])),
            repos(&["o/a", "o/b"])
        );
        // `O/A` is `o/a` again.
        assert_eq!(
            github.fetch_on_demand(&repos(&["O/A", "o/c"])),
            repos(&["o/c"])
        );
        assert!(github.fetch_on_demand(&[]).is_empty());
    }

    #[tokio::test]
    async fn only_the_admin_is_served_and_tasks_run_on_the_mirror() {
        let (_dir, github) = github().await;
        assert!(github.serves("alice"));
        assert!(!github.serves("bob"));
        assert!(!github.serves("Alice"));
        let (sender, ran) = tokio::sync::oneshot::channel();
        github
            .run(Box::new(move |mirror| {
                let _ = sender.send(mirror.repos().unwrap().len());
            }))
            .await
            .unwrap();
        assert_eq!(ran.await.unwrap(), 0);
    }
}
