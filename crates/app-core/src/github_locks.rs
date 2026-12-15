// The read-only lock on linked repositories (docs/agent/github-lock-plan.md): each repository
// is editable or read-only, and every human write to a read-only one is refused here. Agents
// keep their own allowlist. Unlocks live in memory, so closing the app ends them.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use github_sync::RepoName;
use serde::Serialize;

use crate::github_admin_gate::Clock;
use crate::github_settings::GitHubSettings;
use crate::lock;

// How long one unlock lasts.
pub const UNLOCK_SECS: i64 = 30 * 60;

// Why a repository is editable or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LockReason {
    Owned,
    AlwaysEditable,
    Unlocked,
    Locked,
}

// One repository's lock; `unlocked_until` in unix seconds while an unlock runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoLock {
    pub repo: RepoName,
    pub editable: bool,
    pub reason: LockReason,
    pub unlocked_until: Option<i64>,
}

// A write refused because its repository is read-only.
#[derive(Debug, PartialEq, Eq)]
pub struct RepoLocked(pub RepoName);

impl fmt::Display for RepoLocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is read-only. Unlock it to make changes.", self.0)
    }
}

pub struct RepoLocks {
    clock: Clock,
    // Unix seconds each running unlock lasts until.
    unlocked: Mutex<HashMap<RepoName, i64>>,
}

impl RepoLocks {
    pub fn new(clock: Clock) -> Self {
        Self {
            clock,
            unlocked: Mutex::new(HashMap::new()),
        }
    }

    // `repo`'s lock under `settings`: an override decides, else ownership; a read-only one
    // is editable while its unlock runs.
    pub fn state(&self, settings: &GitHubSettings, repo: &RepoName) -> RepoLock {
        let base = if settings.always_editable.contains(repo) {
            LockReason::AlwaysEditable
        } else if settings.always_locked.contains(repo) || !settings.owns(repo) {
            LockReason::Locked
        } else {
            LockReason::Owned
        };
        let until = match base {
            LockReason::Locked => self.running(repo),
            _ => None,
        };
        let reason = match until {
            Some(_) => LockReason::Unlocked,
            None => base,
        };
        RepoLock {
            repo: repo.clone(),
            editable: reason != LockReason::Locked,
            reason,
            unlocked_until: until,
        }
    }

    pub fn check(&self, settings: &GitHubSettings, repo: &RepoName) -> Result<(), RepoLocked> {
        match self.state(settings, repo).editable {
            true => Ok(()),
            false => Err(RepoLocked(repo.clone())),
        }
    }

    // Unlocks `repo` for 30 minutes from now; when that ends.
    pub fn unlock(&self, repo: &RepoName) -> i64 {
        let until = (self.clock)() + UNLOCK_SECS;
        lock(&self.unlocked).insert(repo.clone(), until);
        until
    }

    // Ends `repo`'s unlock now.
    pub fn relock(&self, repo: &RepoName) {
        lock(&self.unlocked).remove(repo);
    }

    // When `repo`'s unlock ends, if it still runs; a lapsed one is dropped.
    fn running(&self, repo: &RepoName) -> Option<i64> {
        let now = (self.clock)();
        let mut unlocked = lock(&self.unlocked);
        match unlocked.get(repo) {
            Some(until) if *until > now => Some(*until),
            Some(_) => {
                unlocked.remove(repo);
                None
            }
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    const START: i64 = 1_765_000_000;

    fn locks() -> (RepoLocks, Arc<AtomicI64>) {
        let now = Arc::new(AtomicI64::new(START));
        let clock = Arc::clone(&now);
        let locks = RepoLocks::new(Arc::new(move || clock.load(Ordering::SeqCst)));
        (locks, now)
    }

    fn repo(name: &str) -> RepoName {
        RepoName::parse(name).unwrap()
    }

    fn signed_in(login: Option<&str>) -> GitHubSettings {
        GitHubSettings {
            login: login.map(str::to_owned),
            ..GitHubSettings::default()
        }
    }

    fn reason(locks: &RepoLocks, settings: &GitHubSettings, name: &str) -> LockReason {
        locks.state(settings, &repo(name)).reason
    }

    #[test]
    fn the_default_comes_from_the_login() {
        let (locks, _) = locks();
        let settings = signed_in(Some("ada"));
        assert_eq!(reason(&locks, &settings, "ada/notes"), LockReason::Owned);
        assert_eq!(reason(&locks, &settings, "ADA/notes"), LockReason::Owned);
        assert_eq!(reason(&locks, &settings, "team/site"), LockReason::Locked);
        // An unknown login keeps everything read-only.
        let unknown = signed_in(None);
        assert_eq!(reason(&locks, &unknown, "ada/notes"), LockReason::Locked);
    }

    #[test]
    fn an_override_decides_before_the_login() {
        let (locks, _) = locks();
        let mut settings = signed_in(Some("ada"));
        settings.always_editable.push(repo("team/site"));
        settings.always_locked.push(repo("ada/notes"));
        let site = locks.state(&settings, &repo("team/site"));
        assert!(site.editable);
        assert_eq!(site.reason, LockReason::AlwaysEditable);
        assert_eq!(reason(&locks, &settings, "ada/notes"), LockReason::Locked);
    }

    #[test]
    fn an_unlock_lasts_thirty_minutes_to_the_second() {
        let (locks, now) = locks();
        let settings = signed_in(Some("ada"));
        let site = repo("team/site");
        assert_eq!(locks.check(&settings, &site), Err(RepoLocked(site.clone())));

        assert_eq!(locks.unlock(&site), START + 1800);
        now.store(START + 1799, Ordering::SeqCst);
        let state = locks.state(&settings, &site);
        assert_eq!(
            (state.editable, state.reason, state.unlocked_until),
            (true, LockReason::Unlocked, Some(START + 1800))
        );
        assert!(locks.check(&settings, &site).is_ok());

        now.store(START + 1800, Ordering::SeqCst);
        let state = locks.state(&settings, &site);
        assert_eq!((state.editable, state.unlocked_until), (false, None));
        assert!(locks.check(&settings, &site).is_err());
    }

    #[test]
    fn locking_again_ends_the_unlock_now() {
        let (locks, _) = locks();
        let settings = signed_in(Some("ada"));
        let site = repo("team/site");
        locks.unlock(&site);
        locks.relock(&site);
        assert_eq!(reason(&locks, &settings, "team/site"), LockReason::Locked);
    }

    #[test]
    fn an_unlock_of_an_editable_repository_changes_nothing() {
        let (locks, _) = locks();
        let settings = signed_in(Some("ada"));
        locks.unlock(&repo("ada/notes"));
        let notes = locks.state(&settings, &repo("ada/notes"));
        assert_eq!(
            (notes.reason, notes.unlocked_until),
            (LockReason::Owned, None)
        );
    }

    #[test]
    fn the_refusal_names_the_repository() {
        let refused = RepoLocked(repo("team/site"));
        assert_eq!(
            refused.to_string(),
            "team/site is read-only. Unlock it to make changes."
        );
    }
}
