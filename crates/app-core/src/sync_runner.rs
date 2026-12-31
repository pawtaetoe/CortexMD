// Runs sync for the Server side and each space (docs/02 §4, docs/06 §7): one round at a
// time per root, with every request made during a round coalesced into one more. The round
// itself is vault-core's `sync_once`; here it is scheduled, its vault steps queued to the
// root's thread, and its results told to the window. Triggers: the root opening, focus,
// saves there (settled), Sync now, moves across sides, and the server's `change` events
// (`server_events`).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cortex_sync_client::HttpTransport;
use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;
use vault_core::{
    Actor, ActorKind, CommitListener, Held, HeldAnswer, RemoteError, SyncDevice, SyncError,
    SyncStep, SyncVault, VaultPath, VaultQueue, is_conflict_copy, sync_once,
};

use crate::held_removals::HeldRemovals;
use crate::lock;
use crate::server_copies::{same_copy, user_folder};
use crate::server_link::{Reach, ServerLink, SyncTarget};
use crate::sides::Side;
use crate::space_sync::SpaceSync;

// A save starts a round once saves have paused this long.
const SAVE_SETTLE: Duration = Duration::from_secs(2);

// What sync is doing. Offline and refused are in `reach`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    Idle,
    Syncing,
    // The server needs a newer CortexMD; editing goes on, unsynced.
    UpdateRequired,
    // The device's copy failed (a disk error); the next trigger tries again.
    Failed,
}

// Whether the server answers, what sync is doing, and when it last finished a round.
// - `reach`: null while the server is off or this device isn't paired.
// - `lastSynced`: unix seconds, null until a round finishes this session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub reach: Option<Reach>,
    pub state: SyncState,
    pub last_synced: Option<i64>,
}

// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    // `settled`: nothing was left for the next round (no typing landed, nothing refused).
    Synced { settled: bool },
    NotPaired,
    Offline,
    Refused,
    UpdateRequired,
    Failed,
}

// A page that stays unsynced until its text is changed.
// - `path`: as the webview names it.
// - `reason`: the server's words.
// - `copy`: whether it is the conflict copy the text went to, as the page changed there too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnsavedPage {
    pub path: String,
    pub reason: String,
    pub copy: bool,
}

// What the window hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncEvent {
    Status(SyncStatus),
    // Paths a round wrote, as the webview names them.
    Changed(Vec<String>),
    // Every page of `side` that stays unsynced until its text is changed.
    Unsaved { side: Side, pages: Vec<UnsavedPage> },
    // What the user is to keep or remove on a side (`Syncer::answer_held`).
    Held(HeldRemovals),
    // A round ended so.
    Finished(RunOutcome),
}

pub type SyncNotify = Arc<dyn Fn(SyncEvent) + Send + Sync>;

// Requests in, rounds out. `requested` numbers every request; a round covers all made
// before it began, and one more follows if any came after.
#[derive(Default)]
struct Runs {
    running: bool,
    requested: u64,
    last: Option<RunOutcome>,
}

pub struct Syncer {
    link: Arc<ServerLink>,
    vault: VaultQueue,
    device_id: String,
    notify: SyncNotify,
    runtime: Handle,
    // The space this syncs, None for the Server side.
    space: Option<SpaceSync>,
    runs: Mutex<Runs>,
    // The last request number a finished round covers.
    finished: watch::Sender<u64>,
    status: Mutex<SyncStatus>,
    // The pages the window was last told of.
    unsaved: Mutex<Vec<UnsavedPage>>,
    // What the last round left for the user to decide, and the copy it is in.
    held: Mutex<Option<(PathBuf, Vec<Held>)>>,
    // Answers about them, so a round can tell whether one landed since it began.
    answers: AtomicU64,
    saved: Notify,
    // Commits made here other than sync's own, so a round can tell whether any landed.
    edits: Arc<AtomicU64>,
    stop: CancellationToken,
}

// What a root's syncer is built from.
pub struct SyncerSetup {
    pub link: Arc<ServerLink>,
    pub vault: VaultQueue,
    pub device_id: String,
    pub notify: SyncNotify,
    pub runtime: Handle,
    // The space this syncs, None for the Server side.
    pub space: Option<SpaceSync>,
}

