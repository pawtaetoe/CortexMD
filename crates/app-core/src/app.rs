// The app's state and its launch: one `App` a shell holds and calls, whose methods match
// the window's commands.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(feature = "desktop")]
use cortex_mcp::{AgentIdentity, CortexMcp, SystemClock};
use tokio::runtime::Handle;
use vault_core::{Vault, VaultError, VaultPath, VaultQueue, VaultService};

#[cfg(feature = "desktop")]
use crate::agent_endpoint::AgentAccess;
#[cfg(feature = "desktop")]
use crate::agent_github::AppGitHubHost;
#[cfg(feature = "desktop")]
use crate::agent_host::AppVaultHost;
use crate::comment_queue::CommentQueue;
use crate::events::{
    EventSink, GITHUB_CHANGED, GITHUB_STATUS, HELD_REMOVALS, PRESENCE, SHARED_CHANGED,
    SHARED_PAGES_CHANGED, SHARED_REMOVED, SPACE_REMOVED, SPACES_CHANGED, SYNC_STATUS,
    UNSAVED_PAGES, VAULT_CHANGED, emit,
};
use crate::github::{GitHubEvent, GitHubWork};
use crate::github_admin::GitHubAdmin;
use crate::github_admin_gate::UnlockGate;
use crate::join_link::PendingJoin;
use crate::left_edits::Leaving;
#[cfg(feature = "desktop")]
use crate::lock;
use crate::orphans::Orphans;
use crate::peers::PeerBook;
use crate::presence::{Editing, Presence};
use crate::public_links::LinkAddresses;
use crate::secret_store::SecretStore;
use crate::server_copies::move_old_copies;
use crate::server_events::ServerEvents;
use crate::server_link::{ServerLink, ServerSettings};
use crate::sides::{Side, Sides};
use crate::spaces::{Space, SpaceEvent, SpaceManager, SpaceSetup};
use crate::sync_runner::{SyncEvent, Syncer, SyncerSetup, UnsavedPage};
#[cfg(feature = "desktop")]
use crate::watcher::VaultWatcher;
use crate::{LOCAL_USER, open_renaming, server_commands, vault_place};

const DEVICE_ID_FILE: &str = "device-id";
// Notes the launch pass takes into history per turn on the vault thread, so commands and
// the watcher wait at most a moment in between.
const ADOPT_CHUNK: usize = 25;

// Where the app keeps things on this device.
// - `home`: the user's home folder, never itself a vault; None where there is none.
// - `default_vault`: `<home>/CortexMD` on desktop; the app's own on mobile, so no storage
//   permission is needed (docs/03 §5): `<app data>/CortexMD` on Android, and
//   `Documents/CortexMD` on iOS, where the Files app shows it.
#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub home: Option<PathBuf>,
    pub default_vault: PathBuf,
}

// The kind of device: on a phone or tablet the Admin tier waits behind an unlock (docs/04
// §5, Unlock Gate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Desktop,
    Mobile,
}

// Where the app's secrets are kept: the credential store on desktop and iOS, private files
// on Android (docs/03 §5).
pub struct Stores {
    pub device_token: Arc<dyn SecretStore>,
    pub github_token: Arc<dyn SecretStore>,
    pub github_admin_token: Arc<dyn SecretStore>,
    // The full addresses of the public links this device made (docs/06 §10, Code).
    pub link_addresses: Arc<dyn LinkAddresses>,
    // The local MCP endpoint's bearer token (docs/02 §6).
    #[cfg(feature = "desktop")]
    pub agent_token: Arc<dyn SecretStore>,
}

