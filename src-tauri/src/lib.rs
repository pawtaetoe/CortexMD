mod account_commands;
// Desktop only: the loopback MCP endpoint for agents (docs/02 §6, Not on Mobile) and the
// watcher for other apps' edits, as no other app edits a phone's private vault.
#[cfg(desktop)]
mod agent_commands;
#[cfg(desktop)]
mod agent_endpoint;
#[cfg(desktop)]
mod agent_github;
#[cfg(desktop)]
mod agent_guard;
#[cfg(desktop)]
mod agent_host;
#[cfg(desktop)]
mod agent_token;
mod capture;
mod commands;
mod comment_queue;
mod github;
mod github_admin;
mod github_admin_commands;
mod github_admin_gate;
mod github_commands;
mod github_settings;
mod invitee;
mod join_link;
mod link_commands;
#[cfg(test)]
mod links_e2e_tests;
// Desktop only: Import from Notion (docs/03 §6).
#[cfg(desktop)]
mod notion_import;
mod orphans;
mod page_comments;
mod peer_commands;
mod peers;
mod presence;
mod public_links;
mod secret_store;
mod server_api;
mod server_commands;
mod server_events;
mod server_link;
mod share_commands;
#[cfg(any(mobile, test))]
mod share_inbox;
#[cfg(test)]
mod shares_e2e_tests;
mod sides;
mod space_commands;
mod space_history;
mod space_links;
mod space_moves;
mod space_sync;
mod spaces;
#[cfg(test)]
mod spaces_e2e_tests;
mod sync_runner;
mod templates;
mod vault_commands;
mod vault_place;
#[cfg(desktop)]
mod watcher;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(desktop)]
use cortex_mcp::{AgentIdentity, CortexMcp, SystemClock};
use tauri::{AppHandle, Emitter, Manager};
use vault_core::{Vault, VaultError, VaultPath, VaultService};

#[cfg(desktop)]
use crate::agent_endpoint::AgentAccess;
#[cfg(desktop)]
use crate::agent_github::AppGitHubHost;
#[cfg(desktop)]
use crate::agent_host::AppVaultHost;
use crate::comment_queue::CommentQueue;
use crate::github::{GitHubEvent, GitHubWork};
use crate::github_admin::GitHubAdmin;
use crate::github_admin_gate::UnlockGate;
use crate::join_link::PendingJoin;
use crate::orphans::Orphans;
use crate::peers::PeerBook;
use crate::presence::{Editing, Presence};
use crate::public_links::LinkAddresses;
use crate::secret_store::SecretStore;
use crate::server_events::ServerEvents;
use crate::server_link::{ServerLink, ServerSettings, copy_folder};
use crate::sides::{Side, Sides};
use crate::spaces::{SpaceEvent, SpaceManager, SpaceSetup};
use crate::sync_runner::{SyncEvent, Syncer};
#[cfg(desktop)]
use crate::watcher::VaultWatcher;

// The event the webview hears with the Server side's sync status.
const SYNC_STATUS: &str = "sync-status";
// The event the webview hears with the note paths changed outside its own saves.
pub(crate) const VAULT_CHANGED: &str = "vault-changed";
// The events the webview hears with the GitHub mirror's status, and when the mirror changed.
const GITHUB_STATUS: &str = "github-status";
const GITHUB_CHANGED: &str = "github-changed";
// The events the webview hears when the spaces are listed anew, when one is removed, and
// when someone else starts or stops editing a space or shared page.
const SPACES_CHANGED: &str = "spaces-changed";
const SPACE_REMOVED: &str = "space-removed";
const PRESENCE: &str = "presence";
// The events the webview hears when the pages shared with the user are listed anew, when
// one is no longer shared with them, and when the user's own shared pages change.
const SHARED_CHANGED: &str = "shared-changed";
const SHARED_REMOVED: &str = "shared-removed";
const SHARED_PAGES_CHANGED: &str = "shared-pages-changed";
// The event the webview hears when the mobile app comes back to the foreground.
#[cfg(mobile)]
const APP_RESUMED: &str = "app-resumed";

pub(crate) const VAULT_FOLDER: &str = "CortexMD";
pub(crate) const ATTACHMENTS_FOLDER: &str = ".attachments";
const DEVICE_ID_FILE: &str = "device-id";
// Whose vault this is, in history; one person per desktop vault for now.
pub(crate) const LOCAL_USER: &str = "local";
// Notes the launch pass takes into history per turn on the vault thread, so commands and
// the watcher wait at most a moment in between.
const ADOPT_CHUNK: usize = 25;