impl Syncer {
    pub fn new(setup: SyncerSetup) -> Arc<Self> {
        Arc::new(Self {
            link: setup.link,
            vault: setup.vault,
            device_id: setup.device_id,
            notify: setup.notify,
            runtime: setup.runtime,
            space: setup.space,
            runs: Mutex::new(Runs::default()),
            finished: watch::Sender::new(0),
            unsaved: Mutex::default(),
            held: Mutex::default(),
            answers: AtomicU64::default(),
            status: Mutex::new(SyncStatus {
                reach: None,
                state: SyncState::Idle,
                last_synced: None,
            }),
            saved: Notify::new(),
            edits: Arc::default(),
            stop: CancellationToken::new(),
        })
    }

    // Starts the settled-save trigger.
    pub fn start(self: &Arc<Self>) {
        self.runtime.spawn(Arc::clone(self).after_saves());
    }

    // Stops what `start` started; a running round finishes.
    pub fn stop(&self) {
        self.stop.cancel();
    }

    pub fn status(&self) -> SyncStatus {
        lock(&self.status).clone()
    }

    // Asks for a round; returns the request's number for `wait`.
    pub fn request(self: &Arc<Self>) -> u64 {
        let mut runs = lock(&self.runs);
        runs.requested += 1;
        if !runs.running {
            runs.running = true;
            self.runtime.spawn(Arc::clone(self).run_rounds());
        }
        runs.requested
    }

    // How the first round covering request `ticket` ended.
    pub async fn wait(&self, ticket: u64) -> RunOutcome {
        let mut finished = self.finished.subscribe();
        let _ = finished.wait_for(|done| *done >= ticket).await;
        lock(&self.runs).last.unwrap_or(RunOutcome::Failed)
    }

    pub async fn sync_and_wait(self: &Arc<Self>) -> RunOutcome {
        let ticket = self.request();
        self.wait(ticket).await
    }

    // The root just opened (or changed): its saves now start rounds, and one runs now.
    pub async fn opened(self: &Arc<Self>) {
        let listener = self.listener();
        let _ = self
            .vault
            .run(move |vault| vault.set_commit_listener(listener))
            .await;
        self.request();
    }

    // The server's answer from a status check, so the window shows it at once; None once this
    // device is signed out, when no page waits to sync.
    pub fn heard(&self, reach: Option<Reach>) {
        if reach.is_none() {
            self.nothing_waits();
        }
        self.update(|status| status.reach = reach);
    }

    // Hears the root's commits; any but sync's own start the settled-save wait.
    fn listener(self: &Arc<Self>) -> CommitListener {
        let syncer: Weak<Self> = Arc::downgrade(self);
        Box::new(move |committed| {
            if committed.actor.kind != ActorKind::Sync
                && let Some(syncer) = syncer.upgrade()
            {
                syncer.edits.fetch_add(1, Ordering::Relaxed);
                syncer.saved.notify_one();
            }
        })
    }

    async fn run_rounds(self: Arc<Self>) {
        loop {
            let covers = lock(&self.runs).requested;
            let outcome = self.round().await;
            let again = {
                let mut runs = lock(&self.runs);
                runs.last = Some(outcome);
                runs.running = runs.requested > covers;
                runs.running
            };
            self.finished.send_replace(covers);
            (self.notify)(SyncEvent::Finished(outcome));
            if !again {
                return;
            }
        }
    }

    // The side this syncs, as the webview names it.
    fn side(&self) -> Side {
        self.space.as_ref().map_or(Side::Server, SpaceSync::side)
    }

    // What this round syncs with: the user's own vault, or the space's.
    async fn target(&self) -> Result<Option<SyncTarget>, Reach> {
        match &self.space {
            None => self.link.sync_target().await,
            Some(space) => self.link.space_target(&space.vault_id).await,
        }
    }

