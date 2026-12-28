// The GitHub Work tier in the app (docs/04 §2–§4): this device's mirror of the open Local
// vault, `<vault>/.cortex/github.db`, brought up to date at launch, on coming back to the
// foreground and on Refresh now. One mirror per device's open vault: the token and the
// repositories are the device's, so the Server side's copy has none of its own, but its notes'
// links are rewritten too when an offline issue gets its number.
//
// The mirror is opened twice (github-sync's design): a reader for reads and queued writes,
// and one with the token for replay and refresh, so a slow round never holds up the views or
// agents. Both run off the async runtime.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use github_sync::{
    ApiError, AvailableRepos, Error, GitHubApi, IssueRef, Mirror, RefreshReport, ReplayReport,
    RepoName, available_repos, viewer_login,
};
use serde::Serialize;
use subtle::ConstantTimeEq;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use vault_core::{Vault, VaultQueue};

use crate::commands::human;
use crate::github_locks::{RepoLock, RepoLocked, RepoLocks};
use crate::github_settings::GitHubSettings;
use crate::lock;
use crate::review_notes::ReviewNotes;
use crate::secret_store::{SecretStore, replace};
use crate::sides::Side;

const MIRROR_FOLDER: &str = ".cortex";
const MIRROR_FILE: &str = "github.db";
// Coming back to the window refreshes at most this often, as focus comes and goes a lot.
const FOREGROUND_GAP: Duration = Duration::from_secs(60);
// GitHub's classic tokens are 40 to 93 characters; this leaves room and refuses pastes of
// whole documents.
const MAX_TOKEN_CHARS: usize = 255;
pub(crate) const NOT_A_TOKEN: &str =
    "That doesn’t look like a GitHub token. Copy it again from GitHub’s Developer settings.";
const OLD_TOKEN_KEPT: &str = "This computer’s password store couldn’t replace the saved token, so the old one is still in use. Try again.";

// Makes the client a token reaches GitHub with: `HttpApi` in the app, a fixture in tests.
pub type ApiFactory = Arc<dyn Fn(&str) -> Result<Box<dyn GitHubApi>, String> + Send + Sync>;
pub type GitHubNotify = Arc<dyn Fn(GitHubEvent) + Send + Sync>;

// What the window hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitHubEvent {
    Status(GitHubStatus),
    // The mirror changed, so views and chips read it again.
    Changed,
    // Notes a renumbering rewrote, as the webview names them.
    Notes(Vec<String>),
}

// Whether a token is set; `session` when the credential store refused it, so it lasts until
// the app quits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenState {
    None,
    Saved,
    Session,
}

// Why the last round didn't bring everything up to date; Settings words each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Problem {
    NoToken,
    BadToken,
    // GitHub refused `repo`: a missing `repo` or `project` scope, or no access to it.
    MissingScope { repo: String },
    Offline,
    RateLimited,
    Failed { message: String },
}

impl Problem {
    // Any other failure, in words for the user; the cause goes to the log.
    fn failed() -> Self {
        Self::Failed {
            message: "GitHub didn’t answer. Try again in a minute.".to_owned(),
        }
    }
}

// - `last_refreshed`: unix seconds, null until a round finishes this session.
// - `status_moves`: the token may move project items between Status columns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubStatus {
    pub refreshing: bool,
    pub last_refreshed: Option<i64>,
    pub problem: Option<Problem>,
    pub status_moves: bool,
}

// What Settings shows; never the token itself.
// - `repos`: the mirror set, Local's links then every openable space's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubInfo {
    pub token: TokenState,
    pub repos: Vec<RepoName>,
    pub local_repos: Vec<RepoName>,
    pub agent_repos: Vec<RepoName>,
}

// No vault is open, so there is no mirror.
#[derive(Debug)]
pub struct NoMirror;

// The token in memory only; no `Debug`, so it can't be printed by accident.
// `sign_in` counts this run's changes of it, so what was written under one never goes out with
// another, also while GitHub hasn't said whose they are.
#[derive(Default)]
struct Token {
    value: Option<String>,
    saved: bool,
    sign_in: u32,
}

// A token with the maker of clients it reaches GitHub with; no `Debug`, as above.
pub(crate) struct Access {
    pub token: String,
    pub connect: ApiFactory,
    sign_in: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoAccess {
    NoToken,
    // The token was changed since.
    OtherToken,
}

pub struct GitHubWork {
    data_dir: PathBuf,
    store: Arc<dyn SecretStore>,
    connect: ApiFactory,
    notify: GitHubNotify,
    local: VaultQueue,
    server: VaultQueue,
    runtime: Handle,
    settings: Mutex<GitHubSettings>,
    // What is written for reviews and not sent, by account.
    pub(crate) review_notes: Arc<ReviewNotes>,
    locks: RepoLocks,
    // The openable spaces' links, as the space list last gave them; not saved.
    space_repos: Mutex<Vec<RepoName>>,
    token: Mutex<Token>,
    // The open vault's mirror file; None while no vault is open.
    db: Mutex<Option<PathBuf>>,
    reader: Arc<Mutex<Option<Mirror>>>,
    // With the token; None without one.
    remote: Arc<Mutex<Option<Mirror>>>,
    status: Mutex<GitHubStatus>,
    // Held while a round runs, so rounds never overlap.
    round: tokio::sync::Mutex<()>,
    last_foreground: Mutex<Option<Instant>>,
}

impl GitHubWork {
    pub fn new(
        data_dir: PathBuf,
        store: Arc<dyn SecretStore>,
        connect: ApiFactory,
        notify: GitHubNotify,
        (local, server): (VaultQueue, VaultQueue),
        runtime: Handle,
    ) -> Arc<Self> {
        let settings = GitHubSettings::load(&data_dir);
        let review_notes = Arc::new(ReviewNotes::new(&data_dir));
        Arc::new(Self {
            review_notes,
            data_dir,
            store,
            connect,
            notify,
            local,
            server,
            runtime,
            settings: Mutex::new(settings),
            locks: RepoLocks::new(Arc::new(now)),
            space_repos: Mutex::new(Vec::new()),
            token: Mutex::new(Token::default()),
            db: Mutex::new(None),
            reader: Arc::new(Mutex::new(None)),
            remote: Arc::new(Mutex::new(None)),
            status: Mutex::new(GitHubStatus::default()),
            round: tokio::sync::Mutex::new(()),
            last_foreground: Mutex::new(None),
        })
    }

    // At launch: the token from the credential store, its login if not yet known, then a
    // round.
    pub fn launch(self: &Arc<Self>) {
        let notes = Arc::clone(&self.review_notes);
        self.runtime.spawn_blocking(move || {
            if let Err(error) = notes.tidy() {
                eprintln!("Couldn't clear out old review comments: {error}");
            }
        });
        let work = Arc::clone(self);
        self.runtime.spawn(async move {
            {
                let _round = work.round.lock().await;
                work.load_token().await;
                work.reconnect().await;
            }
            if lock(&work.settings).login.is_none() {
                work.learn_login().await;
            }
            work.run_round().await;
        });
    }

