// The spaces on this device (docs/06 §1, §7, docs/agent/phase7-plan.md 7b): the last known
// list from `/api/v1/vaults`, kept in the app's data folder; each listed space open as a
// synced root in `<app data>/server-vaults/s-<slug>/` with its own syncer; and a space no
// longer listed closed and its folder deleted, its unsynced edits kept first (`orphans`).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use vault_core::{VaultPath, VaultService};

use crate::account_commands::segment;
use crate::lock;
use crate::orphans::Orphans;
use crate::server_api::{ApiError, ApiResult};
use crate::server_commands::open_copy;
use crate::server_link::{ServerLink, Session};
use crate::sides::{SpaceRoot, SpaceRoots, valid_slug};
use crate::space_sync::{SpaceSync, synced_file, unsynced};
use crate::sync_runner::{RunOutcome, SyncEvent, Syncer};
use crate::vault_place::write_data;

const RECORD_FILE: &str = "spaces.json";
const SERVER_VAULTS_FOLDER: &str = "server-vaults";
// A space's vault id on the server, and its folder here, is `s-<slug>`.
const SPACE_FOLDER_PREFIX: &str = "s-";
const ROLES: [&str; 3] = ["owner", "editor", "viewer"];
pub const AGENT_ACCESS: [&str; 3] = ["read_write", "read_only", "none"];
// Spaces let members' agents read and write until the owner says otherwise (docs/06 §4).
const DEFAULT_AGENTS: &str = "read_write";

// A space as the webview lists it. `role` is `owner`, `editor` or `viewer`; `agents` is
// `read_write`, `read_only` or `none`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub slug: String,
    pub name: String,
    pub role: String,
    pub agents: String,
    pub archived: bool,
    pub members: u32,
}

impl Space {
    // Viewers only read; an archived space is read-only to everyone, its owner too, as the
    // server refuses every push to it (docs/06 §2, §6).
    pub fn writable(&self) -> bool {
        self.role != "viewer" && !self.archived
    }

    pub fn owned(&self) -> bool {
        self.role == "owner"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeptSpace {
    vault_id: String,
    #[serde(flatten)]
    space: Space,
}

// The last known spaces, with the server and user they belong to, so a folder is never
// synced with another server's space of the same name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpaceRecord {
    url: String,
    user: String,
    spaces: Vec<KeptSpace>,
}

impl SpaceRecord {
    fn load(data_dir: &Path) -> Self {
        match fs::read_to_string(data_dir.join(RECORD_FILE)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                eprintln!("The list of spaces is damaged, so it is asked for again.");
                Self::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("Couldn't read the list of spaces, so it is asked for again: {error}");
                Self::default()
            }
        }
    }

    fn belongs_to(&self, url: &str, user: &str) -> bool {
        self.url == url && self.user == user
    }

    fn find(&self, slug: &str) -> Option<&KeptSpace> {
        self.spaces.iter().find(|kept| kept.space.slug == slug)
    }
}

// `GET /api/v1/vaults`, as far as spaces need it. `agent_access` and `members` are read
// when the server sends them.
#[derive(Deserialize)]
struct Listed {
    vaults: Vec<ListedVault>,
}

#[derive(Deserialize)]
struct ListedVault {
    vault_id: String,
    role: String,
    kind: Option<String>,
    name: Option<String>,
    slug: Option<String>,
    #[serde(default)]
    archived: bool,
    agent_access: Option<String>,
    members: Option<u32>,
}

impl ListedVault {
    fn is_personal(&self) -> bool {
        match self.kind.as_deref() {
            Some(kind) => kind == "personal",
            None => self.role == "owner",
        }
    }
}

// A member as `GET /api/v1/vaults/{id}/members` lists them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user: String,
    pub name: String,
    pub email: String,
    pub role: String,
    #[serde(default)]
    pub guest: bool,
}

// What the window hears from the spaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceEvent {
    // The list changed.
    Listed(Vec<Space>),
    // A space closed as no longer listed; `kept` files with unsynced edits went to orphans.
    Removed {
        slug: String,
        name: String,
        kept: usize,
    },
    // Paths a space's sync wrote, as the webview names them.
    Changed(Vec<String>),
    // A space's folder opened, so its attachments may load.
    Opened(PathBuf),
}