    // One round with the paired server, its result kept in the status.
    async fn round(&self) -> RunOutcome {
        let target = match self.target().await {
            Ok(Some(target)) => target,
            Ok(None) => return self.settle(RunOutcome::NotPaired),
            Err(Reach::Refused) => return self.settle(RunOutcome::Refused),
            Err(_) => return self.settle(RunOutcome::Offline),
        };
        self.update(|status| status.state = SyncState::Syncing);
        let Ok(root) = self.vault.run(|vault| vault.root().to_path_buf()).await else {
            return self.settle(RunOutcome::NotPaired);
        };
        // A sign-in changes the target before the open copy, so the earlier user's copy may
        // still be open; it never syncs with the new user's vault.
        let theirs = user_folder(self.link.data_dir(), &target.url, &target.user);
        if self.space.is_none() && !same_copy(&root, &theirs) {
            return self.settle(RunOutcome::NotPaired);
        }
        let edits_at_start = self.edits.load(Ordering::Relaxed);
        let answers_at_start = self.answers.load(Ordering::Relaxed);
        let mut copy = QueuedVault::new(self.vault.clone(), self.runtime.clone(), root.clone());
        let device_id = self.device_id.clone();
        let sending = target.clone();
        let ran = self
            .runtime
            .spawn_blocking(move || {
                let result = run_sync(&mut copy, &sending, &device_id);
                (result, copy.changed)
            })
            .await;
        let Ok((result, mut changed)) = ran else {
            return self.settle(RunOutcome::Failed);
        };
        if let (Some(space), Ok(report)) = (&self.space, &result) {
            let edits = &self.edits;
            let put_back = space
                .after_round(&self.vault, &root, report, &target, edits, edits_at_start)
                .await;
            changed.extend(put_back);
        }
        if !changed.is_empty() {
            let side = self.side();
            let paths = changed.iter().map(|path| side.qualify(path));
            (self.notify)(SyncEvent::Changed(paths.collect()));
        }
        if let Ok(report) = &result
            && !self.stop.is_cancelled()
        {
            self.tell_unsaved(&report.unsaved);
            self.tell_held(root, &report.held, answers_at_start);
        }
        let outcome = match result {
            Ok(report) => RunOutcome::Synced {
                settled: report.skipped.is_empty() && report.failed.is_empty(),
            },
            Err(SyncError::Remote(RemoteError::Revoked)) => RunOutcome::Refused,
            Err(SyncError::Remote(RemoteError::Unreachable(why))) => {
                eprintln!("Sync stopped, the server isn't answering: {why}");
                RunOutcome::Offline
            }
            Err(SyncError::UpdateRequired { min_client_version }) => {
                eprintln!("The server needs CortexMD {min_client_version} or later to sync.");
                RunOutcome::UpdateRequired
            }
            // Turned off or switched mid-round; the next round starts afresh.
            Err(SyncError::VaultClosed) => RunOutcome::NotPaired,
            Err(error) => {
                eprintln!("Sync failed: {error}");
                RunOutcome::Failed
            }
        };
        self.settle(outcome)
    }

    // Tells the window which pages stay unsynced, when others did than after the last round.
    pub fn tell_unsaved(&self, unsaved: &[(String, String)]) {
        let side = self.side();
        let pages: Vec<_> = unsaved
            .iter()
            .map(|(path, reason)| UnsavedPage {
                path: side.qualify(path),
                reason: reason.clone(),
                copy: VaultPath::parse(path).is_ok_and(|path| is_conflict_copy(&path)),
            })
            .collect();
        let changed = {
            let mut told = lock(&self.unsaved);
            let changed = *told != pages;
            told.clone_from(&pages);
            changed
        };
        if changed {
            (self.notify)(SyncEvent::Unsaved { side, pages });
        }
    }

    // Asks the window about what a round left in the copy at `root`, when that changed. With no
    // window to answer, the log says it, and it stays as it is. Said only if no answer landed
    // after the first `answers`; the round each one asks for tells what waits then.
    fn tell_held(&self, root: PathBuf, held: &[Held], answers: u64) {
        let now = (!held.is_empty()).then(|| (root, held.to_vec()));
        let changed = {
            let mut told = lock(&self.held);
            if self.answers.load(Ordering::Relaxed) != answers {
                return;
            }
            let changed = *told != now;
            *told = now;
            changed
        };
        if !changed {
            return;
        }
        let side = self.side();
        if !held.is_empty() {
            let files = held.len();
            eprintln!(
                "Left {files} files in {side} that the server no longer has as they are here, until the user keeps or removes them."
            );
        }
        (self.notify)(SyncEvent::Held(HeldRemovals::of(side, held)));
    }

    // Takes back what the window was told of, once this syncs with nothing.
    pub fn nothing_waits(&self) {
        self.tell_unsaved(&[]);
        let answers = self.answers.load(Ordering::Relaxed);
        self.tell_held(PathBuf::new(), &[], answers);
    }

