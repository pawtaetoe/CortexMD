use std::sync::Arc;

use cortex_mcp::{HostFuture, Side, SidesFuture, VaultHost, VaultTask, VaultUnavailable};
use vault_core::VaultQueue;

use crate::sides::{Side as AppSide, SyncedRoots};
use crate::spaces::AgentRoot;

// Told the paths an agent's tool call wrote, moved or deleted, as the webview names them.
pub type Changed = Arc<dyn Fn(Vec<String>) + Send + Sync>;

// The spaces and share roots as last listed that agents may reach, with whether they may
// write there.
pub type Listed = Arc<dyn Fn() -> Vec<AgentRoot> + Send + Sync>;

// Local's paths while the Server side is open, which then takes the unprefixed ones as on
// the server's own endpoint (docs/02 §6, Sides Served).
const LOCAL_PREFIX: &str = "@local/";
// Pages shared with the user are served under this, each by its root slug (docs/02 §3).
const SHARED_PREFIX: &str = "@shared/";

const LOCAL: u8 = 0;
const SERVER: u8 = 1;
// Spaces and share roots take the keys after these, in the order listed.
const FIRST_ROOT: u8 = 2;

// The agent tools' way to the vaults: the app's own vault threads, so agent and UI writes
// share one serialized VaultWriter per side, and calls follow a vault switch (docs/02 §6).
// Each open space is served under `@<slug>/`, and each open share root under
// `@shared/<root-slug>/`, from its local copy unless its agent access is `none` (docs/06 §4,
// §10, Desktop Loopback Endpoint).
pub struct AppVaultHost {
    local: VaultQueue,
    server: VaultQueue,
    roots: Arc<SyncedRoots>,
    listed: Listed,
    changed: Changed,
}

// The prefix agents name a root by; None for a space whose prefix would name another side.
fn prefix(side: &AppSide) -> Option<String> {
    let prefix = match side {
        AppSide::Space(slug) => format!("@{slug}/"),
        AppSide::Shared(slug) => return Some(format!("{SHARED_PREFIX}{slug}/")),
        AppSide::Local | AppSide::Server => return None,
    };
    // `@local/` names the Local side and `@shared/` the share roots.
    (prefix != LOCAL_PREFIX && prefix != SHARED_PREFIX).then_some(prefix)
}

impl AppVaultHost {
    pub fn new(
        (local, server): (VaultQueue, VaultQueue),
        (roots, listed): (Arc<SyncedRoots>, Listed),
        changed: Changed,
    ) -> Self {
        Self {
            local,
            server,
            roots,
            listed,
            changed,
        }
    }

    // The open roots agents may reach, with their prefix and whether they may write there.
    fn served(&self) -> Vec<(AppSide, String, bool)> {
        (self.listed)()
            .into_iter()
            .filter(|root| self.roots.get(&root.side).is_some())
            .filter_map(|root| Some((prefix(&root.side)?, root)))
            .map(|(prefix, root)| (root.side, prefix, root.writable))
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
            let roots = self.served().into_iter().enumerate();
            sides.extend(roots.map(|(index, (_, prefix, writable))| Side {
                prefix,
                key: u8::try_from(index).map_or(u8::MAX, |index| FIRST_ROOT.saturating_add(index)),
                writable,
            }));
            sides
        })
    }

    // A root is found again by prefix, so one closed or closed to agents since never runs.
    // One made read-only since the call's `sides()` never runs either: the call may write.
    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            let (queue, app_side) = match side.key {
                SERVER => (self.server.clone(), AppSide::Server),
                LOCAL => (self.local.clone(), AppSide::Local),
                _ => {
                    let (app_side, _, writable) = self
                        .served()
                        .into_iter()
                        .find(|(_, prefix, _)| *prefix == side.prefix)
                        .ok_or(VaultUnavailable)?;
                    if side.writable && !writable {
                        return Err(VaultUnavailable);
                    }
                    let root = self.roots.get(&app_side).ok_or(VaultUnavailable)?;
                    (root.service.queue(), app_side)
                }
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::sides::tests::{opened, space};

    // A host over one open space `team`, listed as writable while `writable` holds true.
    fn host(dir: &tempfile::TempDir, writable: Arc<Mutex<bool>>) -> AppVaultHost {
        let roots = Arc::new(SyncedRoots::default());
        let team = AppSide::Space("team".to_owned());
        roots.insert(team.clone(), space(opened(dir, "team"), true));
        let listed: Listed = Arc::new(move || {
            let writable = *writable.lock().unwrap();
            vec![AgentRoot {
                side: team.clone(),
                writable,
            }]
        });
        let (local, server) = (opened(dir, "local"), opened(dir, "server"));
        AppVaultHost::new(
            (local.queue(), server.queue()),
            (roots, listed),
            Arc::new(|_| ()),
        )
    }

    async fn team_side(host: &AppVaultHost) -> Side {
        let sides = host.sides().await;
        sides
            .into_iter()
            .find(|side| side.prefix == "@team/")
            .unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_made_read_only_after_sides_were_listed_refuses_the_call() {
        let dir = tempfile::tempdir().unwrap();
        let writable = Arc::new(Mutex::new(true));
        let host = host(&dir, Arc::clone(&writable));
        let side = team_side(&host).await;
        assert!(side.writable);

        *writable.lock().unwrap() = false;
        let ran = host.run(side, Box::new(|_| ())).await;
        assert!(ran.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_still_writable_or_listed_read_only_runs_the_call() {
        let dir = tempfile::tempdir().unwrap();
        let writable = Arc::new(Mutex::new(true));
        let host = host(&dir, Arc::clone(&writable));
        let side = team_side(&host).await;
        assert!(host.run(side, Box::new(|_| ())).await.is_ok());

        *writable.lock().unwrap() = false;
        let side = team_side(&host).await;
        assert!(!side.writable);
        assert!(host.run(side, Box::new(|_| ())).await.is_ok());
    }
}
