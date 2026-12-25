// The vaults this server hosts, each opened through `vault-core` on its own thread
// (docs/02 §1), with its watcher, change events and Git worker.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc};
use vault_core::{Actor, ActorKind, Committed, Vault, VaultError, VaultGone, VaultService};

use crate::config::DataDir;
use crate::db::users::UserRow;
use crate::domain::directory::{Directory, DirectoryError, DirectoryResult};
use crate::domain::events::{EventBus, ServerEvent};
use crate::domain::git::Git;
use crate::domain::git_worker::{GitWorker, NOTICE_QUEUE, WorkerContext, WorkerSettings};
use crate::domain::watcher::VaultWatcher;

// Notes taken into history per turn on the vault thread at startup, so requests wait at
// most a moment in between.
const ADOPT_CHUNK: usize = 25;

// Makes the vault folder for a new user and opens it once through `vault-core`, which
// sets up `.cortex/`. A folder it made is removed again if that fails.
pub fn create_vault(data: &DataDir, vault_id: &str) -> Result<(), VaultError> {
    let root = data.vault_root(vault_id);
    fs::create_dir_all(&root)?;
    Vault::open(&root, &data.index_cache(vault_id))
        .map(drop)
        .inspect_err(|_| {
            let _ = fs::remove_dir_all(&root);
        })
}

// Removes a purged space's folder (its Git repository with it) and index cache.
fn remove_vault_files(data: &DataDir, vault_id: &str) {
    for path in [data.vault_root(vault_id), data.index_cache(vault_id)] {
        let removed = match path.is_dir() {
            true => fs::remove_dir_all(&path),
            false => fs::remove_file(&path),
        };
        match removed {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%vault_id, %error, "Couldn't remove a deleted space's files")
            }
        }
    }
    tracing::info!(%vault_id, "Deleted space purged after 30 days");
}

// Where a vault's commits and outside edits go: `/api/v1/events` and its Git worker.
#[derive(Clone)]
pub struct ChangeSink {
    vault_id: String,
    events: EventBus,
    notices: mpsc::Sender<Committed>,
}

impl ChangeSink {
    // Called on the vault thread, so it never waits.
    pub fn committed(&self, committed: &Committed) {
        self.events.publish(ServerEvent::Change {
            vault_id: self.vault_id.clone(),
            paths: committed.paths.clone(),
        });
        if self.notices.try_send(committed.clone()).is_err() {
            tracing::warn!(vault_id = %self.vault_id, "Git worker is behind; a change will be committed as the owner's");
        }
    }

    pub fn outside_change(&self, paths: Vec<String>, owner: &str) {
        self.committed(&Committed {
            paths,
            actor: Actor::new(owner, ActorKind::Outside),
        });
    }
}

// A hosted vault, as routes and `/mcp` reach it.
pub struct HostedVault {
    pub vault_id: String,
    pub root: PathBuf,
    pub owner: UserRow,
    pub service: Arc<VaultService>,
    guest_turn: Arc<Semaphore>,
}

impl HostedVault {
    // `service.run` for a guest's work: one at a time, so however much guests send, others
    // wait for one piece of it at most.
    pub async fn run_for_guest<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Vault) -> T + Send + 'static,
    ) -> Result<T, VaultGone> {
        let turn = Arc::clone(&self.guest_turn).acquire_owned().await;
        let turn = turn.map_err(|_| VaultGone)?;
        self.service
            .run(move |vault| {
                let _turn = turn;
                work(vault)
            })
            .await
    }
}

// Background parts, stopped once on shutdown.
#[derive(Default)]
struct Running {
    watchers: Vec<VaultWatcher>,
    workers: Vec<GitWorker>,
}

pub struct VaultHost {
    shared: Shared,
    // Opened at the start; fixed after it, so `get` can lend them.
    started: HashMap<String, Arc<HostedVault>>,
    // Opened since, for users added while serving.
    added: RwLock<HashMap<String, Arc<HostedVault>>>,
    // Held while a vault opens after the start, so two requests never open it twice.
    opening: tokio::sync::Mutex<()>,
    running: Mutex<Running>,
}

