// The vaults this server hosts, each opened through `vault-core` on its own thread
// (docs/02 §1), with its watcher, change events and Git worker.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::mpsc;
use vault_core::{Actor, ActorKind, Committed, Vault, VaultError, VaultService};

use crate::config::DataDir;
use crate::db::users::UserRow;
use crate::domain::directory::{Directory, DirectoryResult};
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
}

// Background parts, stopped once on shutdown.
#[derive(Default)]
struct Running {
    watchers: Vec<VaultWatcher>,
    workers: Vec<GitWorker>,
}

pub struct VaultHost {
    vaults: HashMap<String, HostedVault>,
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
            vaults: HashMap::new(),
            running: Mutex::new(Running::default()),
        };
        for owner in users {
            let vault_id = owner.vault_id.clone();
            let shared = Shared {
                data,
                directory: &directory,
                events: &events,
                git: &git,
                settings,
            };
            match host.open(shared, owner).await {
                Ok(()) => tracing::info!(%vault_id, "Vault open"),
                Err(error) => tracing::error!(%vault_id, %error, "Vault didn't open"),
            }
        }
        Ok(host)
    }

    async fn open(&mut self, shared: Shared<'_>, owner: UserRow) -> Result<(), VaultError> {
        let vault_id = owner.vault_id.clone();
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
                git: Arc::clone(shared.git),
                directory: Arc::clone(shared.directory),
                events: shared.events.clone(),
                settings: shared.settings,
            },
            queue,
        );
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.watchers.extend(watcher);
        running.workers.push(worker);
        drop(running);
        self.vaults.insert(
            vault_id.clone(),
            HostedVault {
                vault_id,
                root,
                owner,
                service,
            },
        );
        Ok(())
    }

    pub fn get(&self, vault_id: &str) -> Option<&HostedVault> {
        self.vaults.get(vault_id)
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

// What every vault opened at startup shares.
#[derive(Clone, Copy)]
struct Shared<'a> {
    data: &'a DataDir,
    directory: &'a Arc<Directory>,
    events: &'a EventBus,
    git: &'a Arc<Git>,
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