    // A vault opened, at launch or on a switch: its own mirror, then a round.
    pub fn opened(self: &Arc<Self>, root: PathBuf) {
        let work = Arc::clone(self);
        self.runtime.spawn(async move {
            {
                let _round = work.round.lock().await;
                work.open(&root).await;
            }
            work.run_round().await;
        });
    }

    // The window came back to the foreground; a round unless one ran a moment ago.
    pub fn foreground(self: &Arc<Self>) {
        {
            let mut last = lock(&self.last_foreground);
            if last.is_some_and(|at| at.elapsed() < FOREGROUND_GAP) {
                return;
            }
            *last = Some(Instant::now());
        }
        let work = Arc::clone(self);
        self.runtime.spawn(async move { work.run_round().await });
    }

    // Refresh now: a round after any running one, then the status it left.
    pub async fn refresh_now(self: &Arc<Self>) -> GitHubStatus {
        self.run_round().await;
        self.status()
    }

    pub fn status(&self) -> GitHubStatus {
        lock(&self.status).clone()
    }

    pub fn info(&self) -> GitHubInfo {
        let token = match &*lock(&self.token) {
            Token { value: None, .. } => TokenState::None,
            Token { saved: true, .. } => TokenState::Saved,
            Token { saved: false, .. } => TokenState::Session,
        };
        let settings = lock(&self.settings).clone();
        GitHubInfo {
            token,
            repos: union(&settings.local_repos, &lock(&self.space_repos)),
            local_repos: settings.local_repos,
            agent_repos: settings.agent_repos,
        }
    }

    // The repositories to mirror: Local's links, then the spaces' not already among them.
    fn mirrored(&self) -> Vec<RepoName> {
        let local = lock(&self.settings).local_repos.clone();
        union(&local, &lock(&self.space_repos))
    }

    // The work token's GitHub login; None until GitHub has said, and once it is removed.
    pub(crate) fn account(&self) -> Option<String> {
        self.signed_in().0
    }

    // The same with the token's `sign_in`, both of one moment.
    pub(crate) fn signed_in(&self) -> (Option<String>, u32) {
        let token = lock(&self.token);
        let login = lock(&self.settings).login.clone();
        let login = login.filter(|_| !self.review_notes.is_removed());
        (login, token.sign_in)
    }

    // Whether `token` is the work token, so it is never also kept as the admin token.
    pub fn holds_token(&self, token: &str) -> bool {
        same_token(lock(&self.token).value.as_deref(), token)
    }

    pub fn handle(self: &Arc<Self>) -> GitHubHandle {
        GitHubHandle {
            work: Arc::clone(self),
        }
    }

    // Keeps `token` in the credential store (this session only if it refuses), then reaches
    // GitHub with it. `Err` names what is wrong with it, never the token; a saved token the
    // store can neither replace nor forget stays in use.
    pub async fn set_token(self: &Arc<Self>, token: &str) -> Result<GitHubInfo, String> {
        let token = token.trim().to_owned();
        if !looks_like_token(&token) {
            return Err(NOT_A_TOKEN.to_owned());
        }
        {
            let _round = self.round.lock().await;
            // None for a removed account, which must not come back.
            let login = self.account();
            // A removed account's too, which still says whose repositories are the user's own.
            let last_login = lock(&self.settings).login.clone();
            // Before the removal's marker goes and the store has the new token, so no start ever
            // finds either with the old login.
            self.change_settings(|settings| settings.login = None)
                .map_err(|error| format!("Couldn’t save the GitHub settings: {error}"))?;
            let notes = Arc::clone(&self.review_notes);
            let reopened = self
                .runtime
                .spawn_blocking(move || notes.reopen())
                .await
                .map_err(|error| error.to_string())
                .and_then(|reopened| reopened);
            if let Err(why) = reopened {
                self.put_login_back(last_login);
                return Err(why);
            }
            let had_saved = lock(&self.token).saved;
            let kept = replace_kept(&self.runtime, &self.store, &token, had_saved, "GitHub").await;
            let saved = match kept {
                Ok(saved) => saved,
                Err(why) => {
                    self.put_login_back(login);
                    return Err(why);
                }
            };
            self.swap_token(token, saved);
            self.reconnect().await;
        }
        self.learn_login().await;
        let work = Arc::clone(self);
        self.runtime.spawn(async move { work.run_round().await });
        Ok(self.info())
    }

    // After a new token was refused.
    fn put_login_back(&self, login: Option<String>) {
        if let Err(error) = self.change_settings(|settings| settings.login = login) {
            eprintln!("Couldn't save the GitHub login: {error}");
        }
    }

    // Puts `value` in use, its login unknown in the same step.
    fn swap_token(&self, value: String, saved: bool) {
        let mut token = lock(&self.token);
        // GitHub may have named the old token's user since it was cleared.
        if let Err(error) = self.change_settings(|settings| settings.login = None) {
            eprintln!("Couldn't clear the GitHub login: {error}");
            lock(&self.settings).login = None;
        }
        *token = Token {
            value: Some(value),
            saved,
            sign_in: token.sign_in + 1,
        };
    }