impl VaultHost {
    // Opens every user's vault. A vault that won't open is logged and left out, so the
    // others are still served.
    pub async fn start(
        data: &DataDir,
        directory: Arc<Directory>,
        events: EventBus,
        git: Arc<Git>,
        settings: WorkerSettings,
    ) -> DirectoryResult<Self> {
        let users = {
            let directory = Arc::clone(&directory);
            tokio::task::spawn_blocking(move || directory.users())
                .await
                .map_err(std::io::Error::other)??
        };
        let mut host = Self {
            shared: Shared {
                data: data.clone(),
                directory,
                events,
                git,
                settings,
            },
            started: HashMap::new(),
            added: RwLock::new(HashMap::new()),
            opening: tokio::sync::Mutex::new(()),
            running: Mutex::new(Running::default()),
        };
        let mut opened: Vec<(UserRow, String)> = users
            .into_iter()
            .filter_map(|owner| {
                let vault_id = owner.vault()?.to_owned();
                Some((owner, vault_id))
            })
            .collect();
        opened.extend(host.live_spaces().await?);
        let mut started = HashMap::new();
        for (owner, vault_id) in opened {
            if let Some(vault) = host.open_logged(owner, vault_id.clone()).await {
                started.insert(vault_id, vault);
            }
        }
        host.started = started;
        Ok(host)
    }

    // Each live space with its owner, after forgetting spaces deleted over 30 days ago and
    // removing their folders.
    async fn live_spaces(&self) -> DirectoryResult<Vec<(UserRow, String)>> {
        let directory = Arc::clone(&self.shared.directory);
        let data = self.shared.data.clone();
        tokio::task::spawn_blocking(move || {
            for space in directory.purge_deleted_spaces()? {
                remove_vault_files(&data, &space.vault_id);
            }
            directory
                .space_summaries()?
                .into_iter()
                .filter(|summary| summary.space.deleted_at.is_none())
                .map(|summary| {
                    let vault_id = summary.space.vault_id;
                    Ok((directory.vault_owner(&vault_id)?, vault_id))
                })
                .collect()
        })
        .await
        .map_err(std::io::Error::other)?
    }

    async fn open_logged(&self, owner: UserRow, vault_id: String) -> Option<Arc<HostedVault>> {
        match self.open(owner, vault_id.clone()).await {
            Ok(vault) => {
                tracing::info!(%vault_id, "Vault open");
                Some(vault)
            }
            Err(error) => {
                tracing::error!(%vault_id, %error, "Vault didn't open");
                None
            }
        }
    }

    async fn open(&self, owner: UserRow, vault_id: String) -> Result<Arc<HostedVault>, VaultError> {
        let shared = &self.shared;
        let root = shared.data.vault_root(&vault_id);
        let index_cache = shared.data.index_cache(&vault_id);
        let (notices, queue) = mpsc::channel(NOTICE_QUEUE);
        let sink = ChangeSink {
            vault_id: vault_id.clone(),
            events: shared.events.clone(),
            notices,
        };
        let listener = sink.clone();
        let human = Actor::new(&owner.name, ActorKind::Human);
        let vault = tokio::task::spawn_blocking(move || -> Result<Vault, VaultError> {
            let mut vault = Vault::open(&root, &index_cache)?;
            // Every hosted vault is a sync server (docs/02 §4).
            vault.serve_sync()?;
            vault.set_commit_listener(Box::new(move |committed| listener.committed(committed)));
            // As on the desktop (docs/03 §2): a failure leaves the vault open as it is.
            match vault.rename_non_portable(&human) {
                Ok(skipped) => {
                    for (path, error) in skipped {
                        tracing::warn!(path, %error, "Left a page as it was while renaming for every device");
                    }
                }
                Err(error) => tracing::error!(%error, "Couldn't finish renaming pages for every device"),
            }
            Ok(vault)
        })
        .await
        .map_err(std::io::Error::other)??;
        let root = vault.root().to_path_buf();
        let service = Arc::new(VaultService::start(Some(vault))?);
        adopt_since_last_start(&service, &owner.name).await;
        let watcher = VaultWatcher::start(
            &root,
            owner.name.clone(),
            Arc::clone(&service),
            sink,
            Handle::current(),
        )
        .inspect_err(|error| tracing::warn!(%vault_id, %error, "Not watching for outside edits"))
        .ok();
        let worker = GitWorker::start(
            WorkerContext {
                vault_id: vault_id.clone(),
                root: root.clone(),
                owner: owner.clone(),
                service: Arc::clone(&service),
                git: Arc::clone(&shared.git),
                directory: Arc::clone(&shared.directory),
                events: shared.events.clone(),
                settings: shared.settings,
            },
            queue,
        );
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.watchers.extend(watcher);
        running.workers.push(worker);
        drop(running);
        Ok(Arc::new(HostedVault {
            vault_id,
            root,
            owner,
            service,
            guest_turn: Arc::new(Semaphore::new(1)),
        }))
    }

    // Makes a new user's vault folder; it opens on first use. Blocking.
    pub fn create_vault(&self, vault_id: &str) -> Result<(), VaultError> {
        create_vault(&self.shared.data, vault_id)
    }

