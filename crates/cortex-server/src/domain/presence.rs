// Who is editing which page of a vault (docs/06 §8, Presence): each member's latest
// heartbeat, dropped 45 s after it. Every change to a page's editors is published as a
// `presence` event. Advisory only; kept in memory, so a restart forgets it.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::db::users::UserRow;
use crate::domain::events::{EventBus, PresenceUser, ServerEvent};

// A heartbeat counts this long; clients send one every 20 s.
pub const PRESENCE_TTL: Duration = Duration::from_secs(45);

// Where presence reads the time, so tests can move it.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

struct Editing {
    path: String,
    name: String,
    seen: Instant,
}

// Keyed by vault id, then user name.
type Editors = HashMap<(String, String), Editing>;

pub struct Presence {
    events: EventBus,
    clock: Arc<dyn Clock>,
    editing: Mutex<Editors>,
}

impl Presence {
    pub fn new(events: EventBus, clock: Arc<dyn Clock>) -> Self {
        Self {
            events,
            clock,
            editing: Mutex::default(),
        }
    }

    // `user` is editing `path` in `vault_id`, or nothing there with `None`.
    pub fn heartbeat(&self, vault_id: &str, user: &UserRow, path: Option<&str>) {
        let now = self.clock.now();
        let key = (vault_id.to_owned(), user.name.clone());
        let events = {
            let mut editing = self.lock();
            let before = match path {
                Some(path) => editing.insert(
                    key,
                    Editing {
                        path: path.to_owned(),
                        name: user.display_name.clone(),
                        seen: now,
                    },
                ),
                None => editing.remove(&key),
            }
            .map(|was| was.path);
            if before.as_deref() == path {
                return;
            }
            [before.as_deref(), path]
                .into_iter()
                .flatten()
                .map(|path| page_event(&editing, vault_id, path))
                .collect::<Vec<_>>()
        };
        for event in events {
            self.events.publish(event);
        }
    }

    // Drops heartbeats older than `PRESENCE_TTL`, telling the pages they were on.
    pub fn sweep(&self) {
        let now = self.clock.now();
        let events = {
            let mut editing = self.lock();
            let mut pages = BTreeSet::new();
            editing.retain(|(vault_id, _), entry| {
                let live = now.saturating_duration_since(entry.seen) < PRESENCE_TTL;
                if !live {
                    pages.insert((vault_id.clone(), entry.path.clone()));
                }
                live
            });
            pages
                .into_iter()
                .map(|(vault_id, path)| page_event(&editing, &vault_id, &path))
                .collect::<Vec<_>>()
        };
        for event in events {
            self.events.publish(event);
        }
    }

    // A `presence` event for each page someone is editing in `vault_ids`, for a listener
    // that just connected.
    pub fn standing(&self, vault_ids: &[String]) -> Vec<ServerEvent> {
        let editing = self.lock();
        let pages: BTreeSet<(&str, &str)> = editing
            .iter()
            .filter(|((vault_id, _), _)| vault_ids.contains(vault_id))
            .map(|((vault_id, _), entry)| (vault_id.as_str(), entry.path.as_str()))
            .collect();
        pages
            .into_iter()
            .map(|(vault_id, path)| page_event(&editing, vault_id, path))
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Editors> {
        self.editing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// Who is editing `path` in `vault_id` now, by user name.
fn page_event(editing: &Editors, vault_id: &str, path: &str) -> ServerEvent {
    let mut users: Vec<PresenceUser> = editing
        .iter()
        .filter(|((vault, _), entry)| vault == vault_id && entry.path == path)
        .map(|((_, user), entry)| PresenceUser {
            user: user.clone(),
            name: entry.name.clone(),
        })
        .collect();
    users.sort_by(|a, b| a.user.cmp(&b.user));
    ServerEvent::Presence {
        vault_id: vault_id.to_owned(),
        path: path.to_owned(),
        users,
    }
}