pub type SpaceNotify = Arc<dyn Fn(SpaceEvent) + Send + Sync>;

pub struct SpaceManager {
    link: Arc<ServerLink>,
    roots: Arc<SpaceRoots>,
    orphans: Arc<Orphans>,
    data_dir: PathBuf,
    // Where a space's index goes if its copy ever opens read-only.
    index_cache: PathBuf,
    device_id: String,
    runtime: Handle,
    notify: SpaceNotify,
    record: Mutex<SpaceRecord>,
    syncers: Mutex<BTreeMap<String, Arc<Syncer>>>,
    // Held while spaces open or close, so a refresh never overlaps another.
    changing: tokio::sync::Mutex<()>,
    // Asks the refresh loop for one more refresh; requests meanwhile share it.
    wanted: Notify,
    stop: CancellationToken,
}

pub struct SpaceSetup {
    pub link: Arc<ServerLink>,
    pub roots: Arc<SpaceRoots>,
    pub orphans: Arc<Orphans>,
    pub data_dir: PathBuf,
    pub index_cache: PathBuf,
    pub device_id: String,
    pub runtime: Handle,
    pub notify: SpaceNotify,
}

impl SpaceManager {
    pub fn new(setup: SpaceSetup) -> Arc<Self> {
        let record = SpaceRecord::load(&setup.data_dir);
        Arc::new(Self {
            link: setup.link,
            roots: setup.roots,
            orphans: setup.orphans,
            data_dir: setup.data_dir,
            index_cache: setup.index_cache,
            device_id: setup.device_id,
            runtime: setup.runtime,
            notify: setup.notify,
            record: Mutex::new(record),
            syncers: Mutex::new(BTreeMap::new()),
            changing: tokio::sync::Mutex::new(()),
            wanted: Notify::new(),
            stop: CancellationToken::new(),
        })
    }

    // Starts the refresh loop.
    pub fn start(self: &Arc<Self>) {
        self.runtime.spawn(Arc::clone(self).refreshes());
    }

    #[cfg(test)]
    pub fn stop(&self) {
        self.stop.cancel();
    }

    async fn refreshes(self: Arc<Self>) {
        loop {
            tokio::select! {
                () = self.stop.cancelled() => return,
                () = self.wanted.notified() => {}
            }
            if let Err(error) = self.refresh().await {
                eprintln!("Couldn't list the spaces: {error:?}");
            }
        }
    }

    // Asks for the spaces to be listed again soon.
    pub fn refresh_soon(&self) {
        self.wanted.notify_one();
    }

    pub fn list(&self) -> Vec<Space> {
        let record = lock(&self.record);
        record
            .spaces
            .iter()
            .map(|kept| kept.space.clone())
            .collect()
    }

    pub fn space(&self, slug: &str) -> Option<Space> {
        lock(&self.record).find(slug).map(|kept| kept.space.clone())
    }

    pub fn vault_id(&self, slug: &str) -> Option<String> {
        lock(&self.record)
            .find(slug)
            .map(|kept| kept.vault_id.clone())
    }

    pub fn slug_of(&self, vault_id: &str) -> Option<String> {
        let record = lock(&self.record);
        let kept = record.spaces.iter().find(|kept| kept.vault_id == vault_id);
        kept.map(|kept| kept.space.slug.clone())
    }

    pub fn syncer(&self, slug: &str) -> Option<Arc<Syncer>> {
        lock(&self.syncers).get(slug).cloned()
    }

    pub fn syncer_for_vault(&self, vault_id: &str) -> Option<Arc<Syncer>> {
        self.syncer(&self.slug_of(vault_id)?)
    }

    // Asks each open space for a round.
    pub fn request_all(&self) {
        let syncers: Vec<Arc<Syncer>> = lock(&self.syncers).values().cloned().collect();
        for syncer in syncers {
            syncer.request();
        }
    }

    // Changes the kept entry for `slug`, telling the window if it changed.
    pub fn update(&self, slug: &str, change: impl FnOnce(&mut Space)) {
        let changed = {
            let mut record = lock(&self.record);
            let Some(kept) = record
                .spaces
                .iter_mut()
                .find(|kept| kept.space.slug == slug)
            else {
                return;
            };
            let before = kept.space.clone();
            change(&mut kept.space);
            (kept.space != before).then(|| record.clone())
        };
        if let Some(record) = changed {
            self.keep(&record);
            if let Some(root) = self.roots.get(slug)
                && let Some(kept) = record.find(slug)
            {
                root.writable
                    .store(kept.space.writable(), std::sync::atomic::Ordering::Relaxed);
            }
            (self.notify)(SpaceEvent::Listed(spaces_of(&record)));
        }
    }