    // Asks GitHub whose the token is, as that decides which repositories start editable.
    // Unknown when GitHub doesn't say, which keeps every repository read-only; the window
    // hears either way.
    async fn learn_login(&self) {
        let Ok(Access {
            token,
            connect,
            sign_in,
        }) = self.live_access(None)
        else {
            return;
        };
        let asked = self
            .runtime
            .spawn_blocking(move || {
                let api = connect(&token)?;
                viewer_login(api.as_ref(), now()).map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|asked| asked);
        let login = asked
            .inspect_err(|error| eprintln!("Couldn't ask GitHub whose token this is: {error}"))
            .ok();
        {
            // Held, so the token can't change under its login.
            let token = lock(&self.token);
            if token.sign_in != sign_in {
                return;
            }
            if let Err(error) = self.change_settings(|settings| settings.login = login) {
                eprintln!("Couldn't save the GitHub login: {error}");
            }
        }
        (self.notify)(GitHubEvent::Changed);
    }

    // The lock of each mirrored repository, then of each of `also` not among them.
    pub fn lock_states(&self, also: &[RepoName]) -> Vec<RepoLock> {
        let repos = union(&self.mirrored(), also);
        let settings = lock(&self.settings).clone();
        repos
            .iter()
            .map(|repo| self.locks.state(&settings, repo))
            .collect()
    }

    fn lock_state(&self, repo: &RepoName) -> RepoLock {
        self.locks.state(&lock(&self.settings), repo)
    }

    // Refuses a human write to a read-only repository; agents have their own allowlist.
    pub fn check_editable(&self, repo: &RepoName) -> Result<(), RepoLocked> {
        self.locks.check(&lock(&self.settings), repo)
    }

    // Editable for 30 minutes, or until the app closes.
    pub fn unlock_repo(&self, repo: &RepoName) -> RepoLock {
        self.locks.unlock(repo);
        self.lock_state(repo)
    }

    // Read-only again now, ending its unlock.
    pub fn relock_repo(&self, repo: &RepoName) -> RepoLock {
        self.locks.relock(repo);
        self.lock_state(repo)
    }

    // Settings' "Always editable"; turned off, the repository is read-only at once.
    pub fn set_always_editable(&self, repo: &RepoName, on: bool) -> std::io::Result<RepoLock> {
        self.change_settings(|settings| settings.set_always_editable(repo, on))?;
        if !on {
            self.locks.relock(repo);
        }
        Ok(self.lock_state(repo))
    }

    // Forgets the token here and in the credential store, and the unsent review comments;
    // queued edits stay queued.
    pub async fn remove_token(&self) -> Result<GitHubInfo, String> {
        let store = Arc::clone(&self.store);
        let notes = Arc::clone(&self.review_notes);
        let forgotten = self
            .runtime
            .spawn_blocking(move || store.clear().map(|()| notes.forget()))
            .await
            .map_err(|error| error.to_string())
            .and_then(|cleared| cleared)?;
        {
            let _round = self.round.lock().await;
            {
                let mut token = lock(&self.token);
                *token = Token {
                    sign_in: token.sign_in + 1,
                    ..Token::default()
                };
            }
            self.reconnect().await;
        }
        self.update(|status| status.problem = Some(Problem::NoToken));
        forgotten.map_err(|error| format!("Couldn't delete unsent review comments: {error}"))?;
        Ok(self.info())
    }

    // The work token, for live calls that keep nothing in the mirror. With a `sign_in`, only the
    // token of that one: checked as it is picked, so no other can take its place in between.
    pub(crate) fn live_access(&self, sign_in: Option<u32>) -> Result<Access, NoAccess> {
        let token = lock(&self.token);
        if sign_in.is_some_and(|given| given != token.sign_in) {
            return Err(NoAccess::OtherToken);
        }
        Ok(Access {
            token: token.value.clone().ok_or(NoAccess::NoToken)?,
            connect: Arc::clone(&self.connect),
            sign_in: token.sign_in,
        })
    }

    // The open vault's mirror file, which a live pull request write refreshes; None while no
    // vault is open.
    pub(crate) fn mirror_path(&self) -> Option<PathBuf> {
        lock(&self.db).clone()
    }

    // The agent allowlist, as typed.
    pub fn set_agent_repos(&self, repos: Vec<RepoName>) -> std::io::Result<GitHubInfo> {
        self.change_settings(|settings| settings.agent_repos = repos)?;
        Ok(self.info())
    }

    // Links `repos` to Local, after those already linked, and refreshes the ones new to the
    // mirror; Local's links after.
    pub fn link_local(self: &Arc<Self>, repos: Vec<RepoName>) -> std::io::Result<Vec<RepoName>> {
        let before = self.mirrored();
        let linked = self.change_settings(|settings| {
            settings.local_repos = union(&settings.local_repos, &repos);
        })?;
        self.refresh_added(&before);
        Ok(linked.local_repos)
    }

    // Unlinks `repo` from Local; its issues stay in the mirror, a cache. Local's links after.
    pub fn unlink_local(&self, repo: &RepoName) -> std::io::Result<Vec<RepoName>> {
        let unlinked = self.change_settings(|settings| {
            settings.local_repos.retain(|linked| linked != repo);
        })?;
        Ok(unlinked.local_repos)
    }

    // The openable spaces' links, from each space list load. Refreshes only the
    // repositories new to the mirror, in a round the handle ends with; None when none are.
    pub fn set_space_repos(self: &Arc<Self>, repos: Vec<RepoName>) -> Option<JoinHandle<()>> {
        let before = self.mirrored();
        *lock(&self.space_repos) = repos;
        self.refresh_added(&before)
    }

    // Saves the settings `change` makes, then keeps them; the settings after.
    fn change_settings(
        &self,
        change: impl FnOnce(&mut GitHubSettings),
    ) -> std::io::Result<GitHubSettings> {
        let mut settings = lock(&self.settings);
        let mut next = settings.clone();
        change(&mut next);
        if next != *settings {
            next.save(&self.data_dir)?;
            *settings = next;
        }
        Ok(settings.clone())
    }

    // A round over the mirrored repositories `before` lacked, if any.
    fn refresh_added(self: &Arc<Self>, before: &[RepoName]) -> Option<JoinHandle<()>> {
        let added: Vec<RepoName> = self
            .mirrored()
            .into_iter()
            .filter(|repo| !before.contains(repo))
            .collect();
        if added.is_empty() {
            return None;
        }
        let work = Arc::clone(self);
        Some(
            self.runtime
                .spawn(async move { work.round_on(Some(added)).await }),
        )
    }

    // The repositories the token reaches, read from GitHub now, for Settings' picker; needs
    // no open vault.
    pub async fn available_repos(&self) -> Result<AvailableRepos, Problem> {
        let token = lock(&self.token).value.clone().ok_or(Problem::NoToken)?;
        let connect = Arc::clone(&self.connect);
        self.runtime
            .spawn_blocking(move || {
                let api = connect(&token).map_err(|message| {
                    eprintln!("Connecting to GitHub failed: {message}");
                    Problem::failed()
                })?;
                available_repos(api.as_ref(), now()).map_err(|error| problem_from(&error))
            })
            .await
            .map_err(|error| {
                eprintln!("Listing GitHub repositories failed: {error}");
                Problem::failed()
            })?
    }

    async fn load_token(&self) {
        let store = Arc::clone(&self.store);
        let loaded = self.runtime.spawn_blocking(move || store.load()).await;
        match loaded {
            Ok(Ok(value)) => {
                let mut token = lock(&self.token);
                token.saved = value.is_some();
                token.value = value;
            }
            Ok(Err(error)) => eprintln!("Couldn't read the GitHub token: {error}"),
            Err(error) => eprintln!("Couldn't read the GitHub token: {error}"),
        }
    }

    // Opens the mirror of the vault at `root`, in place of the last one; under `round`.
    async fn open(&self, root: &Path) {
        let db = root.join(MIRROR_FOLDER).join(MIRROR_FILE);
        *lock(&self.db) = Some(db.clone());
        let reader = Arc::clone(&self.reader);
        let opened = self
            .runtime
            .spawn_blocking(move || {
                if let Some(folder) = db.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                let mirror = Mirror::open(&db, None)
                    .inspect_err(|error| eprintln!("The GitHub mirror didn't open: {error}"))
                    .ok();
                *lock(&reader) = mirror;
            })
            .await;
        if let Err(error) = opened {
            eprintln!("The GitHub mirror didn't open: {error}");
        }
        self.reconnect().await;
        (self.notify)(GitHubEvent::Changed);
    }

    // The mirror replay and refresh use, with the token as it is now; under `round`.
    async fn reconnect(&self) {
        let db = lock(&self.db).clone();
        let token = lock(&self.token).value.clone();
        let (remote, connect) = (Arc::clone(&self.remote), Arc::clone(&self.connect));
        let opened = self
            .runtime
            .spawn_blocking(move || {
                let mirror = match (db, token) {
                    (Some(db), Some(token)) => connect(&token)
                        .and_then(|api| Mirror::open(&db, Some(api)).map_err(|e| e.to_string()))
                        .inspect_err(|error| eprintln!("GitHub can't be reached: {error}"))
                        .ok(),
                    _ => None,
                };
                *lock(&remote) = mirror;
            })
            .await;
        if let Err(error) = opened {
            eprintln!("GitHub can't be reached: {error}");
        }
    }

    async fn run_round(&self) {
        self.round_on(None).await;
    }

    // Replays queued edits, then refreshes `only` those repositories or else every mirrored
    // one; links to issues that got their numbers are rewritten in the notes. One at a time.
    async fn round_on(&self, only: Option<Vec<RepoName>>) {
        let _round = self.round.lock().await;
        self.update(|status| status.refreshing = true);
        let whole = only.is_none();
        let repos = only.unwrap_or_else(|| self.mirrored());
        let has_token = lock(&self.token).value.is_some();
        let remote = Arc::clone(&self.remote);
        let ran = self
            .runtime
            .spawn_blocking(move || {
                let mut slot = lock(&remote);
                let mirror = slot.as_mut()?;
                let replayed = mirror.replay(now());
                let refreshed = mirror
                    .refresh(&repos)
                    .and_then(|report| with_pulls(mirror, &repos, report));
                let moves = mirror.capabilities().is_ok_and(|can| can.status_moves);
                Some((replayed, refreshed, moves))
            })
            .await
            .ok()
            .flatten();
        let Some((replayed, refreshed, moves)) = ran else {
            self.update(|status| {
                status.refreshing = false;
                status.problem = (!has_token).then_some(Problem::NoToken);
            });
            return;
        };
        let problem = problem_of(&replayed, &refreshed);
        let refreshed_all = whole
            && refreshed
                .as_ref()
                .is_ok_and(|report| report.failed.is_empty());
        if let Ok(report) = replayed
            && !report.renumbered.is_empty()
        {
            self.rewrite(report.renumbered).await;
        }
        (self.notify)(GitHubEvent::Changed);
        self.update(|status| {
            status.refreshing = false;
            status.problem = problem;
            status.status_moves = moves;
            if refreshed_all {
                status.last_refreshed = Some(now());
            }
        });
    }

    // Points each side's links at the numbers GitHub gave offline issues (docs/04 §3).
    async fn rewrite(&self, renumbered: Vec<(IssueRef, IssueRef)>) {
        let mut written = Vec::new();
        for (side, queue) in [(Side::Local, &self.local), (Side::Server, &self.server)] {
            let pairs = renumbered.clone();
            if let Ok(paths) = queue.run(move |vault| rewrite_links(vault, &pairs)).await {
                written.extend(paths.iter().map(|path| side.qualify(path)));
            }
        }
        if !written.is_empty() {
            (self.notify)(GitHubEvent::Notes(written));
        }
    }

    // Changes the status, telling the window when it changed.
    fn update(&self, change: impl FnOnce(&mut GitHubStatus)) {
        let changed = {
            let mut status = lock(&self.status);
            let before = status.clone();
            change(&mut status);
            (*status != before).then(|| status.clone())
        };
        if let Some(status) = changed {
            (self.notify)(GitHubEvent::Status(status));
        }
    }
}

// What the desktop agent endpoint uses: the app's mirror and Settings' allowlist.
#[derive(Clone)]
pub struct GitHubHandle {
    work: Arc<GitHubWork>,
}

impl GitHubHandle {
    // Runs `work` on the mirror's reader off the async runtime; reads and queued writes
    // only, as replay and refresh run in the app's rounds.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Mirror) -> T + Send + 'static,
    ) -> Result<T, NoMirror> {
        let reader = Arc::clone(&self.work.reader);
        let ran = self
            .work
            .runtime
            .spawn_blocking(move || lock(&reader).as_mut().map(work))
            .await;
        ran.ok().flatten().ok_or(NoMirror)
    }