impl Stores {
    // Every secret in a file in `data_dir`, never the OS credential store: Android until its
    // Keystore holds them, and tests and benches, which must not touch the user's keyring.
    pub fn in_files(data_dir: &Path) -> Self {
        use crate::public_links::FileAddresses;
        use crate::secret_store::SecretFile;

        let dir = data_dir.to_path_buf();
        Self {
            device_token: Arc::new(SecretFile::device(dir.clone())),
            github_token: Arc::new(SecretFile::github(dir.clone())),
            github_admin_token: Arc::new(SecretFile::github_admin(dir.clone())),
            link_addresses: Arc::new(FileAddresses {
                data_dir: dir.clone(),
            }),
            #[cfg(feature = "desktop")]
            agent_token: Arc::new(SecretFile::agent(dir)),
        }
    }
}

// What a shell may leave out at launch.
// - `agent_endpoint`: starts the loopback MCP endpoint (desktop); tests and benches turn it
//   off, so two runs never fight over its port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartOptions {
    pub agent_endpoint: bool,
}

impl Default for StartOptions {
    fn default() -> Self {
        Self {
            agent_endpoint: true,
        }
    }
}

pub struct App {
    // The Local side's open vault, which a switch swaps on its thread (docs/03 §2), and the
    // Server side's copy while a server is on and paired (docs/02 §4).
    pub(crate) sides: Sides,
    // The server the Server side belongs to.
    pub(crate) server: Arc<ServerLink>,
    // A sign-in or new address waiting for an answer, as it leaves unsynced edits behind.
    pub(crate) leaving: Leaving,
    // Syncs the Server side with it.
    pub(crate) syncer: Arc<Syncer>,
    // The spaces this user is in, each a synced root of its own (docs/06 §1).
    pub(crate) spaces: Arc<SpaceManager>,
    // The server's event stream, starting rounds on every root.
    pub(crate) events: Arc<ServerEvents>,
    // Who is editing which space or shared page.
    pub(crate) presence: Arc<Presence>,
    // Comment operations on space and shared pages, in order, kept while offline.
    pub(crate) comments: Arc<CommentQueue>,
    // Where the Server side's copy keeps its index if it ever opens read-only, apart from
    // the Local side's, as opening one vault clears the others' there.
    pub(crate) server_index_cache: PathBuf,
    // Names this device's conflict copies (docs/03 §2).
    pub(crate) device_id: String,
    // Watches the open vault for outside edits; None if it couldn't start.
    #[cfg(feature = "desktop")]
    pub(crate) watcher: Mutex<Option<VaultWatcher>>,
    // The folder picked in the vault panel, waiting to be opened; the window never names one.
    pub(crate) chosen: Mutex<Option<PathBuf>>,
    // The folder that couldn't open at launch, until another vault opens. With no vault
    // open, the window shows why (docs/03 §5).
    pub(crate) unavailable: Mutex<Option<Unavailable>>,
    // Held while a switch runs, so two never overlap.
    pub(crate) switching: tokio::sync::Mutex<()>,
    // Held while the list of opened vaults or the launch choice changes, so none is lost.
    pub(crate) listing: Mutex<()>,
    // Where a read-only vault keeps its index, in the app's cache folder.
    pub(crate) index_cache: PathBuf,
    // The local MCP endpoint for agents on this device (docs/02 §6).
    #[cfg(feature = "desktop")]
    pub(crate) agents: Arc<AgentAccess>,
    // Held while shared text is captured, so a resume never captures a share twice.
    pub(crate) sharing: tokio::sync::Mutex<()>,
    // Held while a Notion import runs, so two never overlap.
    pub(crate) importing: tokio::sync::Mutex<()>,
    // The GitHub Work tier's mirror of the open vault (docs/04 §3).
    pub(crate) github: Arc<GitHubWork>,
    // The GitHub Admin tier's token and unlock gate (docs/04 §5).
    pub(crate) github_admin: Arc<GitHubAdmin>,
    // Peers kept on the device: the user's without a server, else the server's for offline
    // pickers (docs/06 §11).
    pub(crate) peers: PeerBook,
    // A `cortexmd://join` link opened from another app, until the window takes it.
    pub(crate) join: PendingJoin,
    // The full addresses of the public links this device made (docs/06 §10, Code).
    pub(crate) links: Arc<dyn LinkAddresses>,
    pub(crate) paths: AppPaths,
    pub(crate) sink: Arc<dyn EventSink>,
    // The runtime background work and blocking calls run on.
    pub(crate) runtime: Handle,
}