    // At launch: opens the kept spaces of the server and user paired now, without asking
    // the server, so they work offline.
    pub async fn open_kept(self: &Arc<Self>) {
        let _changing = self.changing.lock().await;
        let settings = self.link.settings().await;
        let (Some(url), Some(user)) = (settings.url, settings.user) else {
            return;
        };
        if !settings.enabled || settings.device_id.is_none() {
            return;
        }
        let record = lock(&self.record).clone();
        if !record.belongs_to(&url, &user) {
            return;
        }
        for kept in &record.spaces {
            if let Err(error) = self.open(kept, false).await {
                eprintln!("The space {} didn't open: {error}", kept.space.slug);
            }
        }
    }

    // Closes every space, keeping their folders, as when the server is turned off.
    async fn close_open(&self) {
        let open: Vec<String> = self.roots.all().into_iter().map(|(slug, _)| slug).collect();
        for slug in open {
            self.close(&slug).await;
        }
    }

    // Lists the spaces with the server: each listed space opens or takes its new role, and
    // each one no longer listed is removed. Without a pairing every space closes.
    pub async fn refresh(self: &Arc<Self>) -> ApiResult<()> {
        let _changing = self.changing.lock().await;
        let session = match self.link.session().await {
            Some(Ok(session)) => session,
            Some(Err(_)) => return Err(ApiError::Refused),
            None => {
                self.close_open().await;
                return Ok(());
            }
        };
        let listed: Listed = self.link.api().get(&session, "/api/v1/vaults").await?;
        self.orphans
            .set_has_personal(listed.vaults.iter().any(ListedVault::is_personal));
        let mut record = lock(&self.record).clone();
        if !record.belongs_to(&session.url, &session.user) {
            // Another server or user: its spaces close, their folders left as they are.
            self.close_open().await;
            record = SpaceRecord {
                url: session.url.clone(),
                user: session.user.clone(),
                spaces: Vec::new(),
            };
        }
        let mut next = Vec::new();
        for vault in listed.vaults {
            if let Some(kept) = self.listed_space(&session, &record, vault).await {
                next.push(kept);
            }
        }
        for gone in &record.spaces {
            let still = next.iter().any(|kept| kept.vault_id == gone.vault_id);
            if !still {
                self.remove(gone).await;
            }
        }
        for kept in &next {
            let ours = record
                .find(&kept.space.slug)
                .is_some_and(|before| before.vault_id == kept.vault_id);
            if let Err(error) = self.open(kept, !ours).await {
                eprintln!("The space {} didn't open: {error}", kept.space.slug);
            }
        }
        let changed = record.spaces != next;
        record.spaces = next;
        self.keep(&record);
        *lock(&self.record) = record.clone();
        if changed {
            (self.notify)(SpaceEvent::Listed(spaces_of(&record)));
        }
        Ok(())
    }

    // A listed vault as a kept space, if it is a space this build can name.
    async fn listed_space(
        &self,
        session: &Session,
        record: &SpaceRecord,
        vault: ListedVault,
    ) -> Option<KeptSpace> {
        if vault.kind.as_deref() != Some("space") {
            return None;
        }
        let slug = vault.slug.filter(|slug| valid_slug(slug))?;
        let before = record
            .find(&slug)
            .filter(|kept| kept.vault_id == vault.vault_id);
        let members = match (vault.members, before) {
            (Some(members), _) => members,
            (None, Some(before)) => before.space.members,
            (None, None) => self.count_members(session, &vault.vault_id).await,
        };
        let agents = vault
            .agent_access
            .filter(|agents| AGENT_ACCESS.contains(&agents.as_str()))
            .or_else(|| before.map(|kept| kept.space.agents.clone()))
            .unwrap_or_else(|| DEFAULT_AGENTS.to_owned());
        // A role this build doesn't know only reads.
        let role = match ROLES.contains(&vault.role.as_str()) {
            true => vault.role,
            false => "viewer".to_owned(),
        };
        Some(KeptSpace {
            space: Space {
                name: vault.name.unwrap_or_else(|| slug.clone()),
                slug,
                role,
                agents,
                archived: vault.archived,
                members,
            },
            vault_id: vault.vault_id,
        })
    }

