// The Local and Server sides (docs/02 §4): each its own vault on its own thread, with its
// own writer, index, history and Bin. The webview names a Server page by its path with
// `server:` in front, and a Local page by its plain path, so with no server everything reads
// as before. `:` is never in a vault path, so the prefix can't be taken for a folder.

use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use vault_core::{Actor, Moved, RevHash, Vault, VaultError, VaultGone, VaultPath, VaultService};

pub const SERVER_PREFIX: &str = "server:";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    #[default]
    Local,
    Server,
}

impl Side {
    // The side a webview path names, and the vault path on it.
    pub fn of(path: &str) -> (Side, &str) {
        match path.strip_prefix(SERVER_PREFIX) {
            Some(rest) => (Side::Server, rest),
            None => (Side::Local, path),
        }
    }

    // `path` on this side as the webview names it.
    pub fn qualify(self, path: &str) -> String {
        match self {
            Side::Local => path.to_owned(),
            Side::Server => format!("{SERVER_PREFIX}{path}"),
        }
    }
}

pub struct Sides {
    pub local: VaultService,
    // Empty until a server is paired, and again once it is turned off.
    pub server: VaultService,
    // Held while a page moves across, so two moves never wait on each other's threads.
    across: tokio::sync::Mutex<()>,
}

impl Sides {
    pub fn new(local: VaultService, server: VaultService) -> Self {
        Self {
            local,
            server,
            across: tokio::sync::Mutex::new(()),
        }
    }

    pub fn get(&self, side: Side) -> &VaultService {
        match side {
            Side::Local => &self.local,
            Side::Server => &self.server,
        }
    }

    // Whether the Server side's vault is open.
    pub async fn server_open(&self) -> bool {
        self.server
            .with_slot(|open| open.is_some())
            .await
            .unwrap_or(false)
    }

    // Where pages made without a place go (captures, Today, New from template): the Server
    // side while it is open, where they sync, else Local.
    pub async fn creating_side(&self) -> Side {
        if self.server_open().await {
            Side::Server
        } else {
            Side::Local
        }
    }

    // Moves the page at `path` on `from`, still at `expected`, into the other side inside
    // `parent` (None: its top level), with `Vault::move_across`. The other side's vault is
    // lent to `from`'s thread for the move, its own queue waiting meanwhile.
    pub async fn move_across(
        &self,
        from: Side,
        path: VaultPath,
        expected: RevHash,
        parent: Option<VaultPath>,
        actor: Actor,
    ) -> Result<Result<Vec<Moved>, VaultError>, VaultGone> {
        let _across = self.across.lock().await;
        let (source, target) = match from {
            Side::Local => (&self.local, &self.server),
            Side::Server => (&self.server, &self.local),
        };
        let (lend, lent) = mpsc::channel::<Option<Vault>>();
        let (give_back, returned) = mpsc::channel::<Vault>();
        let lending = target.with_slot(move |slot| match lend.send(slot.take()) {
            // The source's thread stopped before taking it: it stays here.
            Err(mpsc::SendError(vault)) => *slot = vault,
            Ok(()) => *slot = returned.recv().ok(),
        });
        let moving = source.with_slot(move |open| {
            let mut target = lent.recv().ok().flatten();
            let moved = match (open.as_mut(), target.as_mut()) {
                (Some(source), Some(target)) => {
                    Some(source.move_across(&path, &expected, target, parent.as_ref(), &actor))
                }
                _ => None,
            };
            if let Some(target) = target {
                let _ = give_back.send(target);
            }
            moved
        });
        let (lent, moved) = tokio::join!(lending, moving);
        lent?;
        moved?.ok_or(VaultGone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault_core::ActorKind;

    #[test]
    fn a_path_names_its_side() {
        assert_eq!(Side::of("plan.md"), (Side::Local, "plan.md"));
        assert_eq!(Side::of("server:a/b.md"), (Side::Server, "a/b.md"));
        assert_eq!(Side::Server.qualify("a/b.md"), "server:a/b.md");
        assert_eq!(Side::Local.qualify("a/b.md"), "a/b.md");
        // No vault path holds a colon, so no Local page can look like a Server one.
        assert!(VaultPath::parse("server:a.md").is_err());
    }

    fn opened(dir: &tempfile::TempDir, name: &str) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    fn me() -> Actor {
        Actor::new("local", ActorKind::Human)
    }

    async fn put(service: &VaultService, path: &str) -> RevHash {
        let path = VaultPath::parse(path).unwrap();
        service
            .run(move |vault| vault.save(&path, b"Text\n", None, &me()))
            .await
            .unwrap()
            .unwrap()
    }

    async fn listed(service: &VaultService) -> Vec<String> {
        let notes = service.run(|vault| vault.notes()).await.unwrap().unwrap();
        notes.into_iter().map(|note| note.path).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_side_answers_for_its_own_vault() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap());
        assert!(!sides.server_open().await);
        put(sides.get(Side::Local), "plan.md").await;
        assert!(sides.get(Side::Server).run(|_| ()).await.is_err());

        let sides = Sides::new(opened(&dir, "local2"), opened(&dir, "server"));
        assert!(sides.server_open().await);
        put(sides.get(Side::Server), "trip.md").await;
        assert!(listed(sides.get(Side::Local)).await.is_empty());
        assert_eq!(listed(sides.get(Side::Server)).await, ["trip.md"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_moves_across_and_both_sides_stay_open() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server"));
        let rev = put(&sides.local, "plan.md").await;
        let path = VaultPath::parse("plan.md").unwrap();
        let moves = sides
            .move_across(Side::Local, path, rev, None, me())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moves[0].to.as_str(), "plan.md");
        assert!(listed(&sides.local).await.is_empty());
        assert_eq!(listed(&sides.server).await, ["plan.md"]);
        // And back, the lent vault in place again on each thread.
        let rev = sides
            .server
            .run(|vault| vault.read(&VaultPath::parse("plan.md").unwrap()))
            .await
            .unwrap()
            .unwrap()
            .1;
        let path = VaultPath::parse("plan.md").unwrap();
        sides
            .move_across(Side::Server, path, rev, None, me())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(listed(&sides.local).await, ["plan.md"]);
        assert!(listed(&sides.server).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_server_vault_nothing_moves() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap());
        let rev = put(&sides.local, "plan.md").await;
        let path = VaultPath::parse("plan.md").unwrap();
        let moved = sides.move_across(Side::Local, path, rev, None, me()).await;
        assert!(moved.is_err());
        assert_eq!(listed(&sides.local).await, ["plan.md"]);
    }
}