    // Whether the mirror's reader is open now.
    pub fn has_mirror(&self) -> bool {
        lock(&self.work.reader).is_some()
    }

    // The repositories agents may write to (docs/04 §4, Guardrails).
    pub fn agent_repos(&self) -> Vec<RepoName> {
        lock(&self.work.settings).agent_repos.clone()
    }

    // Tells the window the mirror changed, after a queued write.
    pub fn changed(&self) {
        (self.work.notify)(GitHubEvent::Changed);
    }
}

// `first`, then those of `then` not already in it, in order.
fn union(first: &[RepoName], then: &[RepoName]) -> Vec<RepoName> {
    let mut repos = first.to_vec();
    for repo in then {
        if !repos.contains(repo) {
            repos.push(repo.clone());
        }
    }
    repos
}

// Printable ASCII with no spaces, as every GitHub token is, and not too long.
pub(crate) fn looks_like_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= MAX_TOKEN_CHARS
        && token.bytes().all(|b| b.is_ascii_graphic())
}

// Saves `token` over the kept one, off the async runtime; Ok(whether it is saved). `Err`
// when the store keeps a token it held (`had_saved`) and could neither replace nor forget.
pub(crate) async fn replace_kept(
    runtime: &Handle,
    store: &Arc<dyn SecretStore>,
    token: &str,
    had_saved: bool,
    which: &str,
) -> Result<bool, String> {
    let store = Arc::clone(store);
    let kept = token.to_owned();
    let replaced = runtime
        .spawn_blocking(move || replace(store.as_ref(), &kept))
        .await
        .map_err(|error| error.to_string())
        .and_then(|replaced| replaced);
    match replaced {
        Ok(saved) => Ok(saved),
        Err(error) if had_saved => {
            eprintln!("The credential store still holds the old {which} token: {error}");
            Err(OLD_TOKEN_KEPT.to_owned())
        }
        Err(error) => {
            eprintln!("The {which} token lasts this session only: {error}");
            Ok(false)
        }
    }
}

// Whether `held` is `token`, compared in constant time.
pub(crate) fn same_token(held: Option<&str>, token: &str) -> bool {
    held.is_some_and(|held| bool::from(held.as_bytes().ct_eq(token.as_bytes())))
}

