// The spaces and pages shared with this user on this device (docs/06 §1, §7, §10;
// docs/agent/phase7-plan.md 7b, 7c): the last known list from `/api/v1/vaults`, kept in the
// app's data folder; each listed space open as a synced root in
// `<app data>/server-vaults/s-<slug>/`, and each share root in `.../p-<page_id>/`, with its
// own syncer; and a root no longer listed closed and its folder deleted, its unsynced edits
// kept first (`orphans`).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};

use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use vault_core::{ErrorCode, HeldAnswer, VaultPath, VaultService, unconfirmed_files};

use crate::account_commands::segment;
use crate::commands::{CommandError, CommandResult};
use crate::held_removals::{HeldRemovals, went_back};
use crate::left_edits::LeftEdits;
use crate::lock;
use crate::orphans::Orphans;
use crate::server_api::{ApiError, ApiResult};
use crate::server_commands::open_copy;
use crate::server_copies::{move_aside, root_folder};
use crate::server_link::{ServerLink, Session, SyncTarget};
use crate::sides::{Side, SyncedRoot, SyncedRoots, valid_slug};
use crate::space_record::{KeptSpace, Listed, ListedVault, RECORD_FILE, RootPlace, SpaceRecord};
use crate::space_sync::{SpaceSync, synced_file, synced_paths, unsynced};
use crate::sync_runner::{RunOutcome, SyncEvent, Syncer, SyncerSetup, UnsavedPage};
use crate::vault_place::write_data;

const ROLES: [&str; 3] = ["owner", "editor", "viewer"];
pub const LEVELS: [&str; 3] = ["view", "comment", "edit"];
pub const AGENT_ACCESS: [&str; 3] = ["read_write", "read_only", "none"];
// Spaces let members' agents read and write until the owner says otherwise (docs/06 §4).
pub(crate) const DEFAULT_AGENTS: &str = "read_write";
pub(crate) const AGENTS_NONE: &str = "none";
// Where a copy keeps its state, history and index.
const CORTEX_FOLDER: &str = ".cortex";

// A space as the webview lists it. `role` is `owner`, `editor` or `viewer`; `agents` is
// `read_write`, `read_only` or `none`; `repos` its linked GitHub repositories, `owner/name`,
// in the order they were linked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub slug: String,
    pub name: String,
    pub role: String,
    pub agents: String,
    pub archived: bool,
    pub members: u32,
    // Absent from records kept before spaces could link repositories.
    #[serde(default)]
    pub repos: Vec<String>,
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

    // None when members' agents may not reach the space, else whether they may write there:
    // not as a viewer, nor in an archived space, nor where agents may only read.
    pub fn for_agents(&self) -> Option<bool> {
        (self.agents != AGENTS_NONE).then(|| self.writable() && self.agents == DEFAULT_AGENTS)
    }
}

// A page shared with this user, as the webview lists it: `slug` is its root page's file
// slug, `sharer` its owner's name, `level` `view`, `comment` or `edit`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedRoot {
    pub slug: String,
    pub title: String,
    pub sharer: String,
    pub level: String,
}

impl SharedRoot {
    // Only Can edit writes pages; Can comment comments through the server (docs/06 §10).
    pub fn writable(&self) -> bool {
        self.level == "edit"
    }
}

// One of the user's own Server pages shared on its own, for its badge (docs/06 §10, Shared
// Badge): `path` as the webview names it, `people` with access, `links` its public links.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPage {
    pub path: String,
    pub people: u32,
    pub links: u32,
}

// An open root agents may reach, and whether they may write there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRoot {
    pub side: Side,
    pub writable: bool,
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

// What the window hears from the spaces and share roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceEvent {
    // The list of spaces changed.
    Listed(Vec<Space>),
    // The list of pages shared with the user changed.
    SharedListed(Vec<SharedRoot>),
    // The user's own shared pages changed.
    SharedPages(Vec<SharedPage>),
    // A root closed as no longer listed; `kept` files with unsynced edits went to orphans.
    Removed {
        side: Side,
        name: String,
        kept: usize,
    },
    // Paths a root's sync wrote, as the webview names them.
    Changed(Vec<String>),
    // Every page of a root that stays unsynced until its text is changed.
    Unsaved {
        side: Side,
        pages: Vec<UnsavedPage>,
    },
    // What the user is to keep or remove of a root, or the whole root (`answer_gone`).
    Held(HeldRemovals),
    // A root's folder opened, so its attachments may load.
    Opened(PathBuf),
}

pub type SpaceNotify = Arc<dyn Fn(SpaceEvent) + Send + Sync>;

pub struct SpaceManager {
    link: Arc<ServerLink>,
    roots: Arc<SyncedRoots>,
    orphans: Arc<Orphans>,
    data_dir: PathBuf,
    // Where a space's index goes if its copy ever opens read-only.
    index_cache: PathBuf,
    device_id: String,
    runtime: Handle,
    notify: SpaceNotify,
    record: Mutex<SpaceRecord>,
    syncers: Mutex<BTreeMap<Side, Arc<Syncer>>>,
    // Held while roots open or close, so a refresh never overlaps another.
    changing: tokio::sync::Mutex<()>,
    // The roots a server that went back no longer lists, as the window was asked about each.
    gone: Mutex<BTreeMap<Side, HeldRemovals>>,
    // Asks the refresh loop for one more refresh; requests meanwhile share it.
    wanted: Notify,
    stop: CancellationToken,
}

pub struct SpaceSetup {
    pub link: Arc<ServerLink>,
    pub roots: Arc<SyncedRoots>,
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
            gone: Mutex::default(),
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

