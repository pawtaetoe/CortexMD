use std::sync::Arc;

use cortex_mcp::{HostFuture, Side, SidesFuture, VaultHost, VaultTask, VaultUnavailable};
use vault_core::VaultQueue;

use crate::sides::{Side as AppSide, SpaceRoots};
use crate::spaces::Space;

// Told the paths an agent's tool call wrote, moved or deleted, as the webview names them.
pub type Changed = Arc<dyn Fn(Vec<String>) + Send + Sync>;

// The spaces as last listed, for their roles and agent access.
pub type Listed = Arc<dyn Fn() -> Vec<Space> + Send + Sync>;

// Local's paths while the Server side is open, which then takes the unprefixed ones as on
// the server's own endpoint (docs/02 §6, Sides Served).
const LOCAL_PREFIX: &str = "@local/";
// What members' agents may do in a space (docs/06 §4).
const AGENTS_WRITE: &str = "read_write";
const AGENTS_NONE: &str = "none";

const LOCAL: u8 = 0;
const SERVER: u8 = 1;
// Spaces take the keys after these, in slug order.
const FIRST_SPACE: u8 = 2;

// The agent tools' way to the vaults: the app's own vault threads, so agent and UI writes
// share one serialized VaultWriter per side, and calls follow a vault switch (docs/02 §6).
// Each open space is served under `@<slug>/` from its local copy unless its agent access is
// `none` (docs/06 §4, Desktop Loopback Endpoint).
pub struct AppVaultHost {
    local: VaultQueue,
    server: VaultQueue,
    spaces: Arc<SpaceRoots>,
    listed: Listed,
    changed: Changed,
}

impl AppVaultHost {
    pub fn new(
        (local, server): (VaultQueue, VaultQueue),
        (spaces, listed): (Arc<SpaceRoots>, Listed),
        changed: Changed,
    ) -> Self {
        Self {
            local,
            server,
            spaces,
            listed,
            changed,
        }
    }

    // The open spaces agents may reach, by slug, with whether they may write there: not as a
    // viewer, nor in an archived space, nor where agents may only read.
    fn served_spaces(&self) -> Vec<(String, bool)> {
        let open = self.spaces.all();
        (self.listed)()
            .into_iter()
            .filter(|space| space.agents != AGENTS_NONE)
            // `@local/` names the Local side, so a space of that name can't be told apart.
            .filter(|space| format!("@{}/", space.slug) != LOCAL_PREFIX)
            .filter(|space| open.iter().any(|(slug, _)| *slug == space.slug))
            .map(|space| {
                let writable = space.writable() && space.agents == AGENTS_WRITE;
                (space.slug, writable)
            })
            .collect()
    }
}

impl VaultHost for AppVaultHost {
    // Server first while open, so writes no path addresses go where they sync.
    fn sides(&self) -> SidesFuture<'_> {
        Box::pin(async move {
            let local = |prefix: &str| Side {
                prefix: prefix.to_owned(),
                key: LOCAL,
                writable: true,
            };
            let mut sides = if self.server.run(|_| ()).await.is_ok() {
                let server = Side {
                    prefix: String::new(),
                    key: SERVER,
                    writable: true,
                };
                vec![server, local(LOCAL_PREFIX)]
            } else {
                vec![local("")]
            };
            let spaces = self.served_spaces().into_iter().enumerate();
            sides.extend(spaces.map(|(index, (slug, writable))| Side {
                prefix: format!("@{slug}/"),
                key: u8::try_from(index).map_or(u8::MAX, |index| FIRST_SPACE.saturating_add(index)),
                writable,
            }));
            sides
        })
    }

    // A space is found again by prefix, so one closed or closed to agents since never runs.
    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            let space = match side.key {
                LOCAL | SERVER => None,
                _ => {
                    let slug = side
                        .prefix
                        .strip_prefix('@')
                        .and_then(|prefix| prefix.strip_suffix('/'))
                        .ok_or(VaultUnavailable)?;
                    let served = self.served_spaces().iter().any(|(open, _)| open == slug);
                    let root = self.spaces.get(slug).filter(|_| served);
                    Some((slug.to_owned(), root.ok_or(VaultUnavailable)?))
                }
            };
            let (queue, app_side) = match (&space, side.key) {
                (Some((slug, root)), _) => (root.service.queue(), AppSide::Space(slug.clone())),
                (None, SERVER) => (self.server.clone(), AppSide::Server),
                (None, _) => (self.local.clone(), AppSide::Local),
            };
            let ((), written) = queue
                .run(move |vault| vault.tracking_commits(task))
                .await
                .map_err(|_| VaultUnavailable)?;
            // The window hears of agent edits as of another app's, so open notes refresh.
            if !written.is_empty() {
                let named = written.iter().map(|path| app_side.qualify(path)).collect();
                (self.changed)(named);
            }
            Ok(())
        })
    }
}
