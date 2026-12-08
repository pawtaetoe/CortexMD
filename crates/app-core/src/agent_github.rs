use cortex_mcp::{GitHubHost, MirrorFuture, MirrorTask, MirrorUnavailable};
use vault_core::RepoName;

use crate::github::GitHubHandle;

// The agent endpoint's gh_* tools over the app's own mirror and Settings' allowlist
// (docs/04 §4, Desktop Local Endpoint); the app's rounds refresh and replay it.
pub struct AppGitHubHost {
    handle: GitHubHandle,
}

impl AppGitHubHost {
    pub fn new(handle: GitHubHandle) -> Self {
        Self { handle }
    }
}

impl GitHubHost for AppGitHubHost {
    fn has_mirror(&self) -> bool {
        self.handle.has_mirror()
    }

    fn allowlist(&self) -> Vec<RepoName> {
        self.handle.agent_repos()
    }

    fn run(&self, task: MirrorTask) -> MirrorFuture<'_> {
        Box::pin(async move {
            self.handle.run(task).await.map_err(|_| MirrorUnavailable)?;
            // Open Issues views re-read, as the task may have queued a write.
            self.handle.changed();
            Ok(())
        })
    }
}