    // No refresh runs while this is held.
    #[cfg(test)]
    pub async fn pause(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.changing.lock().await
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

    // The pages shared with the user, as last listed.
    pub fn shared(&self) -> Vec<SharedRoot> {
        shared_of(&lock(&self.record))
    }

    // The user's own shared pages, as last listed.
    pub fn shared_pages(&self) -> Vec<SharedPage> {
        lock(&self.record).pages.clone()
    }

    // The unsynced edits in the copies here that stop showing once `next_user`, or someone,
    // signs in at `next_url`; None without any, or when the copies are theirs already.
    pub async fn left_edits(&self, next_url: &str, next_user: Option<&str>) -> Option<LeftEdits> {
        let record = lock(&self.record).clone();
        if record.url == next_url && next_user.is_none_or(|user| record.user == user) {
            return None;
        }
        let data_dir = self.data_dir.clone();
        let (next_url, next_user) = (next_url.to_owned(), next_user.map(str::to_owned));
        let find = move || LeftEdits::find(&record, &data_dir, &next_url, next_user.as_deref());
        let found = tokio::task::spawn_blocking(find).await;
        found.unwrap_or_else(|error| {
            eprintln!("Couldn't check the spaces for unsynced edits: {error}");
            None
        })
    }

    // The server's vault id of the space or share root `side`.
    pub fn vault_of(&self, side: &Side) -> Option<String> {
        Some(lock(&self.record).place(side)?.vault_id)
    }

    // The space or share root with `vault_id`.
    pub fn side_of(&self, vault_id: &str) -> Option<Side> {
        let record = lock(&self.record);
        let places = record.places();
        let place = places
            .into_iter()
            .find(|place| place.vault_id == vault_id)?;
        Some(place.side)
    }

    pub fn syncer(&self, side: &Side) -> Option<Arc<Syncer>> {
        lock(&self.syncers).get(side).cloned()
    }

    pub fn syncer_for_vault(&self, vault_id: &str) -> Option<Arc<Syncer>> {
        self.syncer(&self.side_of(vault_id)?)
    }

    // The listed roots agents may reach, open here or not, and whether they may write there.
    pub fn for_agents(&self) -> Vec<AgentRoot> {
        let record = lock(&self.record);
        let spaces = record.spaces.iter().filter_map(|kept| {
            let writable = kept.space.for_agents()?;
            let side = Side::Space(kept.space.slug.clone());
            Some(AgentRoot { side, writable })
        });
        let shared = record.shared.iter().filter_map(|kept| {
            let writable = kept.for_agents()?;
            let side = Side::Shared(kept.root.slug.clone());
            Some(AgentRoot { side, writable })
        });
        spaces.chain(shared).collect()
    }

    // Asks each open root for a round.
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
            if let Some(root) = self.roots.get(&Side::Space(slug.to_owned()))
                && let Some(kept) = record.find(slug)
            {
                root.writable
                    .store(kept.space.writable(), std::sync::atomic::Ordering::Relaxed);
            }
            (self.notify)(SpaceEvent::Listed(spaces_of(&record)));
        }
    }

    // At launch: opens the kept roots of the server and user paired now, without asking the
    // server, so they work offline.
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
        for place in record.places() {
            if let Err(error) = self.open(&place, false).await {
                eprintln!("{} didn't open: {error}", place.side);
            }
        }
    }

    // Closes every root, keeping their folders, as when the server is turned off.
    async fn close_open(&self) {
        let open: Vec<Side> = self.roots.all().into_iter().map(|(side, _)| side).collect();
        for side in open {
            self.close(&side).await;
        }
    }

    // Lists the spaces and share roots with the server: each listed root opens or takes its
    // new role or level, and each one no longer listed is removed, or stays until the user
    // answers when the server went back. A share root whose slug changed opens under its new
    // one, from the same folder. Without a pairing every root closes.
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
        let mut record = lock(&self.record).clone();
        let ours = record.belongs_to(&session.url, &session.user);
        let route = match record.marker.as_deref().filter(|_| ours) {
            Some(marker) => format!("/api/v1/vaults?marker={}", segment(marker)),
            None => "/api/v1/vaults".to_owned(),
        };
        let listed: Listed = self.link.api().get(&session, &route).await?;
        let personal = listed.vaults.iter().find(|vault| vault.is_personal());
        let personal = personal.map(|vault| vault.vault_id.clone());
        self.orphans.set_has_personal(personal.is_some());
        if !ours {
            // Another server or user: its roots close, their folders left as they are.
            self.close_open().await;
            record = SpaceRecord {
                url: session.url.clone(),
                user: session.user.clone(),
                ..SpaceRecord::default()
            };
        }
        let mut next = SpaceRecord {
            url: session.url.clone(),
            user: session.user.clone(),
            marker: listed.marker,
            ..SpaceRecord::default()
        };
        for vault in listed.vaults {
            match vault.kind.as_deref() {
                Some("space") => next
                    .spaces
                    .extend(self.listed_space(&session, &record, vault).await),
                Some("shared") => next.shared.extend(vault.shared()),
                _ => {}
            }
        }
        // A guest has no pages of their own to share.
        if let Some(vault_id) = &personal {
            next.pages = self
                .own_shared_pages(&session, vault_id)
                .await
                .unwrap_or_else(|| record.pages.clone());
        }
        let gone = record.not_in(&next);
        if self
            .may_be_lost(&session, personal, &gone, listed.marker_known)
            .await
        {
            next.keep_gone(&record, gone);
        } else {
            for gone in gone.places() {
                self.remove(&gone, None).await;
            }
        }
        let (before, after) = (record.places(), next.places());
        for was in &before {
            let moved = after
                .iter()
                .any(|place| place.vault_id == was.vault_id && place.side != was.side);
            if moved {
                self.close(&was.side).await;
            }
        }
        for place in &after {
            let ours = before
                .iter()
                .any(|was| was.vault_id == place.vault_id && was.folder == place.folder);
            if let Err(error) = self.open(place, !ours).await {
                eprintln!("{} didn't open: {error}", place.side);
            }
        }
        self.keep(&next);
        *lock(&self.record) = next.clone();
        if record.spaces != next.spaces {
            (self.notify)(SpaceEvent::Listed(spaces_of(&next)));
        }
        if record.shared != next.shared {
            (self.notify)(SpaceEvent::SharedListed(shared_of(&next)));
        }
        if record.pages != next.pages {
            (self.notify)(SpaceEvent::SharedPages(next.pages));
        }
        Ok(())
    }

    // Whether the roots of `gone`, no longer listed, are to stay for now:
    // - They may be lost on the server, so the window asks about each. Only a server that knows
    //   the last list's marker (`marker_known`) took them away; an older one can't tell.
    // - The user's own vault `personal` went back alone, which asks too. A guest has none.
    // - That vault's copy isn't open to tell, so the next refresh sees to them.
    async fn may_be_lost(
        &self,
        session: &Session,
        personal: Option<String>,
        gone: &SpaceRecord,
        marker_known: bool,
    ) -> bool {
        let places = gone.places();
        if places.is_empty() {
            self.ask_about(BTreeMap::new());
            let handled = |vault: &mut vault_core::Vault| vault.went_back_handled();
            if let Ok(Err(error)) = self.orphans.personal().run(handled).await {
                eprintln!("Couldn't note that the server's spaces are all here: {error}");
            }
            return false;
        }
        if marker_known {
            let Some(vault_id) = personal else {
                return false;
            };
            let target = SyncTarget {
                url: session.url.clone(),
                token: session.token.clone(),
                user: session.user.clone(),
                vault_id,
            };
            match went_back(&self.link, self.orphans.personal(), target).await {
                Ok(false) => return false,
                Ok(true) => {}
                Err(error) => {
                    eprintln!("Left spaces the server no longer lists for now: {error}");
                    return true;
                }
            }
        }
        let data_dir = self.data_dir.clone();
        let counted = tokio::task::spawn_blocking(move || {
            let held = places.into_iter().map(|place| {
                let files = synced_paths(&root_folder(&data_dir, &place.folder))?;
                let held = HeldRemovals::whole(place.side.clone(), place.name, &files);
                Ok((place.side, held))
            });
            held.collect::<io::Result<BTreeMap<_, _>>>()
        });
        match counted.await.map_err(io::Error::other).flatten() {
            Ok(mut held) => {
                // An empty root is nothing to ask about.
                held.retain(|_, held| held.count() > 0);
                let waits = !held.is_empty();
                self.ask_about(held);
                waits
            }
            Err(error) => {
                eprintln!("Couldn't read a space the server no longer lists: {error}");
                true
            }
        }
    }

    // Tells the window which whole roots wait for an answer, each when that changed.
    fn ask_about(&self, held: BTreeMap<Side, HeldRemovals>) {
        let before = std::mem::replace(&mut *lock(&self.gone), held.clone());
        for side in before.keys().filter(|side| !held.contains_key(side)) {
            (self.notify)(SpaceEvent::Held(HeldRemovals::none(side.clone())));
        }
        for (side, held) in held {
            if before.get(&side) != Some(&held) {
                eprintln!(
                    "Left {side} as it is here, as the server no longer has it, until the user keeps or removes its pages."
                );
                (self.notify)(SpaceEvent::Held(held));
            }
        }
    }

    // Carries out the user's answer about the whole root `side` of `count` files: its files are
    // kept in the user's own pages (`orphans`), or only its unsynced edits, and it goes from the
    // list. When some couldn't be kept, it stays as it is and asks on. Returns whether it is one
    // the window was asked about.
    pub async fn answer_gone(
        &self,
        side: &Side,
        count: usize,
        answer: HeldAnswer,
    ) -> CommandResult<bool> {
        let _changing = self.changing.lock().await;
        let asked = lock(&self.gone).get(side).map(HeldRemovals::count);
        match asked {
            None => return Ok(false),
            Some(asked) if asked != count => return Ok(true),
            Some(_) => {}
        }
        let place = lock(&self.record).place(side);
        if let Some(place) = place
            && !self.remove(&place, Some(answer)).await
        {
            // It was closed to be read.
            self.refresh_soon();
            let message = format!(
                "Couldn't copy every page of “{}”, so nothing was removed. Check that this device has free space, then try again.",
                place.name
            );
            return Err(CommandError::new(ErrorCode::Internal, message));
        }
        self.forget(side);
        Ok(true)
    }

    // The user deleted the space `slug` on the server: it goes here as one no longer listed does,
    // with no question, whatever the server can tell of it.
    pub async fn deleted(&self, slug: &str) {
        let _changing = self.changing.lock().await;
        let side = Side::Space(slug.to_owned());
        let place = lock(&self.record).place(&side);
        if let Some(place) = place {
            self.remove(&place, None).await;
            self.forget(&side);
        }
    }

    // Takes the root `side` off the list, and any question about it.
    fn forget(&self, side: &Side) {
        let next = {
            let mut record = lock(&self.record);
            if let Some(place) = record.place(side) {
                record.drop_root(&place.vault_id);
            }
            record.clone()
        };
        self.keep(&next);
        if lock(&self.gone).remove(side).is_some() {
            (self.notify)(SpaceEvent::Held(HeldRemovals::none(side.clone())));
        }
        (self.notify)(match side {
            Side::Shared(_) => SpaceEvent::SharedListed(shared_of(&next)),
            _ => SpaceEvent::Listed(spaces_of(&next)),
        });
    }

    // `GET /api/v1/vaults/<personal>/shared-pages`, paths as the webview names them; None
    // when it couldn't be asked, so the last known stay. A server without page sharing
    // shares none.
    async fn own_shared_pages(&self, session: &Session, vault_id: &str) -> Option<Vec<SharedPage>> {
        let route = format!("/api/v1/vaults/{}/shared-pages", segment(vault_id));
        let listed: ApiResult<Vec<SharedPage>> = self.link.api().get(session, &route).await;
        match listed {
            Ok(pages) => Some(
                pages
                    .into_iter()
                    .map(|page| SharedPage {
                        path: Side::Server.qualify(&page.path),
                        ..page
                    })
                    .collect(),
            ),
            Err(ApiError::Code(vault_core::ErrorCode::NotFound, _)) => Some(Vec::new()),
            Err(error) => {
                eprintln!("Couldn't list the shared pages: {error:?}");
                None
            }
        }
    }

    // A listed space as a kept one, if it is a space this build can name.
    async fn listed_space(
        &self,
        session: &Session,
        record: &SpaceRecord,
        vault: ListedVault,
    ) -> Option<KeptSpace> {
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
                repos: vault.repos,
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

    // Opens the root at `place` if it isn't open, else gives it its role or level now. A
    // folder that isn't known to be this root's (`fresh`) is moved aside first, never synced
    // with it.
    async fn open(self: &Arc<Self>, place: &RootPlace, fresh: bool) -> io::Result<()> {
        let writable = place.writable;
        if let Some(root) = self.roots.get(&place.side) {
            root.writable
                .store(writable, std::sync::atomic::Ordering::Relaxed);
            return Ok(());
        }
        let folder = root_folder(&self.data_dir, &place.folder);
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
            place.side.clone(),
            Arc::new(SyncedRoot {
                service,
                writable: Arc::clone(&flag),
            }),
        );
        let space = SpaceSync {
            side: place.side.clone(),
            vault_id: place.vault_id.clone(),
            writable: flag,
            synced: synced_file(&self.data_dir, &place.folder),
            orphans: Arc::clone(&self.orphans),
            orphaned_as: place.orphaned_as.clone(),
        };
        let syncer = Syncer::new(SyncerSetup {
            link: Arc::clone(&self.link),
            vault: queue,
            device_id: self.device_id.clone(),
            notify: self.sync_notify(),
            runtime: self.runtime.clone(),
            space: Some(space),
        });
        syncer.start();
        lock(&self.syncers).insert(place.side.clone(), Arc::clone(&syncer));
        syncer.opened().await;
        Ok(())
    }

    // A root's sync: its writes go to the window, and a failed round lists the roots again,
    // as it fails once the user is no longer in the space or the page's share ended.
    fn sync_notify(self: &Arc<Self>) -> Arc<dyn Fn(SyncEvent) + Send + Sync> {
        let manager: Weak<Self> = Arc::downgrade(self);
        let notify = Arc::clone(&self.notify);
        Arc::new(move |event| match event {
            SyncEvent::Changed(paths) => notify(SpaceEvent::Changed(paths)),
            SyncEvent::Unsaved { side, pages } => notify(SpaceEvent::Unsaved { side, pages }),
            SyncEvent::Held(held) => notify(SpaceEvent::Held(held)),
            SyncEvent::Finished(RunOutcome::Failed) => {
                if let Some(manager) = manager.upgrade() {
                    manager.refresh_soon();
                }
            }
            SyncEvent::Finished(_) | SyncEvent::Status(_) => {}
        })
    }

    // Stops a root's sync and closes its vault; its folder stays.
    async fn close(&self, side: &Side) {
        if let Some(syncer) = lock(&self.syncers).remove(side) {
            syncer.stop();
            syncer.nothing_waits();
        }
        if let Some(root) = self.roots.remove(side) {
            let vault = root.service.with_slot(Option::take).await.ok().flatten();
            // Closing joins the vault's workers, off the async workers.
            let _ = tokio::task::spawn_blocking(move || drop(vault)).await;
        }
    }

    // A root no longer listed: closed, what only it may hold kept in orphans, then its folder
    // deleted. If any couldn't be kept, the folder stays, and this returns false. By the user's
    // `answer` all its files are kept, or only unsynced edits, and the window needs no telling.
    async fn remove(&self, gone: &RootPlace, answer: Option<HeldAnswer>) -> bool {
        let side = &gone.side;
        self.close(side).await;
        let folder = root_folder(&self.data_dir, &gone.folder);
        let synced = synced_file(&self.data_dir, &gone.folder);
        let reading = (folder.clone(), synced.clone());
        let read = tokio::task::spawn_blocking(move || {
            let (folder, synced) = reading;
            let paths = match answer {
                None => only_here(&folder, &synced)?,
                Some(HeldAnswer::Keep) => synced_paths(&folder)?,
                Some(HeldAnswer::Remove) => unsynced(&folder, &synced)?,
            };
            read_files(&folder, paths)
        })
        .await;
        let files = match read {
            Ok(Ok(files)) => files,
            Ok(Err(error)) => {
                eprintln!("Left the folder of {side}, as its edits couldn't be read: {error}");
                return false;
            }
            Err(error) => {
                eprintln!("Left the folder of {side}: {error}");
                return false;
            }
        };
        let mut kept = 0;
        let mut all_kept = true;
        for (path, bytes) in files {
            match self.orphans.keep(&gone.orphaned_as, &path, bytes).await {
                Ok(()) => kept += 1,
                Err(error) => {
                    eprintln!("Couldn't keep {} from {side}: {error}", path.as_str());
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
                eprintln!("Couldn't delete the folder of {side}: {error}");
            }
        }
        if answer.is_none() {
            (self.notify)(SpaceEvent::Removed {
                side: side.clone(),
                name: gone.name.clone(),
                kept,
            });
        }
        all_kept
    }
}

