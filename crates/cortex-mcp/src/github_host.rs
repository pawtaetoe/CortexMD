use std::future::Future;
use std::pin::Pin;

use github_sync::{Mirror, RepoName};

// Work for the endpoint's GitHub mirror.
pub type MirrorTask = Box<dyn FnOnce(&mut Mirror) + Send>;

pub type MirrorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), MirrorUnavailable>> + Send + 'a>>;

// The mirror is closed or gone, so the task never ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorUnavailable;

// An endpoint's GitHub Work-tier mirror and agent allowlist (docs/04 §4), optional.
// - Without one, gh_* tools fail and kb_briefing shows bare `[[gh:…]]` links.
// - The desktop serves the app's mirror; the server its admin's.
pub trait GitHubHost: Send + Sync + 'static {
    // Whether a mirror is open now; false acts as having no host.
    fn has_mirror(&self) -> bool;

    // Repositories agents may write to; every other write fails with REPO_NOT_ALLOWED.
    fn allowlist(&self) -> Vec<RepoName>;

    // Resolves once `task` has run on the mirror, off the async runtime and one task at a
    // time, or with MirrorUnavailable if it never will.
    fn run(&self, task: MirrorTask) -> MirrorFuture<'_>;

    // Of the unmirrored repositories a briefing names, those to refresh now; offer each
    // at most once. Default: none, for hosts refreshing on their own schedule.
    fn fetch_on_demand(&self, _unmirrored: &[RepoName]) -> Vec<RepoName> {
        Vec::new()
    }
}