pub struct AppState {
    // The Local side's open vault, which a switch swaps on its thread (docs/03 §2), and the
    // Server side's copy while a server is on and paired (docs/02 §4).
    sides: Sides,
    // The server the Server side belongs to.
    server: Arc<ServerLink>,
    // Syncs the Server side with it.
    syncer: Arc<Syncer>,
    // The spaces this user is in, each a synced root of its own (docs/06 §1).
    spaces: Arc<SpaceManager>,
    // The server's event stream, starting rounds on every root.
    events: Arc<ServerEvents>,
    // Who is editing which space or shared page.
    presence: Arc<Presence>,
    // Comment operations on space and shared pages, in order, kept while offline.
    comments: Arc<CommentQueue>,
    // Where the Server side's copy keeps its index if it ever opens read-only, apart from
    // the Local side's, as opening one vault clears the others' there.
    server_index_cache: PathBuf,
    // Names this device's conflict copies (docs/03 §2).
    device_id: String,
    // Watches the open vault for outside edits; None if it couldn't start.
    #[cfg(desktop)]
    watcher: Mutex<Option<VaultWatcher>>,
    // The folder picked in the vault panel, waiting to be opened; the webview never names one.
    // Desktop only: on mobile the vault is the app's own folder.
    #[cfg(desktop)]
    chosen: Mutex<Option<PathBuf>>,
    // The folder that couldn't open at launch, until another vault opens. With no vault
    // open, the window shows why (docs/03 §5).
    unavailable: Mutex<Option<Unavailable>>,
    // Held while a switch runs, so two never overlap.
    switching: tokio::sync::Mutex<()>,
    // Held while the list of opened vaults or the launch choice changes, so none is lost.
    listing: Mutex<()>,
    // Where a read-only vault keeps its index, in the app's cache folder.
    index_cache: PathBuf,
    // The local MCP endpoint for agents on this device (docs/02 §6).
    #[cfg(desktop)]
    agents: Arc<AgentAccess>,
    // Held while shared text is captured, so a resume never captures a share twice.
    #[cfg(mobile)]
    sharing: tokio::sync::Mutex<()>,
    // Held while a Notion import runs, so two never overlap.
    #[cfg(desktop)]
    importing: tokio::sync::Mutex<()>,
    // The GitHub Work tier's mirror of the open vault (docs/04 §3).
    github: Arc<GitHubWork>,
    // The GitHub Admin tier's token and unlock gate (docs/04 §5).
    github_admin: Arc<GitHubAdmin>,
    // Peers kept on the device: the user's without a server, else the server's for offline
    // pickers (docs/06 §11).
    peers: PeerBook,
    // A `cortexmd://join` link opened from another app, until the webview takes it.
    join: PendingJoin,
    // The full addresses of the public links this device made (docs/06 §10, Code).
    links: Arc<dyn LinkAddresses>,
}

// Why a vault folder couldn't open at launch.
// - `default`: it is `<home>/CortexMD`, which Try again may make if it's missing.
#[derive(Clone, Debug)]
pub struct Unavailable {
    root: PathBuf,
    reason: String,
    default: bool,
}

// A lock nothing can leave half-changed, so a panic elsewhere doesn't poison it for good.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// The default vault folder (docs/03 §5): `<home>/CortexMD` on desktop; on mobile
// `<app data>/CortexMD`, private to the app, so no storage permission is needed.
pub(crate) fn default_vault(app: &AppHandle) -> tauri::Result<PathBuf> {
    #[cfg(desktop)]
    let parent = app.path().home_dir()?;
    #[cfg(mobile)]
    let parent = app.path().app_data_dir()?;
    Ok(parent.join(VAULT_FOLDER))
}

// The default vault, made if missing.
fn open_vault(root: &Path, index_cache: &Path) -> Result<Vault, VaultError> {
    fs::create_dir_all(root)?;
    open_renaming(root, index_cache)
}