// The notes whose links to each renumbered issue were rewritten; those left as they were
// are logged.
fn rewrite_links(vault: &mut Vault, pairs: &[(IssueRef, IssueRef)]) -> Vec<String> {
    let mut written = Vec::new();
    for (old, new) in pairs {
        let referencing = match vault.notes_referencing(old) {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("Couldn't find the notes linking to {old}: {error}");
                continue;
            }
        };
        let skipped = match vault.rewrite_gh_ref(old, new, &human()) {
            Ok(skipped) => skipped,
            Err(error) => {
                eprintln!("Couldn't point the links to {old} at {new}: {error}");
                continue;
            }
        };
        for (path, error) in &skipped {
            eprintln!("Left the link to {old} in {path} as it was: {error}");
        }
        written.extend(
            referencing
                .into_iter()
                .filter(|path| !skipped.iter().any(|(left, _)| left == path)),
        );
    }
    written
}

// Refreshes the pull requests of the repositories whose issues just refreshed, into `report`.
// Only the app mirrors them; agents and the server mirror have no use for them.
fn with_pulls(
    mirror: &mut Mirror,
    repos: &[RepoName],
    mut report: RefreshReport,
) -> github_sync::Result<RefreshReport> {
    let reached: Vec<RepoName> = repos
        .iter()
        .filter(|repo| !report.failed.iter().any(|(failed, _)| failed == *repo))
        .cloned()
        .collect();
    let pulls = mirror.refresh_pulls(&reached)?;
    report.pulls = pulls.pulls;
    report.failed.extend(pulls.failed);
    Ok(report)
}

// The round's first problem: refresh's, else replay's.
fn problem_of(
    replayed: &github_sync::Result<ReplayReport>,
    refreshed: &github_sync::Result<RefreshReport>,
) -> Option<Problem> {
    match refreshed {
        Err(error) => Some(problem_from(error)),
        Ok(report) => match report.failed.first() {
            Some((repo, error)) => Some(problem_in(repo, error)),
            None => replayed.as_ref().err().map(problem_from),
        },
    }
}

// A failure of the whole call; `problem_in` reads one repository's.
fn problem_from(error: &Error) -> Problem {
    match error {
        Error::NoToken => Problem::NoToken,
        Error::Api(ApiError::Unauthorized) => Problem::BadToken,
        Error::Api(ApiError::Network(_)) => Problem::Offline,
        Error::Api(ApiError::RateLimited { .. }) => Problem::RateLimited,
        error => {
            eprintln!("GitHub refresh failed: {error}");
            Problem::failed()
        }
    }
}