    async fn count_members(&self, session: &Session, vault_id: &str) -> u32 {
        let path = format!("/api/v1/vaults/{}/members", segment(vault_id));
        let members: ApiResult<Vec<Member>> = self.link.api().get(session, &path).await;
        members.map_or(0, |members| members.len() as u32)
    }

    fn keep(&self, record: &SpaceRecord) {
        let kept = serde_json::to_string(record)
            .map_err(io::Error::other)
            .and_then(|text| write_data(&self.data_dir, RECORD_FILE, &text));
        if let Err(error) = kept {
            eprintln!("Couldn't keep the list of spaces, so it is asked for again: {error}");
        }
    }

    // Opens `kept` if it isn't open, else gives it its role now. A folder that isn't known
    // to be this space's (`fresh`) is moved aside first, never synced with it.
    async fn open(self: &Arc<Self>, kept: &KeptSpace, fresh: bool) -> io::Result<()> {
        let slug = kept.space.slug.clone();
        let writable = kept.space.writable();
        if let Some(root) = self.roots.get(&slug) {
            root.writable
                .store(writable, std::sync::atomic::Ordering::Relaxed);
            return Ok(());
        }
        let folder = space_folder(&self.data_dir, &slug);
        let index_cache = self.index_cache.clone();
        let opening = folder.clone();
        let vault = tokio::task::spawn_blocking(move || {
            if fresh {
                move_aside(&opening)?;
            }
            open_copy(&opening, &index_cache)
                .map_err(|error| io::Error::other(format!("{error:?}")))
        })
        .await
        .map_err(io::Error::other)??;
        (self.notify)(SpaceEvent::Opened(vault.root().to_path_buf()));
        let service = VaultService::start(Some(vault))?;
        let flag = Arc::new(AtomicBool::new(writable));
        let queue = service.queue();
        self.roots.insert(
            slug.clone(),
            Arc::new(SpaceRoot {
                service,
                writable: Arc::clone(&flag),
            }),
        );
        let space = SpaceSync {
            slug: slug.clone(),
            vault_id: kept.vault_id.clone(),
            writable: flag,
            synced: synced_file(&self.data_dir, &slug),
            orphans: Arc::clone(&self.orphans),
        };
        let syncer = Syncer::for_space(
            Arc::clone(&self.link),
            queue,
            self.device_id.clone(),
            self.sync_notify(),
            self.runtime.clone(),
            space,
        );
        syncer.start();
        lock(&self.syncers).insert(slug, Arc::clone(&syncer));
        syncer.opened().await;
        Ok(())
    }

    // A space's sync: its writes go to the window, and a failed round lists the spaces
    // again, as it fails once the user is no longer in the space.
    fn sync_notify(self: &Arc<Self>) -> Arc<dyn Fn(SyncEvent) + Send + Sync> {
        let manager: Weak<Self> = Arc::downgrade(self);
        let notify = Arc::clone(&self.notify);
        Arc::new(move |event| match event {
            SyncEvent::Changed(paths) => notify(SpaceEvent::Changed(paths)),
            SyncEvent::Finished(RunOutcome::Failed) => {
                if let Some(manager) = manager.upgrade() {
                    manager.refresh_soon();
                }
            }
            SyncEvent::Finished(_) | SyncEvent::Status(_) => {}
        })
    }

    // Stops a space's sync and closes its vault; its folder stays.
    async fn close(&self, slug: &str) {
        if let Some(syncer) = lock(&self.syncers).remove(slug) {
            syncer.stop();
        }
        if let Some(root) = self.roots.remove(slug) {
            let vault = root.service.with_slot(Option::take).await.ok().flatten();
            // Closing joins the vault's workers, off the async workers.
            let _ = tokio::task::spawn_blocking(move || drop(vault)).await;
        }
    }