// Why a vault folder couldn't open at launch.
// - `default`: it is `<home>/CortexMD`, which Try again may make if it's missing.
#[derive(Clone, Debug)]
pub struct Unavailable {
    pub(crate) root: PathBuf,
    pub(crate) reason: String,
    pub(crate) default: bool,
}

// The default vault, made if missing.
fn open_vault(root: &Path, index_cache: &Path) -> Result<Vault, VaultError> {
    fs::create_dir_all(root)?;
    open_renaming(root, index_cache)
}

// Why the vault at `root` didn't open, for the user; the full error goes to the log.
fn failed(root: PathBuf, error: &VaultError, default: bool) -> Unavailable {
    eprintln!("Couldn't open the vault at {}: {error}", root.display());
    let reason = vault_place::open_failure(error);
    Unavailable {
        root,
        reason,
        default,
    }
}

// The vault to open at launch, and the folder that couldn't open, if any: the chosen folder
// if it still is a vault, else the default with the reason. A folder that is gone is never
// made again. If neither opens, no vault is open and the window says why.
fn open_at_launch(
    saved: Option<PathBuf>,
    default: &Path,
    index_cache: &Path,
) -> (Option<Vault>, Option<Unavailable>) {
    let unavailable = match saved {
        None => match open_vault(default, index_cache) {
            Ok(vault) => return (Some(vault), None),
            Err(error) => failed(default.to_path_buf(), &error, true),
        },
        Some(root) => {
            let unavailable = match vault_place::unusable(&root) {
                Some(reason) => Unavailable {
                    root,
                    reason: reason.to_owned(),
                    default: false,
                },
                None => match open_renaming(&root, index_cache) {
                    Ok(vault) => return (Some(vault), None),
                    Err(error) => failed(root, &error, false),
                },
            };
            match open_vault(default, index_cache) {
                Ok(vault) => return (Some(vault), Some(unavailable)),
                // The chosen folder is the one to show and try again.
                Err(error) => eprintln!("The default vault didn't open either: {error}"),
            }
            unavailable
        }
    };
    (None, Some(unavailable))
}