// Opens the vault at `root`, renaming pages whose names won't work on every device
// (docs/03 §2); the window lists them. A failure there leaves the vault open as it is.
pub(crate) fn open_renaming(root: &Path, index_cache: &Path) -> Result<Vault, VaultError> {
    let mut vault = Vault::open(root, index_cache)?;
    match vault.rename_non_portable(&commands::human()) {
        Ok(skipped) => {
            for (path, error) in skipped {
                eprintln!("Left {path} as it was while renaming pages for every device: {error}");
            }
        }
        Err(error) => eprintln!("Couldn't finish renaming pages for every device: {error}"),
    }
    Ok(vault)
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

// Hooks the vault just opened at `root` (canonical) up to the app: the webview may load
// its attachments, a watcher follows outside edits, and history takes in what changed
// while it was closed. Without a watcher (always on mobile) the app still works; outside
// edits then show when the vault next opens.
pub(crate) fn attach(app: &AppHandle, root: &Path) {
    allow_attachments(app, root);
    #[cfg(desktop)]
    {
        let state = app.state::<AppState>();
        let watcher = VaultWatcher::start(app.clone(), root)
            .inspect_err(|error| eprintln!("Not watching the vault for outside edits: {error}"))
            .ok();
        *lock(&state.watcher) = watcher;
    }
    app.state::<AppState>().github.opened(root.to_path_buf());
    tauri::async_runtime::spawn(adopt_since_last_open(app.clone(), root.to_path_buf()));
}

// Notes whose outside change could not be read; the next change or launch tries again.
pub(crate) fn report_unadopted(failed: &[(VaultPath, VaultError)]) {
    for (path, error) in failed {
        eprintln!("Couldn't keep {} in history: {error}", path.as_str());
    }
}

// Embeds load through the asset protocol (docs/03 §4). An earlier vault's folder stays
// allowed, as the scope can't shrink; the webview only names the open vaults' files.
pub(crate) fn allow_attachments(app: &AppHandle, root: &Path) {
    let attachments = root.join(ATTACHMENTS_FOLDER);
    if let Err(error) = app
        .asset_protocol_scope()
        .allow_directory(&attachments, true)
    {
        eprintln!("Embeds in this vault won't load: {error}");
    }
}

// Takes into history what other apps changed while the vault at `root` was closed, and on
// its first open keeps a copy of every note, a chunk at a time after the window is up.
// Stops if another vault opens meanwhile; that one has its own pass.
async fn adopt_since_last_open(app: AppHandle, root: PathBuf) {
    let state = app.state::<AppState>();
    let at = root.clone();
    let pending = match state
        .sides
        .local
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
        match state
            .sides
            .local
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
// open, the app starts with the Local side alone and says why in the log.
fn open_server_at_launch(data_dir: &Path, index_cache: &Path) -> Option<Vault> {
    let settings = ServerSettings::load(data_dir);
    let url = settings
        .url
        .filter(|_| settings.enabled && settings.device_id.is_some())?;
    server_commands::open_copy(&copy_folder(data_dir, &url), index_cache)
        .inspect_err(|error| eprintln!("The Server side didn't open: {error:?}"))
        .ok()
}

// The tools over the app's own vault threads, one per side, and its GitHub mirror, acting as
// this device's agent; the window hears of their writes as of another app's (docs/02 §6).
#[cfg(desktop)]
fn agent_access(
    app: &AppHandle,
    (sides, spaces): (&Sides, &Arc<SpaceManager>),
    github: &Arc<GitHubWork>,
    device_id: &str,
    data_dir: PathBuf,
) -> AgentAccess {
    let app = app.clone();
    let changed = Arc::new(move |paths: Vec<String>| {
        let _ = app.emit(VAULT_CHANGED, paths);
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
    AgentAccess::new(data_dir, mcp, Arc::new(secret_store::Keyring::AGENT))
}

// Where the Server side's device token is kept: the credential store on desktop.
#[cfg(desktop)]
fn device_token_store(_data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::Keyring::DEVICE)
}

// On mobile, a file in the app's private data folder until the Android Keystore holds it.
#[cfg(mobile)]
fn device_token_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::SecretFile::device(data_dir.to_path_buf()))
}

// Where the GitHub work token is kept: the credential store on desktop, a private file on
// mobile, as the device token.
#[cfg(desktop)]
fn github_token_store(_data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::Keyring::GITHUB)
}

#[cfg(mobile)]
fn github_token_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::SecretFile::github(data_dir.to_path_buf()))
}