// The files of the copy at `folder` that the server may not have: unsynced edits, and those sync
// held or hasn't seen there since the server went back.
fn only_here(folder: &Path, synced: &Path) -> io::Result<Vec<VaultPath>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut files = unsynced(folder, synced)?;
    let unconfirmed = unconfirmed_files(folder).map_err(io::Error::other)?;
    let more: Vec<VaultPath> = synced_paths(folder)?
        .into_iter()
        .filter(|path| unconfirmed.contains(path.as_str()) && !files.contains(path))
        .collect();
    files.extend(more);
    Ok(files)
}

fn spaces_of(record: &SpaceRecord) -> Vec<Space> {
    record
        .spaces
        .iter()
        .map(|kept| kept.space.clone())
        .collect()
}

fn shared_of(record: &SpaceRecord) -> Vec<SharedRoot> {
    record.shared.iter().map(|kept| kept.root.clone()).collect()
}

// What sync knows of the copy goes first. Cut off there, pages missing from a space listed again
// come back, rather than count as deleted here.
fn remove_folder(folder: &Path) -> io::Result<()> {
    for folder in [&folder.join(CORTEX_FOLDER), folder] {
        match fs::remove_dir_all(folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

// The copy's files at `paths` with their bytes.
fn read_files(folder: &Path, paths: Vec<VaultPath>) -> io::Result<Vec<(VaultPath, Vec<u8>)>> {
    let mut files = Vec::new();
    for path in paths {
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
    use crate::server_copies::user_folder;
    use crate::server_link::tests::{stub_sign_in, with_stub_sign_in};
    use crate::space_sync::record_synced;

    // A stand-in server signing `alice` in, listing what `vaults` holds now, and keeping each
    // presence sent.
    pub(crate) struct Fake {
        vaults: Arc<Mutex<Value>>,
        // What `shared-pages` answers for the personal vault.
        pages: Arc<Mutex<Value>>,
        pub(crate) posted: Arc<Mutex<Vec<(String, Value)>>>,
        dir: tempfile::TempDir,
        personal: VaultService,
        pub(crate) link: Arc<ServerLink>,
        pub(crate) manager: Arc<SpaceManager>,
        roots: Arc<SyncedRoots>,
        heard: Arc<Mutex<Vec<SpaceEvent>>>,
    }

    fn listing(spaces: &[(&str, &str, bool)]) -> Value {
        let mut vaults =
            vec![json!({ "vault_id": "u-alice", "role": "owner", "kind": "personal" })];
        for (slug, role, archived) in spaces {
            vaults.push(json!({
                "vault_id": format!("s-{slug}"), "role": role, "kind": "space",
                "name": format!("Team {slug}"), "slug": slug, "archived": archived,
                "agent_access": "read_only", "members": 3, "repos": [format!("acme/{slug}")],
            }));
        }
        json!({ "vaults": vaults, "marker": "m1", "marker_known": true })
    }

    // `listing` from a server without markers, which can't tell what it lost.
    fn old_listing(spaces: &[(&str, &str, bool)]) -> Value {
        json!({ "vaults": listing(spaces)["vaults"] })
    }

    // The fake's links: each listed space starts with `acme/<slug>`.
    type Links = Arc<Mutex<BTreeMap<String, Vec<String>>>>;

    fn links_routes(links: Links) -> Router {
        use axum::extract::Path as Segments;
        let linking = Arc::clone(&links);
        Router::new()
            .route(
                "/api/v1/vaults/{id}/repos",
                post(
                    move |Segments(id): Segments<String>, axum::Json(body): axum::Json<Value>| {
                        let mut links = lock(&linking);
                        let linked = links.entry(id).or_default();
                        for repo in body["repos"].as_array().unwrap() {
                            let repo = repo.as_str().unwrap().to_owned();
                            if !linked.iter().any(|had| had.eq_ignore_ascii_case(&repo)) {
                                linked.push(repo);
                            }
                        }
                        let answer = json!({ "repos": linked });
                        async move { axum::Json(answer) }
                    },
                ),
            )
            .route(
                "/api/v1/vaults/{id}/repos/{owner}/{name}",
                axum::routing::delete(
                    move |Segments((id, owner, name)): Segments<(String, String, String)>| {
                        let mut links = lock(&links);
                        let linked = links.entry(id).or_default();
                        let repo = format!("{owner}/{name}");
                        linked.retain(|had| !had.eq_ignore_ascii_case(&repo));
                        let answer = json!({ "repos": linked });
                        async move { axum::Json(answer) }
                    },
                ),
            )
    }

    pub(crate) async fn fake(spaces: &[(&str, &str, bool)]) -> Fake {
        let vaults = Arc::new(Mutex::new(listing(spaces)));
        let listed = Arc::clone(&vaults);
        let links: Links = Arc::new(Mutex::new(
            spaces
                .iter()
                .map(|(slug, ..)| (format!("s-{slug}"), vec![format!("acme/{slug}")]))
                .collect(),
        ));
        let pages = Arc::new(Mutex::new(json!([])));
        let own = Arc::clone(&pages);
        let posted = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&posted);
        let app = Router::new()
            .route(
                "/api/v1/vaults",
                get(move || {
                    let listed = lock(&listed).clone();
                    async move { axum::Json(listed) }
                }),
            )
            .route(
                "/api/v1/vaults/{id}/shared-pages",
                get(
                    move |axum::extract::Path(id): axum::extract::Path<String>| {
                        let pages = lock(&own).clone();
                        async move {
                            use axum::response::IntoResponse;
                            match id.as_str() {
                                "u-alice" => axum::Json(pages).into_response(),
                                _ => axum::http::StatusCode::FORBIDDEN.into_response(),
                            }
                        }
                    },
                ),
            )
            // The user's own copy never synced, so any log will do.
            .route(
                "/api/v1/vaults/{id}/sync/manifest",
                get(|| async {
                    axum::Json(json!({
                        "server_version": vault_core::SYNC_VERSION,
                        "min_client_version": vault_core::SYNC_VERSION, "epoch": "e", "seq": 0,
                        "full": true, "entries": [], "moves": [],
                    }))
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
            )
            .merge(links_routes(links));
        let (url, _) = serve(with_stub_sign_in(app)).await;
        let dir = tempfile::tempdir().unwrap();
        let link = Arc::new(ServerLink::new(
            dir.path().to_path_buf(),
            Arc::new(MemoryStore::new(true)),
        ));
        stub_sign_in(&link, &url).await;
        let session = link.session().await.unwrap().unwrap();
        let me = user_folder(dir.path(), &session.url, &session.user);
        std::fs::create_dir_all(&me).unwrap();
        let vault = Vault::open(me, &dir.path().join("me-cache")).unwrap();
        let personal = VaultService::start(Some(vault)).unwrap();
        let roots = Arc::new(SyncedRoots::default());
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
            pages,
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

    // A share root as `/vaults` lists it to a guest: `p-<id>`, its slug, title and level.
    pub(crate) fn share(id: &str, slug: &str, level: &str) -> Value {
        json!({
            "vault_id": format!("p-{id}"), "role": level, "kind": "shared",
            "name": format!("Page {slug}"), "slug": slug, "sharer": "Bea",
            "agent_access": "read_write",
        })
    }

    impl Fake {
        fn list(&self, spaces: &[(&str, &str, bool)]) {
            *lock(&self.vaults) = listing(spaces);
        }

        // Lists `spaces` and the share roots `shared`.
        pub(crate) fn list_shared(&self, spaces: &[(&str, &str, bool)], shared: &[Value]) {
            let mut listed = listing(spaces);
            let vaults = listed["vaults"].as_array_mut().unwrap();
            vaults.extend(shared.iter().cloned());
            *lock(&self.vaults) = listed;
        }

        fn space(&self, slug: &str) -> Option<Arc<SyncedRoot>> {
            self.roots.get(&Side::Space(slug.to_owned()))
        }

        fn shared_root(&self, slug: &str) -> Option<Arc<SyncedRoot>> {
            self.roots.get(&Side::Shared(slug.to_owned()))
        }

        fn removed(&self) -> Vec<(String, usize)> {
            let heard = lock(&self.heard);
            heard
                .iter()
                .filter_map(|event| match event {
                    SpaceEvent::Removed { side, kept, .. } => Some((side.to_string(), *kept)),
                    _ => None,
                })
                .collect()
        }

        fn folder(&self, slug: &str) -> PathBuf {
            root_folder(self.dir.path(), &format!("s-{slug}"))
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
                    "agents": "read_only", "archived": false, "members": 3,
                    "repos": ["acme/team"] }),
        );
        assert!(fake.space("team").unwrap().writable());
        assert!(!fake.space("board").unwrap().writable());
        assert!(fake.folder("team").join(".cortex").is_dir());
        let board = Side::Space("board".to_owned());
        assert_eq!(fake.manager.side_of("s-board"), Some(board));
        assert!(
            matches!(lock(&fake.heard).last(), Some(SpaceEvent::Listed(spaces)) if spaces.len() == 2)
        );

        // An archived space is read-only to everyone, its owner too.
        fake.list(&[("team", "editor", true), ("board", "owner", true)]);
        fake.manager.refresh().await.unwrap();
        assert!(!fake.space("team").unwrap().writable());
        assert!(!fake.space("board").unwrap().writable());

        let kept = SpaceRecord::load(fake.dir.path());
        assert_eq!(kept.user, "alice");
        assert_eq!(kept.spaces.len(), 2);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_no_longer_listed_keeps_only_its_unsynced_edits() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        let team = fake.space("team").unwrap();
        put(&team.service, "synced.md", "As on the server\n").await;
        put(&team.service, "edited.md", "Before\n").await;
        let root = team
            .service
            .run(|vault| vault.root().to_path_buf())
            .await
            .unwrap();
        let synced = synced_file(fake.dir.path(), "s-team");
        record_synced(&team.service.queue(), &root, &synced, || true)
            .await
            .unwrap();
        put(&team.service, "edited.md", "My edit\n").await;
        put(&team.service, "new.md", "Never synced\n").await;
        drop(team);

        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.space("team").is_none());
        assert!(fake.manager.list().is_empty());
        assert!(!fake.folder("team").exists());
        assert_eq!(fake.removed(), [("space:team".to_owned(), 2)]);
        let kept = text(&fake.personal, "orphaned/team/edited.md").await;
        assert_eq!(kept.as_deref(), Some("My edit\n"));
        let kept = text(&fake.personal, "orphaned/team/new.md").await;
        assert_eq!(kept.as_deref(), Some("Never synced\n"));
        assert_eq!(text(&fake.personal, "orphaned/team/synced.md").await, None);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_no_longer_listed_keeps_unsynced_views() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        let team = fake.space("team").unwrap();
        put(&team.service, "synced.views.yaml", "views: []\n").await;
        put(&team.service, "edited.views.yaml", "views: []\n").await;
        let root = fs::canonicalize(fake.folder("team")).unwrap();
        let synced = synced_file(fake.dir.path(), "s-team");
        record_synced(&team.service.queue(), &root, &synced, || true)
            .await
            .unwrap();
        let mine = "views:\n- name: Mine\n";
        put(&team.service, "edited.views.yaml", mine).await;
        drop(team);

        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert_eq!(fake.removed(), [("space:team".to_owned(), 1)]);
        let kept = text(&fake.personal, "orphaned/team/edited.views.yaml").await;
        assert_eq!(kept.as_deref(), Some(mine));
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_never_synced_keeps_every_file() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        put(&fake.space("team").unwrap().service, "a.md", "A\n").await;
        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert_eq!(fake.removed(), [("space:team".to_owned(), 1)]);
        assert!(text(&fake.personal, "orphaned/team/a.md").await.is_some());
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_that_cant_be_kept_from_is_left_in_place() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        put(&fake.space("team").unwrap().service, "a.md", "A\n").await;
        // Neither the personal vault nor the app data folder takes files.
        let mine = fake.personal.run(|vault| vault.root().to_path_buf());
        std::fs::write(mine.await.unwrap().join("orphaned"), "").unwrap();
        std::fs::write(fake.dir.path().join("orphaned"), "").unwrap();
        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.space("team").is_none());
        assert!(fake.folder("team").join("a.md").is_file());
        assert_eq!(fake.removed(), [("space:team".to_owned(), 0)]);
        fake.manager.stop();
    }

    // As at launch: only the user's own copy tells whether the server lost the space.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_no_longer_listed_stays_while_the_users_own_copy_is_closed() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        put(&fake.space("team").unwrap().service, "a.md", "A\n").await;
        let taken = fake.personal.with_slot(|slot| slot.take()).await.unwrap();
        fake.list(&[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.folder("team").join("a.md").is_file());
        assert_eq!(fake.manager.list().len(), 1);
        assert!(fake.removed().is_empty());

        let put_back = fake.personal.with_slot(|slot| *slot = taken).await;
        put_back.unwrap();
        fake.manager.refresh().await.unwrap();
        assert!(fake.manager.list().is_empty());
        assert_eq!(fake.removed(), [("space:team".to_owned(), 1)]);
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_an_older_server_no_longer_lists_stays_until_answered() {
        for answer in [HeldAnswer::Keep, HeldAnswer::Remove] {
            let fake = fake(&[]).await;
            *lock(&fake.vaults) = old_listing(&[("team", "editor", false)]);
            fake.manager.refresh().await.unwrap();
            put(&fake.space("team").unwrap().service, "a.md", "A\n").await;
            *lock(&fake.vaults) = old_listing(&[]);
            fake.manager.refresh().await.unwrap();
            assert_eq!(fake.manager.list().len(), 1);
            assert!(fake.folder("team").join("a.md").is_file());
            assert!(fake.removed().is_empty());

            let team = Side::Space("team".to_owned());
            assert!(fake.manager.answer_gone(&team, 1, answer).await.unwrap());
            assert!(fake.manager.list().is_empty());
            assert!(!fake.folder("team").exists());
            // Never synced, so it is kept either way.
            assert!(text(&fake.personal, "orphaned/team/a.md").await.is_some());
            fake.manager.stop();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_lost_space_whose_pages_cant_be_copied_stays_and_says_so() {
        let fake = fake(&[]).await;
        *lock(&fake.vaults) = old_listing(&[("team", "editor", false)]);
        fake.manager.refresh().await.unwrap();
        put(&fake.space("team").unwrap().service, "a.md", "A\n").await;
        *lock(&fake.vaults) = old_listing(&[]);
        fake.manager.refresh().await.unwrap();
        // Neither the personal vault nor the app data folder takes files.
        let mine = fake.personal.run(|vault| vault.root().to_path_buf());
        let blocked = [mine.await.unwrap(), fake.dir.path().to_path_buf()];
        for folder in &blocked {
            fs::write(folder.join("orphaned"), "").unwrap();
        }
        let team = Side::Space("team".to_owned());
        let answered = fake.manager.answer_gone(&team, 1, HeldAnswer::Keep).await;
        assert!(answered.is_err());
        fake.manager.refresh().await.unwrap();
        assert!(fake.space("team").is_some());
        assert!(fake.folder("team").join("a.md").is_file());

        for folder in &blocked {
            fs::remove_file(folder.join("orphaned")).unwrap();
        }
        let answered = fake.manager.answer_gone(&team, 1, HeldAnswer::Keep).await;
        assert!(answered.unwrap());
        assert!(text(&fake.personal, "orphaned/team/a.md").await.is_some());
        assert!(fake.manager.list().is_empty());
        fake.manager.stop();
    }

    // Folders that can't be emptied stand in for the app being closed halfway.
    #[cfg(unix)]
    #[test]
    fn a_folder_deleted_only_in_part_has_lost_its_sync_state_first() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("s-team");
        fs::create_dir_all(folder.join(CORTEX_FOLDER)).unwrap();
        let locked: Vec<PathBuf> = (0..20).map(|n| folder.join(format!("p{n}"))).collect();
        let allow = |folder: &Path, mode| {
            fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
        };
        for sub in &locked {
            fs::create_dir(sub).unwrap();
            fs::write(sub.join("page.md"), "text\n").unwrap();
            allow(sub, 0o500);
        }
        let removed = remove_folder(&folder);
        locked.iter().for_each(|sub| allow(sub, 0o700));
        assert!(removed.is_err());
        assert!(!folder.join(CORTEX_FOLDER).exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_not_known_as_the_spaces_is_moved_aside_not_synced() {
        let fake = fake(&[("team", "editor", false)]).await;
        std::fs::create_dir_all(fake.folder("team")).unwrap();
        std::fs::write(fake.folder("team").join("old.md"), "Another server's\n").unwrap();
        fake.manager.refresh().await.unwrap();
        assert!(!fake.folder("team").join("old.md").exists());
        let aside: Vec<_> = std::fs::read_dir(root_folder(fake.dir.path(), ""))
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
        assert!(fake.space("team").is_none());
        assert!(fake.folder("team").is_dir());
        fake.manager.open_kept().await;
        assert!(fake.space("team").is_none());

        link.set(true, url).await.unwrap();
        fake.manager.open_kept().await;
        let team = fake.space("team").unwrap();
        assert!(!team.writable.load(Ordering::Relaxed));
        fake.manager.stop();
    }

    // Older servers send no `kind`, and list only the user's own vault, as its owner.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_older_servers_owned_vault_is_the_users_own() {
        let fake = fake(&[]).await;
        *lock(&fake.vaults) = json!({ "vaults": [{ "vault_id": "u-alice", "role": "owner" }] });
        *lock(&fake.pages) = json!([{ "path": "plan.md", "people": 1, "links": 0 }]);
        fake.manager.refresh().await.unwrap();
        assert_eq!(
            json!(fake.manager.shared_pages()),
            json!([{ "path": "server:plan.md", "people": 1, "links": 0 }]),
        );
        fake.manager.stop();
    }

    const ACME: &str = "0123456789ab";
    const PLAN: &str = "ba9876543210";

    #[tokio::test(flavor = "multi_thread")]
    async fn the_users_own_shared_pages_are_kept_for_their_badges() {
        let fake = fake(&[]).await;
        *lock(&fake.pages) = json!([{ "path": "work/acme.md", "people": 2, "links": 1 }]);
        fake.manager.refresh().await.unwrap();
        let badges = json!([{ "path": "server:work/acme.md", "people": 2, "links": 1 }]);
        assert_eq!(json!(fake.manager.shared_pages()), badges);
        // Heard once: a refresh with nothing new stays quiet.
        fake.manager.refresh().await.unwrap();
        let heard = |fake: &Fake| {
            let heard = lock(&fake.heard);
            let pages = heard.iter().filter_map(|event| match event {
                SpaceEvent::SharedPages(pages) => Some(json!(pages)),
                _ => None,
            });
            pages.collect::<Vec<_>>()
        };
        assert_eq!(heard(&fake), [badges]);
        *lock(&fake.pages) = json!([]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.manager.shared_pages().is_empty());
        assert_eq!(heard(&fake).len(), 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pages_shared_with_the_user_open_at_their_level_beside_spaces() {
        let fake = fake(&[("acme", "editor", false)]).await;
        let shared = [share(ACME, "acme", "edit"), share(PLAN, "plan", "comment")];
        fake.list_shared(&[("acme", "editor", false)], &shared);
        fake.manager.refresh().await.unwrap();
        assert_eq!(
            json!(fake.manager.shared()),
            json!([
                { "slug": "acme", "title": "Page acme", "sharer": "Bea", "level": "edit" },
                { "slug": "plan", "title": "Page plan", "sharer": "Bea", "level": "comment" },
            ]),
        );
        // A space and a share root of one slug are two roots.
        assert!(fake.space("acme").unwrap().writable());
        assert!(fake.shared_root("acme").unwrap().writable());
        assert!(!fake.shared_root("plan").unwrap().writable());
        let folder = root_folder(fake.dir.path(), &format!("p-{ACME}"));
        assert!(folder.join(".cortex").is_dir());
        let acme = Side::Shared("acme".to_owned());
        assert_eq!(fake.manager.vault_of(&acme), Some(format!("p-{ACME}")));
        assert!(
            fake.manager
                .syncer_for_vault(&format!("p-{PLAN}"))
                .is_some()
        );
        assert!(matches!(
            lock(&fake.heard).last(),
            Some(SpaceEvent::SharedListed(roots)) if roots.len() == 2
        ));
        let kept = SpaceRecord::load(fake.dir.path());
        assert_eq!((kept.spaces.len(), kept.shared.len()), (1, 2));
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_share_root_whose_page_was_renamed_reopens_under_its_new_slug() {
        let fake = fake(&[]).await;
        fake.list_shared(&[], &[share(ACME, "acme", "edit")]);
        fake.manager.refresh().await.unwrap();
        put(&fake.shared_root("acme").unwrap().service, "acme.md", "A\n").await;

        fake.list_shared(&[], &[share(ACME, "acme-corp", "view")]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.shared_root("acme").is_none());
        let renamed = fake.shared_root("acme-corp").unwrap();
        assert!(!renamed.writable());
        // The same folder, never moved aside nor removed.
        assert_eq!(
            text(&renamed.service, "acme.md").await.as_deref(),
            Some("A\n")
        );
        assert!(fake.removed().is_empty());
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_share_that_ended_keeps_its_unsynced_edits_under_orphaned_shared() {
        let fake = fake(&[]).await;
        fake.list_shared(&[], &[share(ACME, "acme", "edit")]);
        fake.manager.refresh().await.unwrap();
        put(
            &fake.shared_root("acme").unwrap().service,
            "acme/notes.md",
            "Mine\n",
        )
        .await;

        fake.list_shared(&[], &[]);
        fake.manager.refresh().await.unwrap();
        assert!(fake.shared_root("acme").is_none());
        assert!(!root_folder(fake.dir.path(), &format!("p-{ACME}")).exists());
        assert_eq!(fake.removed(), [("shared:acme".to_owned(), 1)]);
        let kept = text(&fake.personal, "orphaned/shared/acme/acme/notes.md").await;
        assert_eq!(kept.as_deref(), Some("Mine\n"));
        assert!(matches!(
            lock(&fake.heard).last(),
            Some(SpaceEvent::SharedListed(roots)) if roots.is_empty()
        ));
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn share_roots_this_build_cant_keep_apart_are_left_out() {
        let fake = fake(&[]).await;
        let odd = [
            share("0123", "short", "edit"),
            share("0123456789AB", "upper", "edit"),
            share(ACME, "a/b", "edit"),
            share(PLAN, "plan", "owner"),
        ];
        fake.list_shared(&[], &odd);
        fake.manager.refresh().await.unwrap();
        let listed = fake.manager.shared();
        // Only the last, and its unknown level only views.
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].slug.as_str(), listed[0].level.as_str()),
            ("plan", "view")
        );
        fake.manager.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn agents_reach_roots_as_their_access_and_level_allow() {
        let fake = fake(&[("team", "editor", false)]).await;
        let mut hidden = share(PLAN, "plan", "edit");
        hidden["agent_access"] = json!("none");
        let shared = [share(ACME, "acme", "comment"), hidden];
        fake.list_shared(&[("team", "editor", false)], &shared);
        fake.manager.refresh().await.unwrap();
        assert_eq!(
            fake.manager.for_agents(),
            [
                // The listing's spaces let agents only read.
                AgentRoot {
                    side: Side::Space("team".to_owned()),
                    writable: false
                },
                AgentRoot {
                    side: Side::Shared("acme".to_owned()),
                    writable: false
                },
            ],
        );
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
            repos: Vec::new(),
        };
        assert!(space("owner", false).writable());
        assert!(space("editor", false).writable());
        assert!(!space("viewer", false).writable());
        assert!(!space("owner", true).writable());
        assert!(!space("editor", true).writable());
        assert!(!space("viewer", true).writable());
    }
}
