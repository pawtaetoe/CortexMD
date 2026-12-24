// The check of a guest's links before their text is stored (docs/06 §10, Link Projection), run
// away from the vault's thread for the MCP tools and the server's routes. How many run at once
// bounds the memory they take, and one at a time for each guest keeps one from holding up the
// rest.
use std::collections::HashMap;
use std::fmt::Display;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};
use tokio::sync::Semaphore;
use vault_core::{LinkCheck, RevHash};

// Times one save is worked out: a page may change while its text is checked.
pub const MAX_TRIES: usize = 4;

// Marks in the text of a light check, at up to 700 bytes of memory each: about 45 MB.
const LIGHT: usize = 64 * 1024;
static LIGHT_CHECKS: LazyLock<io::Result<Runtime>> = LazyLock::new(|| threads(3));
// The others, up to about 350 MB.
static HEAVY_CHECKS: LazyLock<io::Result<Runtime>> = LazyLock::new(|| threads(1));

// Most saves of one guest checked or waiting at once.
const MAX_WAITING: usize = 4;
static GUESTS: LazyLock<Mutex<HashMap<String, Guest>>> = LazyLock::new(Mutex::default);

// How a check went.
pub enum Checked {
    // The id to let its text be stored with.
    Passed(RevHash),
    Failed,
    // The guest has too many waiting already.
    Busy,
}

struct Guest {
    turn: Arc<Semaphore>,
    waiting: usize,
}

// One save of a guest, from when it starts to wait until its check is done.
struct Turn(String);

impl Turn {
    fn take(guest: &str) -> Option<(Self, Arc<Semaphore>)> {
        let mut guests = GUESTS.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = guests.entry(guest.to_owned()).or_insert_with(|| Guest {
            turn: Arc::new(Semaphore::new(1)),
            waiting: 0,
        });
        if entry.waiting == MAX_WAITING {
            return None;
        }
        entry.waiting += 1;
        Some((Self(guest.to_owned()), Arc::clone(&entry.turn)))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut guests = GUESTS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guests.get_mut(&self.0) {
            entry.waiting -= 1;
            if entry.waiting == 0 {
                guests.remove(&self.0);
            }
        }
    }
}

// Tells the check that whoever waited for it has gone.
struct Asker(Arc<AtomicBool>);

impl Drop for Asker {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

// Runs `check` for `guest`, whose name no other guest has. What it holds is let go once the
// work ends, not when the caller stops waiting.
pub async fn passed(check: LinkCheck, guest: &str) -> Checked {
    let Some((turn, one)) = Turn::take(guest) else {
        return Checked::Busy;
    };
    let ran = run(check, turn, one).await;
    ran.map_or(Checked::Failed, Checked::Passed)
}

async fn run(check: LinkCheck, turn: Turn, one: Arc<Semaphore>) -> Option<RevHash> {
    let gone = Arc::new(AtomicBool::new(false));
    let _asker = Asker(Arc::clone(&gone));
    let one = one.acquire_owned().await.ok()?;
    let (check, light, held) = work(&LIGHT_CHECKS, move || {
        let light = check.weight() <= LIGHT;
        (check, light, (turn, one))
    })
    .await?;
    let lane = if light { &LIGHT_CHECKS } else { &HEAVY_CHECKS };
    work(lane, move || {
        let _held = held;
        let goes_on = || !gone.load(Ordering::Relaxed);
        check.passes(goes_on).then(|| check.id())
    })
    .await?
}

// `count` threads for work that blocks, kept for good: the allocator keeps what each thread
// has freed, so new ones would add to it.
fn threads(count: usize) -> io::Result<Runtime> {
    Builder::new_current_thread()
        .thread_name("link-check")
        .max_blocking_threads(count)
        .thread_keep_alive(Duration::MAX)
        .build()
}

async fn work<T: Send + 'static>(
    lane: &io::Result<Runtime>,
    job: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let failed = |error: &dyn Display| tracing::error!(%error, "Couldn't check a guest's links");
    let lane = lane.as_ref().inspect_err(|error| failed(error)).ok()?;
    let done = lane.spawn_blocking(job).await;
    done.inspect_err(|error| failed(error)).ok()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tokio::time::timeout;
    use vault_core::{
        Actor, ActorKind, ProjectedEdit, Projection, SectionMode, ShareScope, Vault, VaultError,
        VaultPath,
    };

    use super::*;

    // The check of a guest's edit that puts `content` in the place of a page's text.
    fn check(content: &str) -> LinkCheck {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path(), &dir.path().join("index")).unwrap();
        let path = VaultPath::parse("acme.md").unwrap();
        let text = b"---\nwrite_policy: hybrid\n---\n# Acme\n\nPay: [[hr/pay]]\n";
        let owner = Actor::new("alice", ActorKind::Human);
        vault.save(&path, text, None, &owner).unwrap();
        let (scope, none) = (ShareScope::new("acme.md"), HashMap::new());
        let view = Projection::new(&scope, b"k", &none);
        let seen = view.project(std::str::from_utf8(text).unwrap());
        let edit = ProjectedEdit::PatchSection {
            heading: "Acme",
            content: &content.replace("LINK", seen.split("Pay: ").nth(1).unwrap().trim()),
            mode: SectionMode::Replace,
        };
        let agent = Actor::new("bob", ActorKind::Agent);
        let rev = RevHash::of(seen.as_bytes());
        match vault.guest_edit(&path, &edit, &rev, &view, &agent) {
            Err(VaultError::LinksUnchecked(check)) => *check,
            other => panic!("{other:?}"),
        }
    }

    // Four seconds or more of work without optimisation.
    fn slow() -> LinkCheck {
        check(&"**LINK** ".repeat(40_000))
    }

    #[tokio::test]
    async fn a_check_nobody_waits_for_stops_and_frees_the_guest() {
        assert!(matches!(
            passed(check("LINK"), "ann").await,
            Checked::Passed(_)
        ));
        let started = Instant::now();
        assert!(matches!(passed(slow(), "ann").await, Checked::Passed(_)));
        let whole = started.elapsed();
        for _ in 0..3 {
            let left = timeout(Duration::from_millis(100), passed(slow(), "ann")).await;
            assert!(left.is_err());
        }
        let started = Instant::now();
        assert!(matches!(
            passed(check("LINK"), "ann").await,
            Checked::Passed(_)
        ));
        let took = started.elapsed();
        assert!(took < whole * 2, "{took:?} of {whole:?}");
    }

    #[tokio::test]
    async fn one_guests_waiting_saves_are_few_and_hold_up_no_other() {
        let slow: Vec<_> = (0..MAX_WAITING)
            .map(|_| tokio::spawn(passed(slow(), "bob")))
            .collect();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(matches!(passed(check("LINK"), "bob").await, Checked::Busy));
        assert!(matches!(
            passed(check("LINK"), "cat").await,
            Checked::Passed(_)
        ));
        assert!(slow.iter().all(|each| !each.is_finished()));
        slow.iter().for_each(|each| each.abort());
    }
}