// Where the GitHub admin token is kept, apart from the work token.
#[cfg(desktop)]
fn github_admin_token_store(_data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::Keyring::GITHUB_ADMIN)
}

#[cfg(mobile)]
fn github_admin_token_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(secret_store::SecretFile::github_admin(
        data_dir.to_path_buf(),
    ))
}

// Where public links' addresses are kept, as the device token.
#[cfg(desktop)]
fn link_address_store(_data_dir: &Path) -> Arc<dyn LinkAddresses> {
    Arc::new(public_links::KeyringAddresses)
}

#[cfg(mobile)]
fn link_address_store(data_dir: &Path) -> Arc<dyn LinkAddresses> {
    Arc::new(public_links::FileAddresses {
        data_dir: data_dir.to_path_buf(),
    })
}

// GitHub over HTTPS with the token given.
fn github_https() -> github::ApiFactory {
    Arc::new(|token: &str| {
        let api = github_sync::HttpApi::new(token).map_err(|error| error.to_string())?;
        Ok(Box::new(api) as Box<dyn github_sync::GitHubApi>)
    })
}

// The Admin tier; on Android and iOS behind the unlock gate.
fn github_admin(data_dir: &Path) -> Arc<GitHubAdmin> {
    let gate = UnlockGate::new(cfg!(mobile), Arc::new(github::now));
    GitHubAdmin::new(
        github_admin_token_store(data_dir),
        github_https(),
        gate,
        tauri::async_runtime::handle().inner().clone(),
    )
}

// The GitHub mirror over HTTPS; the window hears its status and changes, and notes a
// renumbering rewrote as other apps' edits.
fn github_work(app: &AppHandle, sides: &Sides, data_dir: &Path) -> Arc<GitHubWork> {
    let window = app.clone();
    let notify = Arc::new(move |event: GitHubEvent| {
        let _ = match event {
            GitHubEvent::Status(status) => window.emit(GITHUB_STATUS, status),
            GitHubEvent::Changed => window.emit(GITHUB_CHANGED, ()),
            GitHubEvent::Notes(paths) => window.emit(VAULT_CHANGED, paths),
        };
    });
    GitHubWork::new(
        data_dir.to_path_buf(),
        github_token_store(data_dir),
        github_https(),
        notify,
        (sides.local.queue(), sides.server.queue()),
        tauri::async_runtime::handle().inner().clone(),
    )
}

// Sync for the Server side; the window hears its status, and its pulls as other apps' edits.
// After each of its rounds the spaces are listed again, as one may have been made, shared or
// left meanwhile.
fn syncer(
    app: &AppHandle,
    link: &Arc<ServerLink>,
    sides: &Sides,
    spaces: &Arc<SpaceManager>,
    device_id: &str,
) -> Arc<Syncer> {
    let window = app.clone();
    let spaces = Arc::clone(spaces);
    let notify = Arc::new(move |event: SyncEvent| {
        let _ = match event {
            SyncEvent::Status(status) => window.emit(SYNC_STATUS, status),
            SyncEvent::Changed(paths) => window.emit(VAULT_CHANGED, paths),
            SyncEvent::Finished(_) => {
                spaces.refresh_soon();
                Ok(())
            }
        };
    });
    let runtime = tauri::async_runtime::handle().inner().clone();
    Syncer::new(
        Arc::clone(link),
        sides.server.queue(),
        device_id.to_owned(),
        notify,
        runtime,
    )
}