    // Carries out the user's answer about the `count` files the last round left, then syncs. Of
    // another count, or in a copy opened since, they are asked about anew.
    pub async fn answer_held(
        self: &Arc<Self>,
        count: usize,
        answer: HeldAnswer,
    ) -> Result<(), SyncError> {
        let waiting = lock(&self.held).clone();
        let Some((root, held)) = waiting.filter(|(_, held)| held.len() == count) else {
            return Ok(());
        };
        let user = self.link.settings().await.user.unwrap_or_default();
        let actor = Actor::new(&user, ActorKind::Sync);
        let answered = self
            .vault
            .run(move |vault| {
                (vault.root() == root).then(|| {
                    vault.tracking_commits(|vault| vault.answer_held(&held, answer, &actor))
                })
            })
            .await;
        let Ok(Some((result, changed))) = answered else {
            return Err(SyncError::VaultClosed);
        };
        if !changed.is_empty() {
            let side = self.side();
            let paths = changed.iter().map(|path| side.qualify(path));
            (self.notify)(SyncEvent::Changed(paths.collect()));
        }
        result?;
        let answers = self.answers.fetch_add(1, Ordering::Relaxed) + 1;
        self.tell_held(PathBuf::new(), &[], answers);
        self.request();
        Ok(())
    }

    // Keeps `outcome` in the status, and hands it back.
    fn settle(&self, outcome: RunOutcome) -> RunOutcome {
        if matches!(outcome, RunOutcome::NotPaired) {
            self.nothing_waits();
        }
        self.update(|status| {
            status.state = SyncState::Idle;
            match outcome {
                RunOutcome::Synced { .. } => {
                    status.reach = Some(Reach::Online);
                    status.last_synced = Some(now());
                }
                RunOutcome::NotPaired => status.reach = None,
                RunOutcome::Offline => status.reach = Some(Reach::Offline),
                RunOutcome::Refused => status.reach = Some(Reach::Refused),
                RunOutcome::UpdateRequired => {
                    status.reach = Some(Reach::Online);
                    status.state = SyncState::UpdateRequired;
                }
                RunOutcome::Failed => status.state = SyncState::Failed,
            }
        });
        outcome
    }

    // Changes the status, telling the window when it changed.
    fn update(&self, change: impl FnOnce(&mut SyncStatus)) {
        let changed = {
            let mut status = lock(&self.status);
            let before = status.clone();
            change(&mut status);
            (*status != before).then(|| status.clone())
        };
        if let Some(status) = changed {
            (self.notify)(SyncEvent::Status(status));
        }
    }

    // A round once saves on the Server side pause for `SAVE_SETTLE`.
    async fn after_saves(self: Arc<Self>) {
        loop {
            tokio::select! {
                () = self.stop.cancelled() => return,
                () = self.saved.notified() => {}
            }
            while tokio::time::timeout(SAVE_SETTLE, self.saved.notified())
                .await
                .is_ok()
            {}
            self.request();
        }
    }
}

fn run_sync(
    copy: &mut QueuedVault,
    target: &SyncTarget,
    device_id: &str,
) -> Result<vault_core::SyncReport, SyncError> {
    let device = SyncDevice {
        device_id,
        user: &target.user,
    };
    sync_once(copy, &transport(target)?, device)
}

pub fn transport(target: &SyncTarget) -> Result<HttpTransport, SyncError> {
    Ok(HttpTransport::new(
        &target.url,
        &target.vault_id,
        &target.token,
    )?)
}

// The root's copy as a round reaches it: each step queued to its vault thread, so
// UI writes wait at most a step, never the network. Steps note what they committed.
pub struct QueuedVault {
    queue: VaultQueue,
    runtime: Handle,
    // The copy the round began on; a swapped-in vault is never synced with this round.
    root: PathBuf,
    changed: BTreeSet<String>,
}

impl QueuedVault {
    pub fn new(queue: VaultQueue, runtime: Handle, root: PathBuf) -> Self {
        Self {
            queue,
            runtime,
            root,
            changed: BTreeSet::new(),
        }
    }
}

