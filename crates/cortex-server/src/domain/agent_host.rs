// What an agent token reaches through `/mcp` (docs/06 §4, §10): its user's personal vault
// with paths as they are, each of their spaces whose agent access isn't `none` under
// `@<slug>/`, and each page shared with them under `@shared/<slug>/`, seen as the user sees
// it. A space agents may only read, one the user only views, and a shared page below Can
// edit are served read-only. Access is read afresh on every call, so a membership or share
// change applies at once.

use std::sync::Arc;

use cortex_mcp::{
    GuestLens, HostFuture, LensTask, Side, SidesFuture, VaultHost as McpVaultHost, VaultTask,
    VaultUnavailable,
};

use crate::db::users::UserRow;
use crate::domain::directory::{AgentAccess, Directory, VaultAccess};
use crate::domain::shares::{self, Level, SharedRoot};
use crate::domain::vault_host::VaultHost;

// Names the sides of pages shared with the user; a space by this slug would collide.
const SHARED_SLUG: &str = "shared";

pub struct AgentVaults {
    user: UserRow,
    directory: Arc<Directory>,
    vaults: Arc<VaultHost>,
}

// A vault the user's agents reach, by how it is served.
enum Served {
    Vault(VaultAccess),
    Root(Box<SharedRoot>),
}

impl Served {
    fn writable(&self) -> bool {
        match self {
            Self::Vault(access) => access.agents_write(),
            Self::Root(root) => root.level == Level::Edit,
        }
    }
}

impl AgentVaults {
    pub fn new(user: UserRow, directory: Arc<Directory>, vaults: Arc<VaultHost>) -> Self {
        Self {
            user,
            directory,
            vaults,
        }
    }

    // The user's vaults their agents may reach, each with the prefix that names it.
    async fn served(&self) -> Vec<(String, Served)> {
        let directory = Arc::clone(&self.directory);
        let user = self.user.clone();
        let vaults = match tokio::task::spawn_blocking(move || directory.vaults_of(&user)).await {
            Ok(Ok(vaults)) => vaults,
            Ok(Err(error)) => {
                tracing::error!(%error, "Couldn't read an agent's vaults");
                return Vec::new();
            }
            Err(error) => {
                tracing::error!(%error, "Agent vault lookup stopped");
                return Vec::new();
            }
        };
        let mut served: Vec<(String, Served)> = vaults
            .into_iter()
            .filter(|access| access.agent_access != AgentAccess::None)
            .filter(|access| access.slug.as_deref() != Some(SHARED_SLUG))
            .map(|access| (prefix(&access), Served::Vault(access)))
            .collect();
        match shares::roots_of(&self.directory, &self.vaults, &self.user).await {
            Ok(roots) => served.extend(roots.into_iter().map(|root| {
                let prefix = format!("@{SHARED_SLUG}/{}/", root.slug);
                (prefix, Served::Root(Box::new(root)))
            })),
            Err(error) => tracing::error!(%error, "Couldn't read the pages shared with an agent"),
        }
        served
    }

    // The vault serving `side` now, found again by prefix, so a side whose access has gone
    // since never runs.
    async fn find(&self, side: &Side) -> Result<Served, VaultUnavailable> {
        self.served()
            .await
            .into_iter()
            .find(|(prefix, _)| *prefix == side.prefix)
            .map(|(_, served)| served)
            .ok_or(VaultUnavailable)
    }
}

// `@<slug>/` for a space, nothing for the personal vault.
pub fn prefix(access: &VaultAccess) -> String {
    access
        .slug
        .as_ref()
        .map_or_else(String::new, |slug| format!("@{slug}/"))
}

impl McpVaultHost for AgentVaults {
    // The personal vault first, so a capture goes there.
    fn sides(&self) -> SidesFuture<'_> {
        Box::pin(async move {
            self.served()
                .await
                .into_iter()
                .enumerate()
                .map(|(key, (prefix, served))| Side {
                    prefix,
                    key: u8::try_from(key).unwrap_or(u8::MAX),
                    writable: served.writable(),
                })
                .collect()
        })
    }

    // Only the user's own vaults: a shared page is never handed over unprojected.
    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            match self.find(&side).await? {
                Served::Vault(access) => self.run_on(&access, task).await,
                Served::Root(_) => Err(VaultUnavailable),
            }
        })
    }

    // A shared page runs on its owner's vault thread, through the user's lens on it now.
    fn run_lensed(&self, side: Side, task: LensTask) -> HostFuture<'_> {
        Box::pin(async move {
            let root = match self.find(&side).await? {
                Served::Vault(access) => {
                    let task: VaultTask = Box::new(move |vault| task(vault, None));
                    return self.run_on(&access, task).await;
                }
                Served::Root(root) => root,
            };
            let hosted = self
                .vaults
                .get_or_open(&root.grant.vault_id)
                .await
                .ok_or(VaultUnavailable)?;
            let ran =
                shares::with_view(&self.directory, &hosted, root.grant, move |vault, view| {
                    let may_edit = |owner: &str| view.level_at(owner) == Level::Edit;
                    let may_comment = |owner: &str| view.level_at(owner) >= Level::Comment;
                    let lens = GuestLens {
                        projection: view.projection(),
                        may_edit: &may_edit,
                        may_comment: &may_comment,
                    };
                    task(vault, Some(&lens));
                })
                .await;
            match ran {
                Ok(Some(())) => Ok(()),
                Ok(None) => Err(VaultUnavailable),
                Err(error) => {
                    tracing::error!(%error, "Couldn't open a page shared with an agent");
                    Err(VaultUnavailable)
                }
            }
        })
    }
}

impl AgentVaults {
    async fn run_on(&self, access: &VaultAccess, task: VaultTask) -> Result<(), VaultUnavailable> {
        let vault = self
            .vaults
            .get_or_open(&access.vault_id)
            .await
            .ok_or(VaultUnavailable)?;
        vault
            .service
            .queue()
            .run(task)
            .await
            .map_err(|_| VaultUnavailable)
    }
}