// The spaces and pages shared with the user on this device; the window hears them listed,
// removed and synced. Unsynced edits of a removed root go to the Server side, the user's
// personal vault.
fn space_manager(
    app: &AppHandle,
    link: &Arc<ServerLink>,
    sides: &Sides,
    data_dir: &Path,
    index_cache: &Path,
    device_id: &str,
) -> Arc<SpaceManager> {
    let window = app.clone();
    let notify = Arc::new(move |event: SpaceEvent| {
        let _ = match event {
            SpaceEvent::Listed(spaces) => window.emit(SPACES_CHANGED, spaces),
            SpaceEvent::SharedListed(roots) => window.emit(SHARED_CHANGED, roots),
            SpaceEvent::SharedPages(pages) => window.emit(SHARED_PAGES_CHANGED, pages),
            SpaceEvent::Removed {
                side: Side::Shared(slug),
                name,
                kept,
            } => window.emit(
                SHARED_REMOVED,
                serde_json::json!({ "slug": slug, "title": name, "kept": kept }),
            ),
            SpaceEvent::Removed {
                side: Side::Space(slug),
                name,
                kept,
            } => window.emit(
                SPACE_REMOVED,
                serde_json::json!({ "slug": slug, "name": name, "kept": kept }),
            ),
            SpaceEvent::Removed { .. } => Ok(()),
            SpaceEvent::Changed(paths) => window.emit(VAULT_CHANGED, paths),
            SpaceEvent::Opened(root) => {
                allow_attachments(&window, &root);
                Ok(())
            }
        };
    });
    SpaceManager::new(SpaceSetup {
        link: Arc::clone(link),
        roots: Arc::clone(&sides.roots),
        orphans: Arc::new(Orphans::new(sides.server.queue(), data_dir.to_path_buf())),
        data_dir: data_dir.to_path_buf(),
        index_cache: index_cache.to_path_buf(),
        device_id: device_id.to_owned(),
        runtime: tauri::async_runtime::handle().inner().clone(),
        notify,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // First, as it must be: a second launch hands its arguments, a join link among them, to
    // this one and quits.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        join_link::show_window(app);
    }));
    let builder = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init());
    // The Admin tier's unlock prompt (docs/04 §5, Unlock Gate).
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_biometric::init());
    builder
        .setup(|app| {
            let paths = app.path();
            let data_dir = paths.app_data_dir()?;
            let saved = vault_place::saved_root(&data_dir).unwrap_or_else(|error| {
                eprintln!("Couldn't read which vault folder was chosen: {error}");
                None
            });
            let default = default_vault(app.handle())?;
            let index_cache = paths.app_cache_dir()?.join("read-only-indexes");
            let (vault, unavailable) = open_at_launch(saved, &default, &index_cache);
            let root = vault.as_ref().map(|vault| vault.root().to_path_buf());
            // Lists a vault opened before there was a list, too.
            if let Some(root) = &root
                && let Err(error) = vault_place::add_known_vault(&data_dir, root)
            {
                eprintln!("Couldn't list the vault folder for switching: {error}");
            }
            let vault = VaultService::start(vault)?;
            let device_id = device_id(&data_dir)?;
            let token_store = device_token_store(&data_dir);
            let server = Arc::new(ServerLink::new(data_dir.clone(), token_store));
            let links = link_address_store(&data_dir);
            let server_index_cache = paths.app_cache_dir()?.join("server-read-only-indexes");
            let server_copy = open_server_at_launch(&data_dir, &server_index_cache);
            let server_root = server_copy.as_ref().map(|vault| vault.root().to_path_buf());
            let sides = Sides::new(vault, VaultService::start(server_copy)?)?;
            let github = github_work(app.handle(), &sides, &data_dir);
            let github_admin = github_admin(&data_dir);
            let peers = PeerBook::load(&data_dir);
            let spaces = space_manager(
                app.handle(),
                &server,
                &sides,
                &data_dir,
                &server_index_cache,
                &device_id,
            );
            let comments = Arc::new(CommentQueue::new(data_dir.clone()));
            #[cfg(desktop)]
            let agents = Arc::new(agent_access(
                app.handle(),
                (&sides, &spaces),
                &github,
                &device_id,
                data_dir,
            ));
            let syncer = syncer(app.handle(), &server, &sides, &spaces, &device_id);
            let window = app.handle().clone();
            let presence = Presence::new(
                Arc::clone(&server),
                Arc::clone(&spaces),
                Arc::new(move |editing: Editing| {
                    let _ = window.emit(PRESENCE, editing);
                }),
            );
            let events = ServerEvents::new(
                Arc::clone(&server),
                Arc::clone(&syncer),
                Arc::clone(&spaces),
                Arc::clone(&presence),
                Arc::clone(&comments),
            );
            app.manage(AppState {
                sides,
                server,
                syncer: Arc::clone(&syncer),
                spaces: Arc::clone(&spaces),
                events: Arc::clone(&events),
                presence: Arc::clone(&presence),
                comments,
                server_index_cache,
                device_id,
                #[cfg(desktop)]
                watcher: Mutex::new(None),
                #[cfg(desktop)]
                chosen: Mutex::new(None),
                unavailable: Mutex::new(unavailable),
                switching: tokio::sync::Mutex::new(()),
                listing: Mutex::new(()),
                index_cache,
                #[cfg(desktop)]
                agents: Arc::clone(&agents),
                #[cfg(mobile)]
                sharing: tokio::sync::Mutex::new(()),
                #[cfg(desktop)]
                importing: tokio::sync::Mutex::new(()),
                github: Arc::clone(&github),
                github_admin: Arc::clone(&github_admin),
                peers,
                join: PendingJoin::default(),
                links,
            });
            join_link::listen(app.handle());
            github.launch();
            github_admin.launch();
            if let Some(root) = root {
                attach(app.handle(), &root);
            }
            if let Some(root) = &server_root {
                allow_attachments(app.handle(), root);
            }
            #[cfg(desktop)]
            agents.launch();
            let handle = app.handle().clone();
            let launched = server_root.is_some();
            tauri::async_runtime::spawn(async move {
                handle.state::<AppState>().server.load_token().await;
                syncer.start();
                // The first round, once the token is in.
                if launched {
                    syncer.opened().await;
                }
                // The kept spaces open offline, then are listed with the server.
                spaces.open_kept().await;
                spaces.start();
                let runtime = tauri::async_runtime::handle().inner().clone();
                events.start(&runtime);
                presence.start(&runtime);
                spaces.refresh_soon();
            });
            Ok(())
        })
        // Coming back to the window catches up with the server and GitHub.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(true) = event {
                let state = window.state::<AppState>();
                state.syncer.request();
                state.spaces.request_all();
                state.github.foreground();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::read_note,
            commands::save_note,
            commands::set_properties,
            commands::edit_properties,
            commands::search_notes,
            commands::linked_from,
            commands::calendar,
            commands::set_task_done,
            commands::create_note,
            commands::create_sub_page,
            commands::sub_page_path,
            commands::move_blocks,
            commands::move_page,
            commands::bin_page,
            commands::list_bin,
            commands::restore_binned,
            commands::forget_binned,
            commands::duplicate_page,
            commands::page_info,
            #[cfg(desktop)]
            commands::reveal_page,
            commands::note_history,
            commands::compare_version,
            commands::restore_version,
            commands::compare_notes,
            commands::keep_copy,
            commands::keep_theirs,
            commands::accept_review,
            commands::dismiss_review,
            commands::reply_review,
            commands::start_comment,
            commands::delete_comment,
            commands::attachment_info,
            commands::import_attachment,
            commands::set_cover,
            commands::open_attachment,
            capture::capture,
            commands::folder_view,
            templates::new_from_template,
            templates::open_today,
            #[cfg(desktop)]
            notion_import::import_notion,
            #[cfg(mobile)]
            share_inbox::mobile::capture_shared,
            vault_commands::vault_info,
            #[cfg(desktop)]
            vault_commands::choose_vault_folder,
            #[cfg(desktop)]
            vault_commands::open_chosen_vault,
            vault_commands::reopen_vault,
            #[cfg(desktop)]
            vault_commands::show_unavailable_folder,
            vault_commands::list_vaults,
            vault_commands::open_known_vault,
            vault_commands::forget_vault,
            #[cfg(desktop)]
            agent_commands::agent_access_info,
            #[cfg(desktop)]
            agent_commands::set_agent_access,
            #[cfg(desktop)]
            agent_commands::set_agent_port,
            #[cfg(desktop)]
            agent_commands::new_agent_token,
            #[cfg(desktop)]
            agent_commands::agent_mcp_config,
            server_commands::server_info,
            server_commands::set_server,
            server_commands::pair_server,
            server_commands::server_status,
            server_commands::sync_now,
            server_commands::join_server,
            server_commands::server_sign_in,
            join_link::take_join_link,
            join_link::read_join_link,
            account_commands::server_me,
            account_commands::server_devices,
            account_commands::server_revoke_device,
            account_commands::server_device_code,
            account_commands::server_agent_tokens,
            account_commands::server_create_agent_token,
            account_commands::server_revoke_agent_token,
            account_commands::server_people,
            account_commands::server_invite_person,
            account_commands::server_reinvite_person,
            account_commands::server_promote_person,
            account_commands::server_remove_person,
            space_commands::list_spaces,
            space_commands::create_space,
            space_commands::rename_space,
            space_commands::set_space_agents,
            space_commands::delete_space,
            space_commands::transfer_space,
            space_commands::space_members,
            space_commands::add_space_member,
            space_commands::set_space_role,
            space_commands::remove_space_member,
            space_commands::make_space,
            space_commands::space_to_personal,
            space_commands::space_changes,
            space_commands::space_change_versions,
            space_commands::set_editing,
            space_commands::space_presence,
            share_commands::shared_roots,
            share_commands::shared_presence,
            share_commands::shared_pages,
            share_commands::page_shares,
            share_commands::share_page,
            share_commands::unshare_page,
            share_commands::share_impact,
            share_commands::end_shares,
            link_commands::page_links,
            link_commands::create_link,
            link_commands::copy_link,
            link_commands::update_link,
            link_commands::new_link_code,
            link_commands::revoke_link,
            peer_commands::peers_list,
            peer_commands::peer_add,
            peer_commands::peer_edit,
            peer_commands::peer_remove,
            github_commands::github_info,
            github_commands::github_set_token,
            github_commands::github_remove_token,
            github_commands::github_set_repos,
            github_commands::github_available_repos,
            github_commands::github_status,
            github_commands::github_refresh,
            github_commands::github_projects,
            github_commands::github_issues,
            github_commands::github_board,
            github_commands::github_issue,
            github_commands::github_briefs,
            github_commands::github_create_issue,
            github_commands::github_edit_issue,
            github_commands::github_comment,
            github_commands::github_set_status,
            github_commands::github_resolve,
            github_commands::github_issue_note,
            github_admin_commands::github_admin_info,
            github_admin_commands::github_set_admin_token,
            github_admin_commands::github_remove_admin_token,
            github_admin_commands::github_admin_unlock,
            github_admin_commands::github_admin_repos,
            github_admin_commands::github_admin_environments,
            github_admin_commands::github_admin_secrets,
            github_admin_commands::github_admin_set_secret,
            github_admin_commands::github_admin_delete_secret,
            github_admin_commands::github_admin_variables,
            github_admin_commands::github_admin_set_variable,
            github_admin_commands::github_admin_delete_variable,
            github_admin_commands::github_admin_collaborators,
            github_admin_commands::github_admin_invitations,
            github_admin_commands::github_admin_invite,
            github_admin_commands::github_admin_set_role,
            github_admin_commands::github_admin_remove_collaborator,
            github_admin_commands::github_admin_cancel_invitation,
            github_admin_commands::github_admin_rulesets,
            github_admin_commands::github_admin_ruleset,
            github_admin_commands::github_admin_set_enforcement,
            github_admin_commands::github_admin_protect_default,
            github_admin_commands::github_admin_runs,
            github_admin_commands::github_admin_rerun_failed,
            github_admin_commands::github_admin_cancel_run,
            github_admin_commands::github_admin_workflows,
            github_admin_commands::github_admin_dispatch,
            github_admin_commands::github_admin_hooks,
            github_admin_commands::github_admin_add_hook,
            github_admin_commands::github_admin_delete_hook,
            github_admin_commands::github_admin_ping_hook,
            github_admin_commands::github_admin_deliveries,
            github_admin_commands::github_admin_redeliver,
            github_admin_commands::github_admin_deploy_keys,
            github_admin_commands::github_admin_add_deploy_key,
            github_admin_commands::github_admin_delete_deploy_key,
            github_admin_commands::github_admin_repo_settings,
            github_admin_commands::github_admin_update_repo,
            github_admin_commands::github_admin_set_topics,
            github_admin_commands::github_admin_archive,
        ])
        .build(tauri::generate_context!())
        .expect("CortexMD failed to start")
        .run(on_run_event);
}

// Tauri has no background tasks on mobile, so coming back to the foreground syncs, and the
// webview captures anything shared meanwhile (docs/03 §5).
#[cfg(mobile)]
fn on_run_event(app: &AppHandle, event: tauri::RunEvent) {
    if let tauri::RunEvent::Resumed = event {
        let state = app.state::<AppState>();
        state.syncer.request();
        state.spaces.request_all();
        state.github.foreground();
        let _ = app.emit(APP_RESUMED, ());
    }
}

#[cfg(desktop)]
fn on_run_event(_app: &AppHandle, _event: tauri::RunEvent) {}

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
