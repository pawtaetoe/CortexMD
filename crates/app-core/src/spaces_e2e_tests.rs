// A space end to end (docs/06 §2, §6, §7): two devices, the owner's and a viewer's, each with
// its own app data, against a real cortex-server on a local port.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::runtime::Handle;
use vault_core::{Vault, VaultService};

use crate::agent_token::tests::MemoryStore;
use crate::lock;
use crate::orphans::Orphans;
use crate::server_copies::{root_folder, user_folder};
use crate::server_link::tests::{Running, serve};
use crate::server_link::{ServerLink, Session};
use crate::sides::{Side, SyncedRoot, SyncedRoots};
use crate::space_moves::create_space;
use crate::spaces::{SpaceEvent, SpaceManager, SpaceSetup};
use crate::sync_runner::RunOutcome;
use crate::sync_runner::tests::{put, text};

// One member's device: its sign-in, personal vault (for orphans) and spaces.
pub(crate) struct Device {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) link: Arc<ServerLink>,
    pub(crate) personal: VaultService,
    pub(crate) roots: Arc<SyncedRoots>,
    pub(crate) manager: Arc<SpaceManager>,
    pub(crate) heard: Arc<Mutex<Vec<SpaceEvent>>>,
}

pub(crate) async fn device(server: &Running, user: &str, name: &str) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let link = Arc::new(ServerLink::new(
        dir.path().to_path_buf(),
        Arc::new(MemoryStore::new(true)),
    ));
    let credentials = server.login(user).await;
    link.connect(&server.url, &credentials, name).await.unwrap();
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
        device_id: format!("{user}-{name}"),
        runtime: Handle::current(),
        notify: Arc::new(move |event| lock(&into).push(event)),
    });
    Device {
        dir,
        link,
        personal,
        roots,
        manager,
        heard,
    }
}

impl Device {
    pub(crate) async fn session(&self) -> Session {
        self.link.session().await.unwrap().unwrap()
    }

    fn team(&self) -> Arc<SyncedRoot> {
        self.roots.get(&team()).unwrap()
    }

    async fn sync(&self) -> RunOutcome {
        self.manager.syncer(&team()).unwrap().sync_and_wait().await
    }

    async fn root(&self) -> PathBuf {
        let team = self.team();
        team.service
            .run(|vault| vault.root().to_path_buf())
            .await
            .unwrap()
    }

    // Writes `text` at `at` in the space's folder as another app would, then has the vault
    // look.
    async fn edit_outside(&self, at: &str, text: &str) {
        std::fs::write(self.root().await.join(at), text).unwrap();
        let team = self.team();
        team.service
            .run(|vault| vault.rescan().map(drop))
            .await
            .unwrap()
            .unwrap();
    }

    fn removed(&self) -> Vec<(String, usize)> {
        let heard = lock(&self.heard);
        let removed = heard.iter().filter_map(|event| match event {
            SpaceEvent::Removed { side, kept, .. } => Some((side.to_string(), *kept)),
            _ => None,
        });
        removed.collect()
    }
}

fn team() -> Side {
    Side::Space("team".to_owned())
}

// The server's own copy of `at` in the space.
async fn on_server(server: &Running, at: &str) -> Option<String> {
    let space = server.vaults.get_or_open("s-team").await.unwrap();
    text(&space.service, at).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_space_is_shared_read_only_with_a_viewer_then_left_and_archived() {
    let server = serve().await;
    let bob_name = server.add_user("Bob", "bob@example.com");
    let alice = device(&server, "alice", "laptop").await;
    let bob = device(&server, &bob_name, "phone").await;
    let api = alice.link.api();
    let session = alice.session().await;

    // Alice makes the space and adds Bob as a viewer.
    let created = create_space(api, &session, "Team").await.unwrap();
    assert_eq!(created.slug, "team");
    let member = json!({ "user": bob_name, "role": "viewer" });
    let added: Value = api
        .post(&session, "/api/v1/vaults/s-team/members", &member)
        .await
        .unwrap();
    assert_eq!(added["member"]["role"], "viewer");

    // Her copy syncs content into the space.
    alice.manager.refresh().await.unwrap();
    assert!(alice.team().writable());
    put(&alice.team().service, "plan.md", "Plan\n").await;
    assert_eq!(alice.sync().await, RunOutcome::Synced { settled: true });
    assert_eq!(
        on_server(&server, "plan.md").await.as_deref(),
        Some("Plan\n")
    );

    // Bob's space root receives it, read-only.
    bob.manager.refresh().await.unwrap();
    let listed = bob.manager.space("team").unwrap();
    assert_eq!((listed.role.as_str(), listed.members), ("viewer", 2));
    assert!(!bob.team().writable());
    bob.sync().await;
    assert_eq!(
        text(&bob.team().service, "plan.md").await.as_deref(),
        Some("Plan\n")
    );

    // His push is refused: the server's copy is put back, his edit kept in orphaned/.
    bob.edit_outside("plan.md", "Bob's edit\n").await;
    bob.sync().await;
    assert_eq!(
        text(&bob.team().service, "plan.md").await.as_deref(),
        Some("Plan\n")
    );
    let kept = text(&bob.personal, "orphaned/team/plan.md").await;
    assert_eq!(kept.as_deref(), Some("Bob's edit\n"));
    assert_eq!(
        on_server(&server, "plan.md").await.as_deref(),
        Some("Plan\n")
    );

    // Removed, his copy goes, keeping only what never synced.
    put(&bob.team().service, "draft.md", "Never synced\n").await;
    let route = format!("/api/v1/vaults/s-team/members/{bob_name}");
    api.delete(&session, &route).await.unwrap();
    bob.manager.refresh().await.unwrap();
    assert!(bob.roots.get(&team()).is_none());
    assert!(bob.manager.list().is_empty());
    assert!(!root_folder(bob.dir.path(), "s-team").exists());
    assert_eq!(bob.removed(), [("space:team".to_owned(), 1)]);
    let kept = text(&bob.personal, "orphaned/team/draft.md").await;
    assert_eq!(kept.as_deref(), Some("Never synced\n"));

    // Archived, the space is read-only to its owner too, and the server keeps its copy.
    api.post_done(&session, "/api/v1/vaults/s-team/archive")
        .await
        .unwrap();
    alice.manager.refresh().await.unwrap();
    assert!(alice.manager.space("team").unwrap().archived);
    assert!(!alice.team().writable());
    alice.edit_outside("plan.md", "Alice's late edit\n").await;
    alice.sync().await;
    assert_eq!(
        on_server(&server, "plan.md").await.as_deref(),
        Some("Plan\n")
    );
    assert_eq!(
        text(&alice.team().service, "plan.md").await.as_deref(),
        Some("Plan\n")
    );
    let kept = text(&alice.personal, "orphaned/team/plan.md").await;
    assert_eq!(kept.as_deref(), Some("Alice's late edit\n"));

    alice.manager.stop();
    bob.manager.stop();
}