    // A space no longer listed: closed, its unsynced edits kept in orphans, then its folder
    // deleted. If any couldn't be kept, the folder stays.
    async fn remove(&self, gone: &KeptSpace) {
        let slug = gone.space.slug.clone();
        self.close(&slug).await;
        let folder = space_folder(&self.data_dir, &slug);
        let synced = synced_file(&self.data_dir, &slug);
        let reading = (folder.clone(), synced.clone());
        let read =
            tokio::task::spawn_blocking(move || unsynced_files(&reading.0, &reading.1)).await;
        let files = match read {
            Ok(Ok(files)) => files,
            Ok(Err(error)) => {
                eprintln!("Left the folder of {slug}, as its edits couldn't be read: {error}");
                return;
            }
            Err(error) => {
                eprintln!("Left the folder of {slug}: {error}");
                return;
            }
        };
        let mut kept = 0;
        let mut all_kept = true;
        for (path, bytes) in files {
            match self.orphans.keep(&slug, &path, bytes).await {
                Ok(()) => kept += 1,
                Err(error) => {
                    eprintln!("Couldn't keep {} from {slug}: {error}", path.as_str());
                    all_kept = false;
                }
            }
        }
        if all_kept {
            let deleted = tokio::task::spawn_blocking(move || {
                remove_folder(&folder)?;
                match fs::remove_file(&synced) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                    _ => Ok(()),
                }
            })
            .await;
            if let Ok(Err(error)) = deleted {
                eprintln!("Couldn't delete the folder of {slug}: {error}");
            }
        }
        (self.notify)(SpaceEvent::Removed {
            slug,
            name: gone.space.name.clone(),
            kept,
        });
    }
}

fn spaces_of(record: &SpaceRecord) -> Vec<Space> {
    record
        .spaces
        .iter()
        .map(|kept| kept.space.clone())
        .collect()
}

pub fn space_folder(data_dir: &Path, slug: &str) -> PathBuf {
    data_dir
        .join(SERVER_VAULTS_FOLDER)
        .join(format!("{SPACE_FOLDER_PREFIX}{slug}"))
}

// Moves a folder this device can't tell is the space's out of its way, kept as it is.
fn move_aside(folder: &Path) -> io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut aside = folder.as_os_str().to_owned();
    aside.push(format!(".old-{now}"));
    eprintln!(
        "Moved an unknown copy of a space aside to {}",
        Path::new(&aside).display()
    );
    fs::rename(folder, aside)
}

fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