// A random id made on first launch and kept in the app's data folder.
fn device_id(data_dir: &Path) -> io::Result<String> {
    let file = data_dir.join(DEVICE_ID_FILE);
    match fs::read_to_string(&file) {
        Ok(id) if !id.trim().is_empty() => Ok(id.trim().to_owned()),
        Ok(_) => write_device_id(data_dir, &file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => write_device_id(data_dir, &file),
        Err(error) => Err(error),
    }
}

fn write_device_id(data_dir: &Path, file: &Path) -> io::Result<String> {
    // Eight hex chars keep conflict-copy names short.
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
    fs::create_dir_all(data_dir)?;
    fs::write(file, &id)?;
    Ok(id)
}

// Notes whose outside change could not be read; the next change or launch tries again.
pub(crate) fn report_unadopted(failed: &[(VaultPath, VaultError)]) {
    for (path, error) in failed {
        eprintln!("Couldn't keep {} in history: {error}", path.as_str());
    }
}

// Takes into history what other apps changed while the vault at `root` was closed, and on
// its first open keeps a copy of every note, a chunk at a time after the window is up.
// Stops if another vault opens meanwhile; that one has its own pass.
async fn adopt_since_last_open(local: VaultQueue, root: PathBuf) {
    let at = root.clone();
    let pending = match local
        .run(move |vault| (vault.root() == at).then(|| vault.unadopted()))
        .await
    {
        Ok(Some(Ok(paths))) => paths,
        Ok(Some(Err(error))) => {
            eprintln!("Couldn't check for outside changes: {error}");
            return;
        }
        Ok(None) | Err(_) => return,
    };
    for chunk in pending.chunks(ADOPT_CHUNK) {
        let chunk = chunk.to_vec();
        let at = root.clone();
        match local
            .run(move |vault| adopt_chunk(vault, &at, &chunk))
            .await
        {
            Ok(Some(Ok(failed))) => report_unadopted(&failed),
            Ok(Some(Err(error))) => eprintln!("Couldn't keep outside changes in history: {error}"),
            Ok(None) | Err(_) => return,
        }
    }
}

// One chunk of the pass, or None once the vault at `root` is no longer the open one.
fn adopt_chunk(
    vault: &mut Vault,
    root: &Path,
    chunk: &[String],
) -> Option<Result<Vec<(VaultPath, VaultError)>, VaultError>> {
    (vault.root() == root).then(|| vault.adopt_external(chunk, LOCAL_USER))
}

// The Server side's copy, when a server is on and paired; with none, or if the copy won't
// open, the app starts with the Local side alone and says why in the log. Copies kept as up
// to 0.5.0 are moved first, whether or not one opens.
fn open_server_at_launch(data_dir: &Path, index_cache: &Path) -> Option<Vault> {
    move_old_copies(data_dir)
        .inspect_err(|error| {
            eprintln!("The Server side didn't open, as a copy couldn't be moved: {error}");
        })
        .ok()?;
    let folder = ServerSettings::load(data_dir).copy_folder(data_dir)?;
    server_commands::open_copy(&folder, index_cache)
        .inspect_err(|error| eprintln!("The Server side didn't open: {error:?}"))
        .ok()
}

// The tools over the app's own vault threads, one per side, and its GitHub mirror, acting as
// this device's agent; the window hears of their writes as of another app's (docs/02 §6).
#[cfg(feature = "desktop")]
fn agent_access(
    sink: &Arc<dyn EventSink>,
    (sides, spaces): (&Sides, &Arc<SpaceManager>),
    github: &Arc<GitHubWork>,
    device_id: &str,
    (data_dir, store): (PathBuf, Arc<dyn SecretStore>),
) -> AgentAccess {
    let sink = Arc::clone(sink);
    let changed = Arc::new(move |paths: Vec<String>| {
        emit(sink.as_ref(), VAULT_CHANGED, paths);
    });
    let identity = AgentIdentity {
        user: LOCAL_USER.to_owned(),
        device_id: device_id.to_owned(),
    };
    let spaces = Arc::clone(spaces);
    let host = AppVaultHost::new(
        (sides.local.queue(), sides.server.queue()),
        (
            Arc::clone(&sides.roots),
            Arc::new(move || spaces.for_agents()),
        ),
        changed,
    );
    let mcp = CortexMcp::new(Arc::new(host), identity, Arc::new(SystemClock))
        .with_github(Arc::new(AppGitHubHost::new(github.handle())));
    AgentAccess::new(data_dir, mcp, store)
}

// GitHub over HTTPS with the token given.
fn github_https() -> crate::github::ApiFactory {
    Arc::new(|token: &str| {
        let api = github_sync::HttpApi::new(token).map_err(|error| error.to_string())?;
        Ok(Box::new(api) as Box<dyn github_sync::GitHubApi>)
    })
}

// The Admin tier; on Android and iOS behind the unlock gate.
fn github_admin(
    store: Arc<dyn SecretStore>,
    platform: Platform,
    runtime: &Handle,
) -> Arc<GitHubAdmin> {
    let gate = UnlockGate::new(platform == Platform::Mobile, Arc::new(crate::github::now));
    GitHubAdmin::new(store, github_https(), gate, runtime.clone())
}

// The GitHub mirror over HTTPS; the window hears its status and changes, and notes a
// renumbering rewrote as other apps' edits.
fn github_work(
    sink: &Arc<dyn EventSink>,
    sides: &Sides,
    (data_dir, store): (&Path, Arc<dyn SecretStore>),
    runtime: &Handle,
) -> Arc<GitHubWork> {
    let sink = Arc::clone(sink);
    let notify = Arc::new(move |event: GitHubEvent| match event {
        GitHubEvent::Status(status) => emit(sink.as_ref(), GITHUB_STATUS, status),
        GitHubEvent::Changed => emit(sink.as_ref(), GITHUB_CHANGED, ()),
        GitHubEvent::Notes(paths) => emit(sink.as_ref(), VAULT_CHANGED, paths),
    });
    GitHubWork::new(
        data_dir.to_path_buf(),
        store,
        github_https(),
        notify,
        (sides.local.queue(), sides.server.queue()),
        runtime.clone(),
    )
}

// Sync for the Server side; the window hears its status, and its pulls as other apps' edits.
// After each of its rounds the spaces are listed again, as one may have been made, shared or
// left meanwhile.
fn syncer(
    sink: &Arc<dyn EventSink>,
    (link, sides, spaces): (&Arc<ServerLink>, &Sides, &Arc<SpaceManager>),
    device_id: &str,
    runtime: &Handle,
) -> Arc<Syncer> {
    let sink = Arc::clone(sink);
    let spaces = Arc::clone(spaces);
    let notify = Arc::new(move |event: SyncEvent| match event {
        SyncEvent::Status(status) => emit(sink.as_ref(), SYNC_STATUS, status),
        SyncEvent::Changed(paths) => emit(sink.as_ref(), VAULT_CHANGED, paths),
        SyncEvent::Unsaved { side, pages } => emit_unsaved(sink.as_ref(), &side, &pages),
        SyncEvent::Held(held) => emit(sink.as_ref(), HELD_REMOVALS, held),
        SyncEvent::Finished(_) => spaces.refresh_soon(),
    });
    Syncer::new(SyncerSetup {
        link: Arc::clone(link),
        vault: sides.server.queue(),
        device_id: device_id.to_owned(),
        notify,
        runtime: runtime.clone(),
        space: None,
    })
}

fn emit_unsaved(sink: &dyn EventSink, side: &Side, pages: &[UnsavedPage]) {
    let payload = serde_json::json!({ "side": side.to_string(), "pages": pages });
    emit(sink, UNSAVED_PAGES, payload);
}

// The spaces' linked repositories; a name the server kept that won't parse is skipped.
fn space_repos(spaces: &[Space]) -> Vec<github_sync::RepoName> {
    spaces
        .iter()
        .flat_map(|space| &space.repos)
        .filter_map(|repo| github_sync::RepoName::parse(repo))
        .collect()
}

// The spaces and pages shared with the user on this device; the window hears them listed,
// removed and synced, and the GitHub mirror follows their links. Unsynced edits of a removed
// root go to the Server side, the user's personal vault.
fn space_manager(
    sink: &Arc<dyn EventSink>,
    (link, sides, github): (&Arc<ServerLink>, &Sides, &Arc<GitHubWork>),
    (data_dir, index_cache): (&Path, &Path),
    device_id: &str,
    runtime: &Handle,
) -> Arc<SpaceManager> {
    let sink = Arc::clone(sink);
    let github = Arc::clone(github);
    let notify = Arc::new(move |event: SpaceEvent| {
        let sink = sink.as_ref();
        match event {
            SpaceEvent::Listed(spaces) => {
                github.set_space_repos(space_repos(&spaces));
                emit(sink, SPACES_CHANGED, spaces);
            }
            SpaceEvent::SharedListed(roots) => emit(sink, SHARED_CHANGED, roots),
            SpaceEvent::SharedPages(pages) => emit(sink, SHARED_PAGES_CHANGED, pages),
            SpaceEvent::Removed {
                side: Side::Shared(slug),
                name,
                kept,
            } => emit(
                sink,
                SHARED_REMOVED,
                serde_json::json!({ "slug": slug, "title": name, "kept": kept }),
            ),
            SpaceEvent::Removed {
                side: Side::Space(slug),
                name,
                kept,
            } => emit(
                sink,
                SPACE_REMOVED,
                serde_json::json!({ "slug": slug, "name": name, "kept": kept }),
            ),
            SpaceEvent::Removed { .. } => {}
            SpaceEvent::Changed(paths) => emit(sink, VAULT_CHANGED, paths),
            SpaceEvent::Unsaved { side, pages } => emit_unsaved(sink, &side, &pages),
            SpaceEvent::Held(held) => emit(sink, HELD_REMOVALS, held),
            SpaceEvent::Opened(root) => sink.allow_attachments(&root),
        }
    });
    SpaceManager::new(SpaceSetup {
        link: Arc::clone(link),
        roots: Arc::clone(&sides.roots),
        orphans: Arc::new(Orphans::new(sides.server.queue(), data_dir.to_path_buf())),
        data_dir: data_dir.to_path_buf(),
        index_cache: index_cache.to_path_buf(),
        device_id: device_id.to_owned(),
        runtime: runtime.clone(),
        notify,
    })
}

impl App {
    // Opens the vaults and starts the app's background work on `runtime`: sync, spaces,
    // GitHub, presence and, on desktop, the agent endpoint and the watcher.
    pub fn start(
        paths: AppPaths,
        platform: Platform,
        stores: Stores,
        sink: Arc<dyn EventSink>,
        runtime: Handle,
    ) -> io::Result<Self> {
        Self::start_with(
            paths,
            (platform, stores),
            sink,
            runtime,
            StartOptions::default(),
        )
    }

    // As `start`, leaving out what `options` turns off.
    pub fn start_with(
        paths: AppPaths,
        (platform, stores): (Platform, Stores),
        sink: Arc<dyn EventSink>,
        runtime: Handle,
        options: StartOptions,
    ) -> io::Result<Self> {
        let data_dir = paths.data_dir.clone();
        let saved = vault_place::saved_root(&data_dir).unwrap_or_else(|error| {
            eprintln!("Couldn't read which vault folder was chosen: {error}");
            None
        });
        let index_cache = paths.cache_dir.join("read-only-indexes");
        let (vault, unavailable) = open_at_launch(saved, &paths.default_vault, &index_cache);
        let root = vault.as_ref().map(|vault| vault.root().to_path_buf());
        // Lists a vault opened before there was a list, too.
        if let Some(root) = &root
            && let Err(error) = vault_place::add_known_vault(&data_dir, root)
        {
            eprintln!("Couldn't list the vault folder for switching: {error}");
        }
        let vault = VaultService::start(vault)?;
        let device_id = device_id(&data_dir)?;
        let server = Arc::new(ServerLink::new(data_dir.clone(), stores.device_token));
        let server_index_cache = paths.cache_dir.join("server-read-only-indexes");
        let server_copy = open_server_at_launch(&data_dir, &server_index_cache);
        let server_root = server_copy.as_ref().map(|vault| vault.root().to_path_buf());
        let sides = Sides::new(vault, VaultService::start(server_copy)?)?;
        let github = github_work(&sink, &sides, (&data_dir, stores.github_token), &runtime);
        let github_admin = github_admin(stores.github_admin_token, platform, &runtime);
        let peers = PeerBook::load(&data_dir);
        let spaces = space_manager(
            &sink,
            (&server, &sides, &github),
            (&data_dir, &server_index_cache),
            &device_id,
            &runtime,
        );
        let comments = Arc::new(CommentQueue::new(data_dir.clone()));
        #[cfg(feature = "desktop")]
        let agents = Arc::new(agent_access(
            &sink,
            (&sides, &spaces),
            &github,
            &device_id,
            (data_dir, stores.agent_token),
        ));
        let syncer = syncer(&sink, (&server, &sides, &spaces), &device_id, &runtime);
        let presence_sink = Arc::clone(&sink);
        let presence = Presence::new(
            Arc::clone(&server),
            Arc::clone(&spaces),
            Arc::new(move |editing: Editing| {
                emit(presence_sink.as_ref(), PRESENCE, editing);
            }),
        );
        let events = ServerEvents::new(
            Arc::clone(&server),
            Arc::clone(&syncer),
            Arc::clone(&spaces),
            Arc::clone(&presence),
            Arc::clone(&comments),
        );
        let app = Self {
            sides,
            server,
            leaving: Leaving::default(),
            syncer,
            spaces,
            events,
            presence,
            comments,
            server_index_cache,
            device_id,
            #[cfg(feature = "desktop")]
            watcher: Mutex::new(None),
            chosen: Mutex::new(None),
            unavailable: Mutex::new(unavailable),
            switching: tokio::sync::Mutex::new(()),
            listing: Mutex::new(()),
            index_cache,
            #[cfg(feature = "desktop")]
            agents,
            sharing: tokio::sync::Mutex::new(()),
            importing: tokio::sync::Mutex::new(()),
            github,
            github_admin,
            peers,
            join: PendingJoin::default(),
            links: stores.link_addresses,
            paths,
            sink,
            runtime,
        };
        app.launch(root, server_root, options);
        Ok(app)
    }

    // Starts what runs in the background once the vaults are open.
    fn launch(&self, root: Option<PathBuf>, server_root: Option<PathBuf>, options: StartOptions) {
        self.github.launch();
        // The kept spaces' links, before the server lists them again.
        self.github
            .set_space_repos(space_repos(&self.spaces.list()));
        self.github_admin.launch();
        if let Some(root) = root {
            self.attach(&root);
        }
        if let Some(root) = &server_root {
            self.sink.allow_attachments(root);
        }
        #[cfg(feature = "desktop")]
        if options.agent_endpoint {
            Arc::clone(&self.agents).launch(&self.runtime);
        }
        #[cfg(not(feature = "desktop"))]
        let _ = options;
        let server = Arc::clone(&self.server);
        let syncer = Arc::clone(&self.syncer);
        let spaces = Arc::clone(&self.spaces);
        let events = Arc::clone(&self.events);
        let presence = Arc::clone(&self.presence);
        let runtime = self.runtime.clone();
        let launched = server_root.is_some();
        self.runtime.spawn(async move {
            server.load_token().await;
            syncer.start();
            // The first round, once the token is in.
            if launched {
                syncer.opened().await;
            }
            // The kept spaces open offline, then are listed with the server.
            spaces.open_kept().await;
            spaces.start();
            events.start(&runtime);
            presence.start(&runtime);
            spaces.refresh_soon();
        });
    }

    // Coming back to the window, or to the foreground on mobile, catches up with the server
    // and GitHub.
    pub fn foreground(&self) {
        self.syncer.request();
        self.spaces.request_all();
        self.github.foreground();
    }

    // Hooks the vault just opened at `root` (canonical) up to the app: the window may load
    // its attachments, a watcher follows outside edits on desktop, and history takes in what
    // changed while it was closed. Without a watcher the app still works; outside edits then
    // show when the vault next opens.
    pub(crate) fn attach(&self, root: &Path) {
        self.sink.allow_attachments(root);
        #[cfg(feature = "desktop")]
        {
            let watcher = VaultWatcher::start(
                self.sides.local.queue(),
                Arc::clone(&self.sink),
                self.runtime.clone(),
                root,
            )
            .inspect_err(|error| eprintln!("Not watching the vault for outside edits: {error}"))
            .ok();
            *lock(&self.watcher) = watcher;
        }
        self.github.opened(root.to_path_buf());
        self.runtime.spawn(adopt_since_last_open(
            self.sides.local.queue(),
            root.to_path_buf(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_opens_the_chosen_vault_or_falls_back_without_making_it() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("CortexMD");
        let chosen = dir.path().join("Notes");
        fs::create_dir_all(chosen.join(".cortex")).unwrap();
        let cache = dir.path().join("cache");

        let (vault, unavailable) = open_at_launch(Some(chosen.clone()), &default, &cache);
        assert_eq!(vault.unwrap().root(), fs::canonicalize(&chosen).unwrap());
        assert!(unavailable.is_none());
        assert!(!default.exists());

        let gone = dir.path().join("Unplugged");
        let (vault, unavailable) = open_at_launch(Some(gone.clone()), &default, &cache);
        assert_eq!(vault.unwrap().root(), fs::canonicalize(&default).unwrap());
        let unavailable = unavailable.unwrap();
        assert_eq!(unavailable.root, gone);
        assert!(!unavailable.default);
        assert!(!gone.exists());
    }

    // Windows can't hold the name, so this runs on Unix.
    #[cfg(unix)]
    #[test]
    fn launch_renames_pages_whose_names_wont_work_everywhere() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("Notes");
        fs::create_dir_all(chosen.join(".cortex")).unwrap();
        fs::write(chosen.join("Plan: Q3.md"), "# Plan\n").unwrap();
        let cache = dir.path().join("cache");

        let (vault, _) = open_at_launch(Some(chosen.clone()), &dir.path().join("x"), &cache);
        let renamed = vault.unwrap().take_renamed().renamed;
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0].to, "Plan- Q3.md");
        assert!(chosen.join("Plan- Q3.md").is_file());
    }

    #[test]
    fn launch_opens_no_vault_when_neither_folder_can_be_one() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the default folder would go can't become a vault.
        let default = dir.path().join("CortexMD");
        fs::write(&default, "").unwrap();
        let cache = dir.path().join("cache");

        let (vault, unavailable) = open_at_launch(None, &default, &cache);
        assert!(vault.is_none());
        let unavailable = unavailable.unwrap();
        assert_eq!(unavailable.root, default);
        assert!(unavailable.default);
        assert!(unavailable.reason.contains("not a folder"));

        let gone = dir.path().join("Unplugged");
        let (vault, unavailable) = open_at_launch(Some(gone.clone()), &default, &cache);
        assert!(vault.is_none());
        let unavailable = unavailable.unwrap();
        assert_eq!(unavailable.root, gone);
        assert!(!unavailable.default);
    }

    #[cfg(feature = "desktop")]
    struct NoWindow;

    #[cfg(feature = "desktop")]
    impl EventSink for NoWindow {
        fn emit(&self, _event: &str, _payload: serde_json::Value) {}
    }

    // Started as tests and benches start it: secrets in files, no agent endpoint.
    #[cfg(feature = "desktop")]
    #[test]
    fn an_app_started_without_the_endpoint_keeps_it_off_and_its_secrets_in_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            data_dir: dir.path().join("data"),
            cache_dir: dir.path().join("cache"),
            home: Some(dir.path().to_path_buf()),
            default_vault: dir.path().join("CortexMD"),
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let options = StartOptions {
            agent_endpoint: false,
        };
        let app = App::start_with(
            paths,
            (
                Platform::Desktop,
                Stores::in_files(&dir.path().join("data")),
            ),
            Arc::new(NoWindow),
            runtime.handle().clone(),
            options,
        )
        .unwrap();

        let (before, after) = runtime.block_on(async {
            let before = serde_json::to_value(app.agent_access_info().await.unwrap()).unwrap();
            let after = serde_json::to_value(app.new_agent_token().await.unwrap()).unwrap();
            (before, after)
        });

        // On by default in Settings, yet never listening.
        assert_eq!(before["enabled"], true);
        assert_eq!(before["status"], "off");
        assert_eq!(after["tokenSaved"], true);
        let token = fs::read_to_string(dir.path().join("data/agent-token")).unwrap();
        assert!(!token.trim().is_empty());
    }

    #[test]
    fn the_launch_pass_stops_once_another_vault_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path(), cache.path()).unwrap();
        fs::write(dir.path().join("a.md"), "# A\n").unwrap();
        let chunk = ["a.md".to_owned()];
        assert!(adopt_chunk(&mut vault, Path::new("/elsewhere"), &chunk).is_none());
        let root = vault.root().to_path_buf();
        assert!(
            adopt_chunk(&mut vault, &root, &chunk)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }
}