// GitHub's answer about one repository.
fn problem_in(repo: &RepoName, error: &ApiError) -> Problem {
    let missing_scope = || Problem::MissingScope {
        repo: repo.to_string(),
    };
    match error {
        ApiError::Unauthorized => Problem::BadToken,
        ApiError::Network(_) => Problem::Offline,
        ApiError::RateLimited { .. } => Problem::RateLimited,
        ApiError::Refused {
            status: 403 | 404, ..
        } => missing_scope(),
        error if error.to_string().to_ascii_lowercase().contains("scope") => missing_scope(),
        error => {
            eprintln!("Refreshing {repo} from GitHub failed: {error}");
            Problem::failed()
        }
    }
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use github_sync::{FixtureApi, IssueDraft, NetworkError, Origin};
    use vault_core::{VaultPath, VaultService};

    use std::sync::atomic::Ordering::SeqCst;

    use super::*;
    use crate::agent_token::tests::MemoryStore;

    const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB";
    const OTHER_TOKEN: &str = "ghp_ZYXWVUTSRQPONMLKJIHGFEDCBA9876543210zyxw";

    struct Setup {
        _dirs: (tempfile::TempDir, tempfile::TempDir),
        root: PathBuf,
        data_dir: PathBuf,
        local: VaultService,
        _server: VaultService,
        store: Arc<MemoryStore>,
        api: FixtureApi,
        heard: Arc<Mutex<Vec<GitHubEvent>>>,
        work: Arc<GitHubWork>,
    }

    fn setup() -> Setup {
        let vault_dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let root = vault_dir.path().join("vault");
        fs::create_dir(&root).unwrap();
        let vault = Vault::open(&root, &data.path().join("cache")).unwrap();
        let local = VaultService::start(Some(vault)).unwrap();
        let server = VaultService::start(None).unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let api = FixtureApi::new();
        let given = api.clone();
        let connect: ApiFactory = Arc::new(move |_| Ok(Box::new(given.clone()) as Box<_>));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let events = Arc::clone(&heard);
        let notify: GitHubNotify = Arc::new(move |event| lock(&events).push(event));
        let data_dir = data.path().join("app");
        let work = GitHubWork::new(
            data_dir.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            connect,
            notify,
            (local.queue(), server.queue()),
            Handle::current(),
        );
        Setup {
            _dirs: (vault_dir, data),
            root,
            data_dir,
            local,
            _server: server,
            store,
            api,
            heard,
            work,
        }
    }

    // Opens the vault's mirror with the kept token, as launch does.
    async fn launched(setup: &Setup) {
        let _round = setup.work.round.lock().await;
        setup.work.load_token().await;
        setup.work.open(&setup.root).await;
    }

    fn push(api: &FixtureApi, name: &str, vars: &[(&str, &str)]) {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../github-sync/tests/fixtures/{name}.json"));
        let mut json = fs::read_to_string(file).unwrap();
        for (key, value) in vars {
            json = json.replace(&format!("{{{{{key}}}}}"), value);
        }
        api.push_json(&json).unwrap();
    }

    fn repo() -> RepoName {
        RepoName::parse("o/r").unwrap()
    }

    // GitHub's answer to whose the token is.
    fn push_login(api: &FixtureApi, status: u16, body: serde_json::Value) {
        let exchange = serde_json::json!([{
            "method": "GET",
            "path": "/user",
            "response": { "status": status, "body": body },
        }]);
        api.push_json(&exchange.to_string()).unwrap();
    }

    // Every file under `dir`, as bytes.
    fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
        found
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refresh_now_brings_the_mirror_up_to_date_and_says_when() {
        let setup = setup();
        *setup.store.kept.lock().unwrap() = Some(TOKEN.to_owned());
        lock(&setup.work.settings).local_repos = vec![repo()];
        launched(&setup).await;
        push(&setup.api, "repo_meta", &[]);
        push(&setup.api, "issues_first", &[]);
        push(&setup.api, "items_first", &[]);
        push(&setup.api, "pulls_first", &[]);

        let status = setup.work.refresh_now().await;
        assert_eq!(setup.api.pending(), 0);
        assert!(!status.refreshing);
        assert_eq!(status.problem, None);
        assert!(status.last_refreshed.is_some());
        let issue = IssueRef::parse("o/r#1").unwrap();
        let handle = setup.work.handle();
        let brief = handle.run(move |mirror| mirror.brief(&issue)).await;
        assert_eq!(brief.unwrap().unwrap().unwrap().title, "First");
        let pulls = handle.run(|mirror| mirror.pulls(&[repo()], None)).await;
        assert_eq!(pulls.unwrap().unwrap().len(), 4);
        let heard = lock(&setup.heard);
        assert!(heard.contains(&GitHubEvent::Changed));
        assert!(heard.contains(&GitHubEvent::Status(status)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_mirror_set_is_local_then_spaces_and_only_new_repos_are_refreshed() {
        let setup = setup();
        *setup.store.kept.lock().unwrap() = Some(TOKEN.to_owned());
        lock(&setup.work.settings).local_repos = vec![repo()];
        launched(&setup).await;
        let two = RepoName::parse("o/two").unwrap();
        let exchange = serde_json::json!([{
            "method": "POST",
            "path": "/graphql",
            "body_contains": ["query RepoMeta", "\"name\":\"two\",\"owner\":\"o\""],
            "response": { "status": 404, "body": { "message": "Not Found" } },
        }]);
        setup.api.push_json(&exchange.to_string()).unwrap();

        let round = setup.work.set_space_repos(vec![two.clone(), repo()]);
        round.expect("o/two is new").await.unwrap();
        assert_eq!(setup.api.pending(), 0);
        assert_eq!(setup.api.requests().len(), 1);
        let info = setup.work.info();
        assert_eq!(info.repos, [repo(), two]);
        assert_eq!(info.local_repos, [repo()]);
        // A round over some repositories isn't a full refresh.
        assert_eq!(setup.work.status().last_refreshed, None);

        // o/two drops out; nothing is new, so nothing is refreshed.
        assert!(setup.work.set_space_repos(vec![repo()]).is_none());
        assert_eq!(setup.work.info().repos, [repo()]);
        assert_eq!(setup.api.requests().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_newly_linked_repository_brings_its_pull_requests_too() {
        let setup = setup();
        *setup.store.kept.lock().unwrap() = Some(TOKEN.to_owned());
        launched(&setup).await;
        for name in ["repo_meta", "issues_first", "items_first", "pulls_first"] {
            push(&setup.api, name, &[]);
        }

        let round = setup.work.set_space_repos(vec![repo()]);
        round.expect("o/r is new").await.unwrap();
        assert_eq!(setup.api.pending(), 0);
        let handle = setup.work.handle();
        let open = handle
            .run(|mirror| mirror.pulls(&[repo()], Some(github_sync::PullState::Open)))
            .await;
        let open: Vec<String> = open
            .unwrap()
            .unwrap()
            .into_iter()
            .map(|pull| pull.pull.to_string())
            .collect();
        assert_eq!(open, ["o/r#12", "o/r#9"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn local_links_are_saved_each_once_and_unlinked() {
        let setup = setup();
        let two = RepoName::parse("o/two").unwrap();
        let linked = setup.work.link_local(vec![repo(), repo()]).unwrap();
        assert_eq!(linked, [repo()]);
        let linked = setup.work.link_local(vec![two.clone(), repo()]).unwrap();
        assert_eq!(linked, [repo(), two.clone()]);
        assert_eq!(GitHubSettings::load(&setup.data_dir).local_repos, linked);

        let left = [two];
        assert_eq!(setup.work.unlink_local(&repo()).unwrap(), left);
        assert_eq!(setup.work.unlink_local(&repo()).unwrap(), left);
        assert_eq!(GitHubSettings::load(&setup.data_dir).local_repos, left);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_token_a_round_says_so_and_reads_still_work() {
        let setup = setup();
        lock(&setup.work.settings).local_repos = vec![repo()];
        launched(&setup).await;
        let status = setup.work.refresh_now().await;
        assert_eq!(status.problem, Some(Problem::NoToken));
        assert_eq!(status.last_refreshed, None);
        let listed = setup.work.handle().run(|mirror| mirror.repos()).await;
        assert!(listed.unwrap().unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_picker_lists_what_the_token_reaches_and_says_why_not_without_one() {
        let setup = setup();
        assert_eq!(setup.work.available_repos().await, Err(Problem::NoToken));

        *setup.store.kept.lock().unwrap() = Some(TOKEN.to_owned());
        setup.work.load_token().await;
        let exchange = serde_json::json!([{
            "method": "GET",
            "path": "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100&page=1",
            "response": { "status": 200, "body": [{ "full_name": "o/r", "private": true }] },
        }]);
        setup.api.push_json(&exchange.to_string()).unwrap();
        let listed = setup.work.available_repos().await.unwrap();
        assert_eq!(listed.repos.len(), 1);
        assert_eq!(listed.repos[0].name, repo());
        assert!(!listed.more);

        let refused = serde_json::json!([{
            "method": "GET",
            "path": "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100&page=1",
            "response": { "status": 401, "body": { "message": "Bad credentials" } },
        }]);
        setup.api.push_json(&refused.to_string()).unwrap();
        assert_eq!(setup.work.available_repos().await, Err(Problem::BadToken));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_offline_issue_getting_its_number_rewrites_the_notes_linking_to_it() {
        let setup = setup();
        *setup.store.kept.lock().unwrap() = Some(TOKEN.to_owned());
        launched(&setup).await;
        let draft = IssueDraft {
            title: "Plan".to_owned(),
            body: "Steps".to_owned(),
            labels: vec!["bug".to_owned()],
            ..Default::default()
        };
        let queued = setup
            .work
            .handle()
            .run(move |mirror| mirror.create_issue(&repo(), &draft, Origin::Human))
            .await
            .unwrap()
            .unwrap();
        let local = queued.target.to_string();
        let text = format!("# Plan\n\n- [[gh:{local}]]\n");
        setup
            .local
            .run(move |vault| {
                let path = VaultPath::parse("plan.md").unwrap();
                vault.save(&path, text.as_bytes(), None, &human()).unwrap();
            })
            .await
            .unwrap();

        push(&setup.api, "create_plan", &[("op_id", &queued.op_id)]);
        setup.work.refresh_now().await;
        assert_eq!(setup.api.pending(), 0);
        let written = setup
            .local
            .run(|vault| vault.read(&VaultPath::parse("plan.md").unwrap()).unwrap().0)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8(written).unwrap(),
            "# Plan\n\n- [[gh:o/r#3]]\n"
        );
        assert!(lock(&setup.heard).contains(&GitHubEvent::Notes(vec!["plan.md".to_owned()])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_token_is_kept_only_in_the_credential_store() {
        let setup = setup();
        setup.work.set_agent_repos(vec![repo()]).unwrap();
        launched(&setup).await;
        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        let info = setup.work.set_token(&format!(" {TOKEN}\n")).await.unwrap();
        assert_eq!(info.token, TokenState::Saved);
        assert!(!serde_json::to_string(&info).unwrap().contains(TOKEN));
        assert_eq!(setup.store.kept.lock().unwrap().as_deref(), Some(TOKEN));
        // Waits for the round the token started: nothing to refresh, nothing queued.
        setup.work.refresh_now().await;
        for dir in [&setup.root, &setup.data_dir] {
            for (path, bytes) in files(dir) {
                let held = bytes.windows(TOKEN.len()).any(|at| at == TOKEN.as_bytes());
                assert!(!held, "{} holds the token", path.display());
            }
        }
        assert!(setup.root.join(".cortex/github.db").exists());

        let info = setup.work.remove_token().await.unwrap();
        assert_eq!(info.token, TokenState::None);
        assert_eq!(*setup.store.kept.lock().unwrap(), None);
        assert_eq!(setup.work.status().problem, Some(Problem::NoToken));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn removing_the_token_deletes_unsent_review_comments_and_another_account_does_not() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "ada" }));
        setup.work.set_token(TOKEN).await.unwrap();
        assert_eq!(setup.work.account().as_deref(), Some("ada"));
        let folder = setup.data_dir.join("review-notes");
        fs::create_dir_all(folder.join("ada")).unwrap();
        fs::write(folder.join("ada/a1.v1.json"), "{}").unwrap();

        push_login(&setup.api, 200, serde_json::json!({ "login": "grace" }));
        setup.work.set_token(TOKEN).await.unwrap();
        assert_eq!(setup.work.account().as_deref(), Some("grace"));
        assert!(folder.join("ada/a1.v1.json").exists());

        setup.work.remove_token().await.unwrap();
        assert!(!folder.join("ada").exists());
        assert_eq!(setup.work.account(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn words_go_out_only_with_the_token_they_were_written_under() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "ada" }));
        setup.work.set_token(TOKEN).await.unwrap();
        let (account, ada) = setup.work.signed_in();
        assert_eq!(account.as_deref(), Some("ada"));
        let token_of = |sign_in| {
            let access = setup.work.live_access(Some(sign_in));
            access.map(|access| access.token)
        };
        assert_eq!(token_of(ada).unwrap(), TOKEN);

        // GitHub doesn't say whose the new token is; it works all the same.
        push_login(&setup.api, 500, serde_json::json!({}));
        setup.work.set_token(OTHER_TOKEN).await.unwrap();
        let (account, unknown) = setup.work.signed_in();
        assert_eq!(account, None);
        assert_eq!(token_of(ada), Err(NoAccess::OtherToken));
        assert_eq!(token_of(unknown).unwrap(), OTHER_TOKEN);

        setup.work.remove_token().await.unwrap();
        assert_eq!(token_of(unknown), Err(NoAccess::OtherToken));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_token_never_has_the_old_ones_login_while_github_is_asked() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "ada" }));
        setup.work.set_token(TOKEN).await.unwrap();

        // What the app has, in memory and on disk, as GitHub is asked whose the token is.
        let (asked, seen) = std::sync::mpsc::channel();
        let slot: Arc<Mutex<Option<Arc<GitHubWork>>>> = Arc::default();
        let (work, data_dir) = (Arc::clone(&slot), setup.data_dir.clone());
        let api = setup.api.clone();
        let connect: ApiFactory = Arc::new(move |token| {
            if let Some(work) = &*lock(&work)
                && token == OTHER_TOKEN
            {
                let saved = GitHubSettings::load(&data_dir).login;
                asked.send((work.account(), saved)).unwrap();
            }
            Ok(Box::new(api.clone()) as Box<_>)
        });
        let work = GitHubWork::new(
            setup.data_dir.clone(),
            Arc::clone(&setup.store) as Arc<dyn SecretStore>,
            connect,
            Arc::new(|_| {}),
            (setup.local.queue(), setup.local.queue()),
            Handle::current(),
        );
        work.load_token().await;
        assert_eq!(work.account().as_deref(), Some("ada"));
        *lock(&slot) = Some(Arc::clone(&work));
        push_login(&setup.api, 200, serde_json::json!({ "login": "grace" }));
        work.set_token(OTHER_TOKEN).await.unwrap();
        assert_eq!(seen.try_recv().unwrap(), (None, None));
        assert_eq!(work.account().as_deref(), Some("grace"));
        *lock(&slot) = None;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_late_answer_about_the_old_token_is_ignored() {
        let setup = setup();
        // The old token's question waits until the new one is in use.
        let (asked, waits) = std::sync::mpsc::channel();
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let (late, api) = (FixtureApi::new(), setup.api.clone());
        push_login(&late, 200, serde_json::json!({ "login": "ada" }));
        let connect: ApiFactory = Arc::new(move |token| {
            if token == OTHER_TOKEN {
                return Ok(Box::new(api.clone()) as Box<_>);
            }
            asked.send(()).unwrap();
            lock(&gate).recv().unwrap();
            Ok(Box::new(late.clone()) as Box<_>)
        });
        let work = GitHubWork::new(
            setup.data_dir.clone(),
            Arc::clone(&setup.store) as Arc<dyn SecretStore>,
            connect,
            Arc::new(|_| {}),
            (setup.local.queue(), setup.local.queue()),
            Handle::current(),
        );
        let first = Arc::clone(&work);
        let first = tokio::spawn(async move { first.set_token(TOKEN).await });
        tokio::task::spawn_blocking(move || waits.recv().unwrap())
            .await
            .unwrap();

        push_login(&setup.api, 200, serde_json::json!({ "login": "grace" }));
        work.set_token(OTHER_TOKEN).await.unwrap();
        assert_eq!(work.account().as_deref(), Some("grace"));
        go.send(()).unwrap();
        first.await.unwrap().unwrap();
        assert_eq!(work.account().as_deref(), Some("grace"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_removed_account_stays_gone_when_saving_the_next_token_fails() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "ada" }));
        setup.work.set_token(TOKEN).await.unwrap();
        setup.work.remove_token().await.unwrap();

        // A folder in its place, so the settings can't be written.
        let file = setup.data_dir.join("github.json");
        let saved = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        fs::write(file.join("in-the-way"), "").unwrap();
        let refused = setup.work.set_token(OTHER_TOKEN).await.unwrap_err();
        assert!(refused.starts_with("Couldn’t save the GitHub settings"));
        assert_eq!(setup.work.account(), None);

        // Nor does it come back with the next start.
        fs::remove_dir_all(&file).unwrap();
        fs::write(&file, saved).unwrap();
        let again = GitHubWork::new(
            setup.data_dir.clone(),
            Arc::clone(&setup.store) as Arc<dyn SecretStore>,
            Arc::clone(&setup.work.connect),
            Arc::new(|_| {}),
            (setup.local.queue(), setup.local.queue()),
            Handle::current(),
        );
        assert_eq!(again.account(), None);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_token_is_refused_over_undeletable_notes_and_the_folder_is_named() {
        use std::os::unix::fs::PermissionsExt;

        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "ada" }));
        setup.work.set_token(TOKEN).await.unwrap();
        let folder = setup.data_dir.join("review-notes");
        let stuck = folder.join("ada");
        fs::create_dir_all(&stuck).unwrap();
        fs::write(stuck.join("a1.v1.json"), "{}").unwrap();
        let allow = |mode| fs::set_permissions(&stuck, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        setup.work.remove_token().await.unwrap_err();

        let refused = setup.work.set_token(OTHER_TOKEN).await.unwrap_err();
        assert!(refused.contains(&*folder.to_string_lossy()), "{refused}");
        assert_eq!(setup.work.info().token, TokenState::None);
        assert_eq!(*setup.store.kept.lock().unwrap(), None);
        assert_eq!(setup.work.account(), None);
        // Kept, or ada's own repositories would turn read-only.
        let login = lock(&setup.work.settings).login.clone();
        assert_eq!(login.as_deref(), Some("ada"));

        allow(0o700);
        push_login(&setup.api, 200, serde_json::json!({ "login": "grace" }));
        setup.work.set_token(OTHER_TOKEN).await.unwrap();
        assert_eq!(setup.work.account().as_deref(), Some("grace"));
        assert!(!stuck.exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_token_the_store_refuses_lasts_the_session_and_junk_is_refused() {
        let setup = setup();
        let refusing = GitHubWork::new(
            setup.data_dir.clone(),
            Arc::new(MemoryStore::new(false)),
            Arc::clone(&setup.work.connect),
            Arc::new(|_| {}),
            (setup.local.queue(), setup.local.queue()),
            Handle::current(),
        );
        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        let info = refusing.set_token(TOKEN).await.unwrap();
        assert_eq!(info.token, TokenState::Session);
        assert!(refusing.set_token("two words").await.is_err());
        assert!(refusing.set_token("").await.is_err());
        assert_eq!(refusing.info().token, TokenState::Session);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_replacing_token_the_store_refuses_forgets_the_saved_one() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        setup.work.set_token(TOKEN).await.unwrap();
        setup.store.refuse_saves.store(true, SeqCst);
        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        let info = setup.work.set_token(OTHER_TOKEN).await.unwrap();
        assert_eq!(info.token, TokenState::Session);
        assert!(setup.work.holds_token(OTHER_TOKEN));
        assert_eq!(*setup.store.kept.lock().unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_saved_token_the_store_can_neither_replace_nor_forget_stays_in_use() {
        let setup = setup();
        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        setup.work.set_token(TOKEN).await.unwrap();
        setup.store.available.store(false, SeqCst);
        let refused = setup.work.set_token(OTHER_TOKEN).await.unwrap_err();
        assert_eq!(refused, OLD_TOKEN_KEPT);
        assert!(setup.work.holds_token(TOKEN));
        assert_eq!(setup.work.account().as_deref(), Some("o"));
        assert_eq!(setup.work.info().token, TokenState::Saved);
        assert_eq!(setup.store.kept.lock().unwrap().as_deref(), Some(TOKEN));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_token_decides_which_repositories_start_editable() {
        let setup = setup();
        let theirs = RepoName::parse("team/site").unwrap();
        setup.work.link_local(vec![repo(), theirs.clone()]).unwrap();
        let editable = |work: &GitHubWork| -> Vec<bool> {
            work.lock_states(&[])
                .iter()
                .map(|state| state.editable)
                .collect()
        };
        assert_eq!(editable(&setup.work), [false, false]);

        push_login(&setup.api, 200, serde_json::json!({ "login": "o" }));
        setup.work.set_token(TOKEN).await.unwrap();
        assert_eq!(editable(&setup.work), [true, false]);
        assert!(setup.work.check_editable(&repo()).is_ok());
        assert_eq!(
            setup.work.check_editable(&theirs),
            Err(RepoLocked(theirs.clone()))
        );
        assert!(lock(&setup.heard).contains(&GitHubEvent::Changed));
        assert_eq!(
            GitHubSettings::load(&setup.data_dir).login.as_deref(),
            Some("o")
        );

        // A token GitHub won't say the owner of leaves every repository read-only.
        push_login(
            &setup.api,
            401,
            serde_json::json!({ "message": "Bad credentials" }),
        );
        setup.work.set_token(TOKEN).await.unwrap();
        assert_eq!(editable(&setup.work), [false, false]);
        setup.work.refresh_now().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_switches_and_the_unlock_change_one_repository() {
        use crate::github_locks::LockReason;

        let setup = setup();
        lock(&setup.work.settings).login = Some("o".to_owned());
        let theirs = RepoName::parse("team/site").unwrap();
        let reason = |state: RepoLock| state.reason;

        assert_eq!(
            reason(setup.work.unlock_repo(&theirs)),
            LockReason::Unlocked
        );
        assert_eq!(reason(setup.work.relock_repo(&theirs)), LockReason::Locked);
        let on = setup.work.set_always_editable(&theirs, true).unwrap();
        assert_eq!(reason(on), LockReason::AlwaysEditable);
        let mine = setup.work.set_always_editable(&repo(), false).unwrap();
        assert_eq!(reason(mine), LockReason::Locked);
        let saved = GitHubSettings::load(&setup.data_dir);
        assert_eq!(saved.always_editable, std::slice::from_ref(&theirs));
        assert_eq!(saved.always_locked, [repo()]);

        // Switched off while unlocked, it is read-only at once.
        setup.work.unlock_repo(&theirs);
        let off = setup.work.set_always_editable(&theirs, false).unwrap();
        assert!(!off.editable);
        // Asked for, a repository not linked anywhere has a lock too.
        let states = setup.work.lock_states(std::slice::from_ref(&theirs));
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].repo, theirs);
    }

    #[test]
    fn refresh_failures_read_as_plain_problems() {
        let repo = repo();
        assert_eq!(
            problem_in(&repo, &ApiError::Unauthorized),
            Problem::BadToken
        );
        let offline = ApiError::Network(NetworkError("timed out".to_owned()));
        assert_eq!(problem_in(&repo, &offline), Problem::Offline);
        let limited = ApiError::RateLimited {
            until: 1_800_000_000,
        };
        assert_eq!(problem_in(&repo, &limited), Problem::RateLimited);
        let refused = ApiError::Refused {
            status: 404,
            message: "Not Found".to_owned(),
        };
        assert_eq!(
            problem_in(&repo, &refused),
            Problem::MissingScope {
                repo: "o/r".to_owned()
            }
        );
        // GraphQL names a missing scope only in words.
        let worded = ApiError::Invalid("needs the read:project Scope".to_owned());
        assert_eq!(
            problem_in(&repo, &worded),
            Problem::MissingScope {
                repo: "o/r".to_owned()
            }
        );
        let server = ApiError::Server { status: 502 };
        assert_eq!(
            problem_in(&repo, &server),
            Problem::Failed {
                message: "GitHub didn’t answer. Try again in a minute.".to_owned()
            }
        );
    }
}