// The copy's files with unsynced edits, with their bytes.
fn unsynced_files(folder: &Path, synced: &Path) -> io::Result<Vec<(VaultPath, Vec<u8>)>> {
    let mut files = Vec::new();
    for path in unsynced(folder, synced)? {
        let bytes = fs::read(folder.join(path.as_str()))?;
        files.push((path, bytes));
    }
    Ok(files)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::Ordering;

    use axum::Router;
    use axum::routing::{get, post};
    use serde_json::{Value, json};
    use vault_core::{Actor, ActorKind, Vault};

    use super::*;
    use crate::agent_token::tests::MemoryStore;
    use crate::server_api::tests::serve;
    use crate::space_sync::record_synced;

    // A stand-in server pairing `alice`, listing what `vaults` holds now, and keeping each
    // presence sent.
    pub(crate) struct Fake {
        vaults: Arc<Mutex<Value>>,
        pub(crate) posted: Arc<Mutex<Vec<(String, Value)>>>,
        dir: tempfile::TempDir,
        personal: VaultService,
        pub(crate) link: Arc<ServerLink>,
        pub(crate) manager: Arc<SpaceManager>,
        roots: Arc<SpaceRoots>,
        heard: Arc<Mutex<Vec<SpaceEvent>>>,
    }

    fn listing(spaces: &[(&str, &str, bool)]) -> Value {
        let mut vaults =
            vec![json!({ "vault_id": "u-alice", "role": "owner", "kind": "personal" })];
        for (slug, role, archived) in spaces {
            vaults.push(json!({
                "vault_id": format!("s-{slug}"), "role": role, "kind": "space",
                "name": format!("Team {slug}"), "slug": slug, "archived": archived,
                "agent_access": "read_only", "members": 3,
            }));
        }
        json!({ "vaults": vaults })
    }

    pub(crate) async fn fake(spaces: &[(&str, &str, bool)]) -> Fake {
        let vaults = Arc::new(Mutex::new(listing(spaces)));
        let listed = Arc::clone(&vaults);
        let posted = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&posted);
        let app = Router::new()
            .route(
                "/api/v1/pair",
                post(|| async {
                    axum::Json(
                        json!({ "user": "alice", "device_id": "alice-laptop", "token": "cxd_a_b" }),
                    )
                }),
            )
            .route(
                "/api/v1/vaults",
                get(move || {
                    let listed = lock(&listed).clone();
                    async move { axum::Json(listed) }
                }),
            )
            .route(
                "/api/v1/vaults/{id}/presence",
                post(
                    move |axum::extract::Path(id): axum::extract::Path<String>,
                          axum::Json(body): axum::Json<Value>| {
                        lock(&into).push((id, body));
                        async { axum::http::StatusCode::NO_CONTENT }
                    },
                ),
            );
        let (url, _) = serve(app).await;
        let dir = tempfile::tempdir().unwrap();
        let link = Arc::new(ServerLink::new(
            dir.path().to_path_buf(),
            Arc::new(MemoryStore::new(true)),
        ));
        link.join(&url, "ABCDE-FGHIJ", "Laptop").await.unwrap();
        std::fs::create_dir(dir.path().join("me")).unwrap();
        let vault = Vault::open(dir.path().join("me"), &dir.path().join("me-cache")).unwrap();
        let personal = VaultService::start(Some(vault)).unwrap();
        let roots = Arc::new(SpaceRoots::default());
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&heard);
        let manager = SpaceManager::new(SpaceSetup {
            link: Arc::clone(&link),
            roots: Arc::clone(&roots),
            orphans: Arc::new(Orphans::new(personal.queue(), dir.path().to_path_buf())),
            data_dir: dir.path().to_path_buf(),
            index_cache: dir.path().join("cache"),
            device_id: "dev1".to_owned(),
            runtime: Handle::current(),
            notify: Arc::new(move |event| lock(&into).push(event)),
        });
        Fake {
            vaults,
            posted,
            dir,
            personal,
            link,
            manager,
            roots,
            heard,
        }
    }

    fn me() -> Actor {
        Actor::new("alice", ActorKind::Human)
    }

    async fn put(service: &VaultService, at: &str, text: &str) {
        let (path, text) = (VaultPath::parse(at).unwrap(), text.to_owned());
        service
            .run(move |vault| {
                let current = vault.read(&path).ok().map(|(_, rev)| rev);
                vault.save(&path, text.as_bytes(), current.as_ref(), &me())
            })
            .await
            .unwrap()
            .unwrap();
    }

    async fn text(service: &VaultService, at: &str) -> Option<String> {
        let path = VaultPath::parse(at).unwrap();
        let read = service.run(move |vault| vault.read(&path)).await.unwrap();
        read.ok()
            .map(|(bytes, _)| String::from_utf8(bytes).unwrap())
    }

    impl Fake {
        fn list(&self, spaces: &[(&str, &str, bool)]) {
            *lock(&self.vaults) = listing(spaces);
        }

        fn removed(&self) -> Vec<(String, usize)> {
            let heard = lock(&self.heard);
            heard
                .iter()
                .filter_map(|event| match event {
                    SpaceEvent::Removed { slug, kept, .. } => Some((slug.clone(), *kept)),
                    _ => None,
                })
                .collect()
        }

        fn folder(&self, slug: &str) -> PathBuf {
            space_folder(self.dir.path(), slug)
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn listed_spaces_open_with_their_roles_and_are_kept_for_next_launch() {
        let fake = fake(&[("team", "editor", false), ("board", "viewer", false)]).await;
        fake.manager.refresh().await.unwrap();
        let listed = fake.manager.list();
        assert_eq!(listed.len(), 2);
        assert_eq!(
            json!(listed[0]),
            json!({ "slug": "team", "name": "Team team", "role": "editor",
                    "agents": "read_only", "archived": false, "members": 3 }),
        );
        assert!(fake.roots.get("team").unwrap().writable());
        assert!(!fake.roots.get("board").unwrap().writable());
        assert!(fake.folder("team").join(".cortex").is_dir());
        assert_eq!(fake.manager.slug_of("s-board").as_deref(), Some("board"));
        assert!(
            matches!(lock(&fake.heard).last(), Some(SpaceEvent::Listed(spaces)) if spaces.len() == 2)
        );

        // An archived space is read-only to everyone, its owner too.
        fake.list(&[("team", "editor", true), ("board", "owner", true)]);
        fake.manager.refresh().await.unwrap();
        assert!(!fake.roots.get("team").unwrap().writable());
        assert!(!fake.roots.get("board").unwrap().writable());

        let kept = SpaceRecord::load(fake.dir.path());
        assert_eq!(kept.user, "alice");
        assert_eq!(kept.spaces.len(), 2);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_no_longer_listed_keeps_only_its_unsynced_edits() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        let team = fake.roots.get("team").unwrap();
        put(&team.service, "synced.md", "As on the server\n").await;
        put(&team.service, "edited.md", "Before\n").await;
        let root = team
            .service
            .run(|vault| vault.root().to_path_buf())
            .await
            .unwrap();
        let synced = synced_file(fake.dir.path(), "team");
        record_synced(&team.service.queue(), &root, &synced, || true)
            .await
            .unwrap();
        put(&team.service, "edited.md", "My edit\n").await;
        put(&team.service, "new.md", "Never synced\n").await;
        drop(team);

        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.roots.get("team").is_none());
        assert!(fake.manager.list().is_empty());
        assert!(!fake.folder("team").exists());
        assert_eq!(fake.removed(), [("team".to_owned(), 2)]);
        let kept = text(&fake.personal, "orphaned/team/edited.md").await;
        assert_eq!(kept.as_deref(), Some("My edit\n"));
        let kept = text(&fake.personal, "orphaned/team/new.md").await;
        assert_eq!(kept.as_deref(), Some("Never synced\n"));
        assert_eq!(text(&fake.personal, "orphaned/team/synced.md").await, None);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_never_synced_keeps_every_file() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        put(&fake.roots.get("team").unwrap().service, "a.md", "A\n").await;
        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert_eq!(fake.removed(), [("team".to_owned(), 1)]);
        assert!(text(&fake.personal, "orphaned/team/a.md").await.is_some());
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_that_cant_be_kept_from_is_left_in_place() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        put(&fake.roots.get("team").unwrap().service, "a.md", "A\n").await;
        // The personal vault is gone and the app data folder takes no files.
        fake.personal.with_slot(|slot| slot.take()).await.unwrap();
        std::fs::write(fake.dir.path().join("orphaned"), "").unwrap();
        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.roots.get("team").is_none());
        assert!(fake.folder("team").join("a.md").is_file());
        assert_eq!(fake.removed(), [("team".to_owned(), 0)]);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_not_known_as_the_spaces_is_moved_aside_not_synced() {
        let fake = fake(&[("team", "editor", false)]).await;
        std::fs::create_dir_all(fake.folder("team")).unwrap();
        std::fs::write(fake.folder("team").join("old.md"), "Another server's\n").unwrap();
        fake.manager.refresh().await.unwrap();
        assert!(!fake.folder("team").join("old.md").exists());
        let aside: Vec<_> = std::fs::read_dir(fake.dir.path().join(SERVER_VAULTS_FOLDER))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("s-team.old-"))
            .collect();
        assert_eq!(aside.len(), 1);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn kept_spaces_open_at_launch_and_close_with_the_server() {
        let fake = fake(&[("team", "viewer", false)]).await;
        fake.manager.refresh().await.unwrap();
        let link = &fake.link;
        let url = link.settings().await.url;
        link.set(false, url.clone()).await.unwrap();
        fake.manager.refresh().await.unwrap();
        assert!(fake.roots.get("team").is_none());
        assert!(fake.folder("team").is_dir());
        fake.manager.open_kept().await;
        assert!(fake.roots.get("team").is_none());

        link.set(true, url).await.unwrap();
        fake.manager.open_kept().await;
        let team = fake.roots.get("team").unwrap();
        assert!(!team.writable.load(Ordering::Relaxed));
        fake.manager.stop();
    }

    #[test]
    fn a_role_decides_whether_a_space_takes_writes() {
        let space = |role: &str, archived| Space {
            slug: "a".to_owned(),
            name: "A".to_owned(),
            role: role.to_owned(),
            agents: DEFAULT_AGENTS.to_owned(),
            archived,
            members: 1,
        };
        assert!(space("owner", false).writable());
        assert!(space("editor", false).writable());
        assert!(!space("viewer", false).writable());
        assert!(!space("owner", true).writable());
        assert!(!space("editor", true).writable());
        assert!(!space("viewer", true).writable());
    }
}