impl SyncVault for QueuedVault {
    fn step(&mut self, step: SyncStep) -> Result<(), SyncError> {
        let root = self.root.clone();
        let ran = self.runtime.block_on(
            self.queue
                .run(move |vault| (vault.root() == root).then(|| vault.tracking_commits(step).1)),
        );
        match ran {
            Ok(Some(paths)) => {
                self.changed.extend(paths);
                Ok(())
            }
            Ok(None) | Err(_) => Err(SyncError::VaultClosed),
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
pub(crate) mod tests {
    use vault_core::{Actor, VaultPath, VaultService};

    use super::*;
    use crate::agent_token::tests::MemoryStore;
    use crate::server_commands::open_copy;
    use crate::server_link::ServerSettings;
    use std::sync::atomic::AtomicBool;

    use crate::orphans::Orphans;
    use crate::server_link::tests::{Running, serve, serve_with};
    use crate::space_sync::unsynced;

    const DEVICE: &str = "dev1";

    // A cortex-server, this device paired with it as alice, its Server-side copy and syncer.
    pub(crate) struct Paired {
        pub(crate) server: Running,
        pub(crate) vault_id: String,
        store: Arc<MemoryStore>,
        pub(crate) dir: tempfile::TempDir,
        pub(crate) link: Arc<ServerLink>,
        pub(crate) copy: VaultService,
        pub(crate) syncer: Arc<Syncer>,
        heard: Arc<Mutex<Vec<SyncEvent>>>,
    }

    pub(crate) async fn paired() -> Paired {
        paired_with(serve().await).await
    }

    async fn paired_with(server: Running) -> Paired {
        let vault_id = server.directory.user("alice").unwrap().vault_id;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let alice = server.login("alice").await;
        link.connect(&server.url, &alice, "Laptop").await.unwrap();
        let folder = user_folder(dir.path(), &server.url, "alice");
        let copy = open_copy(&folder, &dir.path().join("cache")).unwrap();
        let copy = VaultService::start(Some(copy)).unwrap();
        let link = Arc::new(link);
        let (syncer, heard) = syncer_for(Arc::clone(&link), &copy);
        Paired {
            server,
            vault_id,
            store,
            dir,
            link,
            copy,
            syncer,
            heard,
        }
    }

    fn syncer_for(
        link: Arc<ServerLink>,
        copy: &VaultService,
    ) -> (Arc<Syncer>, Arc<Mutex<Vec<SyncEvent>>>) {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&heard);
        let notify: SyncNotify = Arc::new(move |event| lock(&into).push(event));
        let syncer = Syncer::new(SyncerSetup {
            link,
            vault: copy.queue(),
            device_id: DEVICE.to_owned(),
            notify,
            runtime: Handle::current(),
            space: None,
        });
        (syncer, heard)
    }

    fn alice() -> Actor {
        Actor::new("alice", ActorKind::Human)
    }

    pub(crate) async fn put(service: &VaultService, at: &str, text: &str) {
        let (path, text) = (VaultPath::parse(at).unwrap(), text.to_owned());
        service
            .run(move |vault| {
                let current = vault.read(&path).ok().map(|(_, rev)| rev);
                vault.save(&path, text.as_bytes(), current.as_ref(), &alice())
            })
            .await
            .unwrap()
            .unwrap();
    }

    pub(crate) async fn text(service: &VaultService, at: &str) -> Option<String> {
        let path = VaultPath::parse(at).unwrap();
        let read = service.run(move |vault| vault.read(&path)).await.unwrap();
        read.ok()
            .map(|(bytes, _)| String::from_utf8(bytes).unwrap())
    }

    impl Paired {
        pub(crate) fn on_server(&self) -> &VaultService {
            &self.server.vaults.get(&self.vault_id).unwrap().service
        }

        fn changed(&self) -> Vec<String> {
            lock(&self.heard)
                .iter()
                .filter_map(|event| match event {
                    SyncEvent::Changed(paths) => Some(paths.clone()),
                    _ => None,
                })
                .flatten()
                .collect()
        }

        // Rounds started, each one marked by its turn to Syncing.
        fn rounds(&self) -> usize {
            let heard = lock(&self.heard);
            let syncing = |event: &&SyncEvent| matches!(event, SyncEvent::Status(status) if status.state == SyncState::Syncing);
            heard.iter().filter(syncing).count()
        }

        // The pairing as kept, with the server's address replaced by `url`.
        async fn moved_to(&self, url: &str) -> Arc<ServerLink> {
            let file = self.dir.path().join("server.json");
            let mut settings: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            settings["url"] = url.into();
            std::fs::write(&file, settings.to_string()).unwrap();
            let link = ServerLink::new(self.dir.path().to_path_buf(), self.store.clone());
            link.load_token().await;
            Arc::new(link)
        }
    }

    pub(crate) async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
        for _ in 0..100 {
            if check().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{what} never happened");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_round_pulls_the_servers_pages_and_tells_the_window() {
        let paired = paired().await;
        put(paired.on_server(), "trip.md", "# Trip\n").await;
        let outcome = paired.syncer.sync_and_wait().await;
        assert_eq!(outcome, RunOutcome::Synced { settled: true });
        assert_eq!(text(&paired.copy, "trip.md").await.unwrap(), "# Trip\n");
        assert_eq!(paired.changed(), ["server:trip.md"]);
        let status = paired.syncer.status();
        assert_eq!(status.reach, Some(Reach::Online));
        assert_eq!(status.state, SyncState::Idle);
        assert!(status.last_synced.is_some());
        // The user's vault was looked up once and kept with the pairing.
        let kept = ServerSettings::load(paired.dir.path()).vault_id;
        assert_eq!(kept.as_deref(), Some(paired.vault_id.as_str()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signing_out_takes_back_which_pages_stay_unsynced() {
        let paired = paired().await;
        let told = || {
            let heard = lock(&paired.heard);
            let last = heard.iter().rev().find_map(|event| match event {
                SyncEvent::Unsaved { pages, .. } => Some(pages.len()),
                _ => None,
            });
            last.unwrap()
        };
        let refused = [("plan.md".to_owned(), "it is too large".to_owned())];
        paired.syncer.tell_unsaved(&refused);
        assert_eq!(told(), 1);
        paired.link.sign_out().await.unwrap();
        paired.syncer.heard(None);
        assert_eq!(told(), 0);

        // As does a round that finds it signed out.
        paired.syncer.tell_unsaved(&refused);
        assert_eq!(paired.syncer.sync_and_wait().await, RunOutcome::NotPaired);
        assert_eq!(told(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_round_pushes_pages_made_on_the_server_side() {
        let paired = paired().await;
        put(&paired.copy, "plan.md", "# Plan\n").await;
        let outcome = paired.syncer.sync_and_wait().await;
        assert_eq!(outcome, RunOutcome::Synced { settled: true });
        assert_eq!(
            text(paired.on_server(), "plan.md").await.unwrap(),
            "# Plan\n"
        );
        // Nothing was written here, so the window hears of no change.
        assert!(paired.changed().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn edits_on_both_ends_leave_a_conflict_copy_the_window_hears_of() {
        let paired = paired().await;
        put(&paired.copy, "plan.md", "ship friday\n").await;
        paired.syncer.sync_and_wait().await;
        put(paired.on_server(), "plan.md", "ship monday\n").await;
        put(&paired.copy, "plan.md", "ship tuesday\n").await;
        let outcome = paired.syncer.sync_and_wait().await;
        assert_eq!(outcome, RunOutcome::Synced { settled: true });
        assert_eq!(
            text(&paired.copy, "plan.md").await.unwrap(),
            "ship monday\n"
        );
        let copy = text(&paired.copy, "plan.conflict-dev1.md").await;
        assert_eq!(copy.unwrap(), "ship tuesday\n");
        let changed = paired.changed();
        assert!(changed.contains(&"server:plan.conflict-dev1.md".to_owned()));
        assert!(changed.contains(&"server:plan.md".to_owned()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_doesnt_answer_is_offline_and_nothing_changes() {
        let paired = paired().await;
        paired.syncer.sync_and_wait().await;
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let folder = user_folder(paired.dir.path(), &gone, "alice");
        let copy = open_copy(&folder, &paired.dir.path().join("cache")).unwrap();
        let copy = VaultService::start(Some(copy)).unwrap();
        put(&copy, "plan.md", "# Plan\n").await;
        let (syncer, _) = syncer_for(paired.moved_to(&gone).await, &copy);
        assert_eq!(syncer.sync_and_wait().await, RunOutcome::Offline);
        let status = syncer.status();
        assert_eq!(status.reach, Some(Reach::Offline));
        assert_eq!(status.last_synced, None);
        assert_eq!(text(&copy, "plan.md").await.unwrap(), "# Plan\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_copy_still_open_after_someone_else_signed_in_is_not_synced() {
        let paired = paired().await;
        paired.syncer.sync_and_wait().await;
        put(&paired.copy, "diary.md", "Alice's own\n").await;
        let bob = paired.server.add_user("Bob", "bob@example.com");
        let credentials = paired.server.login(&bob).await;
        let url = &paired.server.url;
        paired
            .link
            .connect(url, &credentials, "Laptop")
            .await
            .unwrap();

        assert_eq!(paired.syncer.sync_and_wait().await, RunOutcome::NotPaired);
        let bobs = paired.server.directory.user(&bob).unwrap().vault_id;
        let bobs = paired.server.vaults.get_or_open(&bobs).await.unwrap();
        assert_eq!(text(&bobs.service, "diary.md").await, None);
        let kept = text(&paired.copy, "diary.md").await;
        assert_eq!(kept.as_deref(), Some("Alice's own\n"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_revoked_device_is_refused() {
        let paired = paired().await;
        paired.syncer.sync_and_wait().await;
        paired
            .server
            .directory
            .revoke_device("alice-laptop")
            .unwrap();
        put(&paired.copy, "plan.md", "# Plan\n").await;
        assert_eq!(paired.syncer.sync_and_wait().await, RunOutcome::Refused);
        assert_eq!(paired.syncer.status().reach, Some(Reach::Refused));
        assert_eq!(text(paired.on_server(), "plan.md").await, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn requests_during_a_round_make_one_more_round() {
        let paired = paired().await;
        // Hold the copy's vault thread, so the first round waits at its first step.
        let (started, holding) = tokio::sync::oneshot::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let queue = paired.copy.queue();
        tokio::spawn(async move {
            queue
                .run(move |_| {
                    let _ = started.send(());
                    let _ = held.recv();
                })
                .await
        });
        holding.await.unwrap();
        let first = paired.syncer.request();
        eventually("the first round starting", async || paired.rounds() == 1).await;
        let tickets: Vec<u64> = (0..5).map(|_| paired.syncer.request()).collect();
        release.send(()).unwrap();
        let synced = RunOutcome::Synced { settled: true };
        assert_eq!(paired.syncer.wait(first).await, synced);
        assert_eq!(paired.syncer.wait(*tickets.last().unwrap()).await, synced);
        // The five made during the first round share one more, and nothing runs after.
        assert_eq!(paired.rounds(), 2);
        assert_eq!(paired.syncer.status().state, SyncState::Idle);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn saves_on_the_server_side_sync_once_they_settle() {
        let paired = paired().await;
        tokio::spawn(Arc::clone(&paired.syncer).after_saves());
        paired.syncer.opened().await;
        paired.syncer.sync_and_wait().await;
        put(&paired.copy, "plan.md", "# Plan\n").await;
        // Not at once: the save waits to settle first.
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(text(paired.on_server(), "plan.md").await, None);
        eventually("the save reaching the server", async || {
            text(paired.on_server(), "plan.md").await.is_some()
        })
        .await;
        // Sync's own writes start no round.
        let rounds = paired.rounds();
        put(paired.on_server(), "trip.md", "# Trip\n").await;
        paired.syncer.sync_and_wait().await;
        tokio::time::sleep(SAVE_SETTLE + Duration::from_millis(500)).await;
        assert_eq!(paired.rounds(), rounds + 1);
        paired.syncer.stop();
    }

    // A space's copy and syncer, alice's own vault standing in for the space `team`; its
    // orphans go to the Server-side copy.
    struct SpaceCopy {
        copy: VaultService,
        root: std::path::PathBuf,
        synced: std::path::PathBuf,
        syncer: Arc<Syncer>,
        heard: Arc<Mutex<Vec<SyncEvent>>>,
    }

    fn space_copy(paired: &Paired, writable: bool) -> SpaceCopy {
        let root = paired.dir.path().join("server-vaults/s-team");
        let copy = open_copy(&root, &paired.dir.path().join("cache")).unwrap();
        let copy = VaultService::start(Some(copy)).unwrap();
        let synced = paired.dir.path().join("space-sync/s-team.json");
        let space = SpaceSync {
            side: Side::Space("team".to_owned()),
            vault_id: paired.vault_id.clone(),
            writable: Arc::new(AtomicBool::new(writable)),
            synced: synced.clone(),
            orphans: Arc::new(Orphans::new(
                paired.copy.queue(),
                paired.dir.path().to_path_buf(),
            )),
            orphaned_as: "team".to_owned(),
        };
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&heard);
        let notify: SyncNotify = Arc::new(move |event| lock(&into).push(event));
        let syncer = Syncer::new(SyncerSetup {
            link: Arc::clone(&paired.link),
            vault: copy.queue(),
            device_id: DEVICE.to_owned(),
            notify,
            runtime: Handle::current(),
            space: Some(space),
        });
        SpaceCopy {
            copy,
            root,
            synced,
            syncer,
            heard,
        }
    }

    impl SpaceCopy {
        fn changed(&self) -> Vec<String> {
            let heard = lock(&self.heard);
            let paths = heard.iter().filter_map(|event| match event {
                SyncEvent::Changed(paths) => Some(paths.clone()),
                _ => None,
            });
            paths.flatten().collect()
        }

        // Writes `text` at `at` as another app would, then has the vault look.
        async fn edit_outside(&self, at: &str, text: &str) {
            std::fs::write(self.root.join(at), text).unwrap();
            self.copy
                .run(|vault| vault.rescan().map(drop))
                .await
                .unwrap()
                .unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_round_names_its_paths_and_keeps_what_synced() {
        let paired = paired().await;
        let space = space_copy(&paired, true);
        put(paired.on_server(), "trip.md", "# Trip\n").await;
        let outcome = space.syncer.sync_and_wait().await;
        assert_eq!(outcome, RunOutcome::Synced { settled: true });
        assert_eq!(space.changed(), ["space:team:trip.md"]);
        assert!(unsynced(&space.root, &space.synced).unwrap().is_empty());

        put(&space.copy, "trip.md", "# Trip, edited\n").await;
        put(&space.copy, "new.md", "New\n").await;
        let mut left: Vec<String> = unsynced(&space.root, &space.synced)
            .unwrap()
            .iter()
            .map(|path| path.as_str().to_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["new.md", "trip.md"]);
        space.syncer.sync_and_wait().await;
        assert!(unsynced(&space.root, &space.synced).unwrap().is_empty());
    }

    // Refuses every sync write, as the server does for a viewer.
    async fn refuse_writes(
        request: axum::extract::Request,
        next: axum::middleware::Next,
    ) -> axum::response::Response {
        use axum::http::Method;
        use axum::response::IntoResponse;
        let path = request.uri().path();
        let method = request.method();
        let file = path.ends_with("/file") && (method == Method::PUT || method == Method::DELETE);
        if file || (path.ends_with("/move") && method == Method::POST) {
            let body =
                serde_json::json!({ "code": "POLICY_DENIED", "message": "Viewers only read." });
            return (axum::http::StatusCode::FORBIDDEN, axum::Json(body)).into_response();
        }
        next.run(request).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_viewers_outside_edits_are_kept_aside_and_the_servers_copy_put_back() {
        let server =
            serve_with(|router| router.layer(axum::middleware::from_fn(refuse_writes))).await;
        let paired = paired_with(server).await;
        let space = space_copy(&paired, false);
        put(paired.on_server(), "plan.md", "As on the server\n").await;
        space.syncer.sync_and_wait().await;
        assert_eq!(
            text(&space.copy, "plan.md").await.unwrap(),
            "As on the server\n"
        );

        space.edit_outside("plan.md", "My edit\n").await;
        space.edit_outside("mine.md", "Never allowed\n").await;
        space.syncer.sync_and_wait().await;
        assert_eq!(
            text(&space.copy, "plan.md").await.unwrap(),
            "As on the server\n"
        );
        assert_eq!(text(&space.copy, "mine.md").await, None);
        let kept = text(&paired.copy, "orphaned/team/plan.md").await;
        assert_eq!(kept.as_deref(), Some("My edit\n"));
        let kept = text(&paired.copy, "orphaned/team/mine.md").await;
        assert_eq!(kept.as_deref(), Some("Never allowed\n"));
        let changed = space.changed();
        assert!(changed.contains(&"space:team:plan.md".to_owned()));
        assert!(changed.contains(&"space:team:mine.md".to_owned()));
        // Nothing reached the server.
        let server_copy = text(paired.on_server(), "plan.md").await;
        assert_eq!(server_copy.as_deref(), Some("As on the server\n"));
        assert_eq!(text(paired.on_server(), "mine.md").await, None);
    }
}