    // A vault opened at the start; routes use `get_or_open`, which also finds later ones.
    pub fn get(&self, vault_id: &str) -> Option<&HostedVault> {
        self.started.get(vault_id).map(Arc::as_ref)
    }

    fn opened(&self, vault_id: &str) -> Option<Arc<HostedVault>> {
        if let Some(vault) = self.started.get(vault_id) {
            return Some(Arc::clone(vault));
        }
        let added = self.added.read().unwrap_or_else(PoisonError::into_inner);
        added.get(vault_id).cloned()
    }

    // `vault_id`, opened now if its owner was added since the start (by the admin's People
    // routes or the CLI). `None` for a vault no user owns or one that won't open.
    pub async fn get_or_open(&self, vault_id: &str) -> Option<Arc<HostedVault>> {
        if let Some(vault) = self.opened(vault_id) {
            return Some(vault);
        }
        let _opening = self.opening.lock().await;
        if let Some(vault) = self.opened(vault_id) {
            return Some(vault);
        }
        let directory = Arc::clone(&self.shared.directory);
        let id = vault_id.to_owned();
        let owner = match tokio::task::spawn_blocking(move || directory.vault_owner(&id)).await {
            Ok(Ok(owner)) => owner,
            Ok(Err(DirectoryError::UnknownVault(_))) => return None,
            Ok(Err(error)) => {
                tracing::error!(%vault_id, %error, "Couldn't find a vault's owner");
                return None;
            }
            Err(error) => {
                tracing::error!(%vault_id, %error, "Vault owner lookup stopped");
                return None;
            }
        };
        let vault = self.open_logged(owner, vault_id.to_owned()).await?;
        self.added
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(vault_id.to_owned(), Arc::clone(&vault));
        Some(vault)
    }

    // Stops watching, then lets each Git worker commit what is pending.
    pub async fn shutdown(&self) {
        let running =
            std::mem::take(&mut *self.running.lock().unwrap_or_else(PoisonError::into_inner));
        drop(running.watchers);
        for worker in running.workers {
            worker.stop().await;
        }
    }
}

// What every hosted vault shares.
struct Shared {
    data: DataDir,
    directory: Arc<Directory>,
    events: EventBus,
    git: Arc<Git>,
    settings: WorkerSettings,
}

// Takes into history what changed while the server was down, a chunk at a time.
async fn adopt_since_last_start(service: &VaultService, owner: &str) {
    let pending = match service.run(|vault| vault.unadopted()).await {
        Ok(Ok(paths)) => paths,
        Ok(Err(error)) => {
            tracing::error!(%error, "Couldn't check for outside changes");
            return;
        }
        Err(_) => return,
    };
    for chunk in pending.chunks(ADOPT_CHUNK) {
        let chunk = chunk.to_vec();
        let user = owner.to_owned();
        match service
            .run(move |vault| vault.adopt_external(&chunk, &user))
            .await
        {
            Ok(Ok(failed)) => {
                for (path, error) in failed {
                    tracing::warn!(path = path.as_str(), %error, "Couldn't keep an outside change in history");
                }
            }
            Ok(Err(error)) => tracing::error!(%error, "Couldn't keep outside changes in history"),
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn others_wait_for_one_piece_of_guest_work_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), &dir.path().join("index")).unwrap();
        let hosted = Arc::new(HostedVault {
            vault_id: "v-1".to_owned(),
            root: dir.path().to_owned(),
            owner: UserRow {
                id: 1,
                name: "alice".to_owned(),
                display_name: "Alice".to_owned(),
                email: "alice@example.com".to_owned(),
                vault_id: "v-1".to_owned(),
                admin: false,
                guest: false,
                created_at: 0,
            },
            service: Arc::new(VaultService::start(Some(vault)).unwrap()),
            guest_turn: Arc::new(Semaphore::new(1)),
        });
        let done = Arc::new(Mutex::new(0));
        let guests: Vec<_> = (0..5)
            .map(|_| {
                let (hosted, done) = (Arc::clone(&hosted), Arc::clone(&done));
                tokio::spawn(async move {
                    let work = move |_: &mut Vault| {
                        thread::sleep(Duration::from_millis(50));
                        *done.lock().unwrap() += 1;
                    };
                    hosted.run_for_guest(work).await.unwrap();
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let before = Arc::clone(&done);
        let work = move |_: &mut Vault| *before.lock().unwrap();
        assert!(hosted.service.run(work).await.unwrap() <= 1);
        // One whose caller leaves while it waits never runs.
        guests[4].abort();
        for guest in guests {
            let _ = guest.await;
        }
        assert_eq!(*done.lock().unwrap(), 4);
    }
}
