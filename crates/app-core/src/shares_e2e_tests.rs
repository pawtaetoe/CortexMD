// A page shared end to end (docs/06 §10): the owner's pages on a real cortex-server on a
// local port, shared with an existing user at Can comment and a new email at Can edit, each
// syncing the share root on their own device.

use std::sync::Arc;

use serde_json::{Value, json};
use vault_core::{Actor, ActorKind, HeldAnswer, VaultPath};

use crate::lock;
use crate::server_copies::root_folder;
use crate::server_link::tests::{Running, serve};
use crate::sides::{Side, SyncedRoot};
use crate::spaces::SpaceEvent;
use crate::spaces_e2e_tests::{Device, device};
use crate::sync_runner::UnsavedPage;
use crate::sync_runner::tests::{put, text};

const ACME: &str = "work/clients/acme.md";
const ACME_TEXT: &str =
    "# Acme\n\nPay: [[work/hr/salary|see pay]]\n\nNotes: [[work/clients/acme/notes]]\n";
const NOTES_TEXT: &str = "# Notes\n\nBack to [[work/clients/acme]].\n";
const SALARY_TEXT: &str = "# Salary\n\nSee [[work/clients/acme/notes]].\n";

fn acme() -> Side {
    Side::Shared("acme".to_owned())
}

pub(crate) fn owner() -> Actor {
    Actor::new("alice", ActorKind::Human)
}

// Alice's personal vault id on the server.
pub(crate) fn owner_vault(server: &Running) -> String {
    let alice = server.directory.user("alice").unwrap();
    alice.vault().unwrap().to_owned()
}

pub(crate) async fn on_owner<T: Send + 'static>(
    server: &Running,
    work: impl FnOnce(&mut vault_core::Vault) -> T + Send + 'static,
) -> T {
    let vault = server
        .vaults
        .get_or_open(&owner_vault(server))
        .await
        .unwrap();
    vault.service.run(work).await.unwrap()
}

async fn owner_text(server: &Running, at: &str) -> Option<String> {
    let vault = server
        .vaults
        .get_or_open(&owner_vault(server))
        .await
        .unwrap();
    text(&vault.service, at).await
}

impl Device {
    fn shared(&self) -> Option<Arc<SyncedRoot>> {
        self.roots.get(&acme())
    }

    async fn sync_shared(&self) {
        self.manager.syncer(&acme()).unwrap().sync_and_wait().await;
    }

    async fn shared_text(&self, at: &str) -> Option<String> {
        text(&self.shared().unwrap().service, at).await
    }

    // The pages the window was last told stay unsynced.
    fn unsaved(&self) -> Vec<UnsavedPage> {
        let heard = lock(&self.heard);
        let told = heard.iter().rev().find_map(|event| match event {
            SpaceEvent::Unsaved { pages, .. } => Some(pages.clone()),
            _ => None,
        });
        told.unwrap_or_default()
    }

    // Writes `text` at `at` in the root's folder as another app would, then has the vault look.
    async fn edit_shared_outside(&self, at: &str, text: &str) {
        let root = self.shared().unwrap();
        let folder = root
            .service
            .run(|vault| vault.root().to_path_buf())
            .await
            .unwrap();
        std::fs::write(folder.join(at), text).unwrap();
        root.service
            .run(|vault| vault.rescan().map(drop))
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sub_page_is_shared_synced_suspended_and_ended() {
    let server = serve().await;
    let bob_name = server.add_user("Bob", "bob@example.com");
    let alice = device(&server, "alice", "laptop").await;
    let bob = device(&server, &bob_name, "phone").await;
    let vault = owner_vault(&server);
    for (at, written) in [
        (ACME, ACME_TEXT),
        ("work/clients/acme/notes.md", NOTES_TEXT),
        ("work/hr/salary.md", SALARY_TEXT),
    ] {
        let (path, written) = (VaultPath::parse(at).unwrap(), written.to_owned());
        on_owner(&server, move |vault| {
            vault
                .save(&path, written.as_bytes(), None, &owner())
                .unwrap()
        })
        .await;
    }

    // Alice shares the client page with Bob at Can comment, and with a new email at Can edit.
    let api = alice.link.api();
    let session = alice.session().await;
    let route = format!("/api/v1/vaults/{vault}/shares?path={ACME}");
    let to_bob = json!({ "user": bob_name, "level": "comment" });
    let _: Value = api.put(&session, &route, &to_bob).await.unwrap();
    let to_carol = json!({ "email": "carol@example.com", "level": "edit" });
    let added: Value = api.put(&session, &route, &to_carol).await.unwrap();
    assert_eq!(added["share"]["guest"], true);
    assert!(added["invite"]["code"].is_string());
    let carol_name = added["share"]["user"].as_str().unwrap().to_owned();
    let carol = device(&server, &carol_name, "tablet").await;

    // Bob's root syncs only the subtree, links outside it projected.
    bob.manager.refresh().await.unwrap();
    assert!(!bob.shared().unwrap().writable());
    bob.sync_shared().await;
    let seen = bob.shared_text("acme.md").await.unwrap();
    assert!(
        seen.contains("Pay: [[?") && !seen.contains("salary"),
        "{seen}"
    );
    assert!(seen.contains("Notes: [[acme/notes]]"), "{seen}");
    assert!(bob.shared_text("acme/notes.md").await.is_some());
    assert_eq!(bob.shared_text("hr/salary.md").await, None);

    // At Can comment his push is refused and kept aside, but a comment goes through.
    let before = owner_text(&server, ACME).await;
    bob.edit_shared_outside("acme.md", "Bob's edit\n").await;
    bob.sync_shared().await;
    assert_eq!(bob.shared_text("acme.md").await, Some(seen));
    let kept = text(&bob.personal, "orphaned/shared/acme/acme.md").await;
    assert_eq!(kept.as_deref(), Some("Bob's edit\n"));
    assert_eq!(owner_text(&server, ACME).await, before);
    let root_vault = bob.manager.vault_of(&acme()).unwrap();
    let comment = json!({ "op": "start", "anchor": "Pay", "text": "Due Friday?" });
    let comments = format!("/api/v1/vaults/{root_vault}/comments?path=acme.md");
    let _: Value = bob
        .link
        .api()
        .post(&bob.session().await, &comments, &comment)
        .await
        .unwrap();
    let commented = owner_text(&server, ACME).await.unwrap();
    assert!(commented.contains("Due Friday?"), "{commented}");
    assert!(
        commented.contains("[[work/hr/salary|see pay]]"),
        "{commented}"
    );

    // At Can edit, Carol's edits and new pages merge into Alice's vault, links mapped back.
    carol.manager.refresh().await.unwrap();
    assert!(carol.shared().unwrap().writable());
    carol.sync_shared().await;
    let root = carol.shared().unwrap();
    let service = &root.service;
    put(
        service,
        "acme/notes.md",
        "# Notes\n\nBack to [[acme]]. Done.\n",
    )
    .await;
    put(service, "acme/fresh.md", "# Fresh\n\nSee [[acme/notes]].\n").await;
    carol.sync_shared().await;
    let notes = owner_text(&server, "work/clients/acme/notes.md").await;
    assert_eq!(
        notes.as_deref(),
        Some("# Notes\n\nBack to [[work/clients/acme]]. Done.\n")
    );
    let fresh = owner_text(&server, "work/clients/acme/fresh.md").await;
    assert!(fresh.unwrap().contains("See [[work/clients/acme/notes]]."));

    // Her move keeps Alice's links, even in a page Carol can't see.
    service
        .run(|vault| {
            let (from, to) = (
                VaultPath::parse("acme/notes.md").unwrap(),
                VaultPath::parse("acme/minutes.md").unwrap(),
            );
            let rev = vault.read(&from).unwrap().1;
            vault.move_note(&from, &to, &rev, &owner()).unwrap()
        })
        .await
        .unwrap();
    carol.sync_shared().await;
    assert!(
        owner_text(&server, "work/clients/acme/minutes.md")
            .await
            .is_some()
    );
    let salary = owner_text(&server, "work/hr/salary.md").await.unwrap();
    assert!(salary.contains("[[work/clients/acme/minutes]]"), "{salary}");

    // Binned, the share is suspended: copies go, unsynced edits are kept aside.
    put(service, "acme/draft.md", "Never synced\n").await;
    drop(root);
    let page = VaultPath::parse(ACME).unwrap();
    on_owner(&server, move |vault| {
        let rev = vault.read(&page).unwrap().1;
        vault.bin_page(&page, &rev, &owner()).unwrap();
    })
    .await;
    carol.manager.refresh().await.unwrap();
    bob.manager.refresh().await.unwrap();
    assert!(carol.shared().is_none() && bob.shared().is_none());
    // A guest has no personal vault, so theirs go to app data.
    let kept = carol.dir.path().join("orphaned/shared/acme/acme/draft.md");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "Never synced\n");

    // Restored, it resumes.
    on_owner(&server, |vault| {
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.restore_binned(batch, &owner()).unwrap();
    })
    .await;
    bob.manager.refresh().await.unwrap();
    bob.sync_shared().await;
    assert!(bob.shared_text("acme.md").await.is_some());

    // Moved to Local, Alice's app ends its shares, and Bob's root goes.
    let end = format!("/api/v1/vaults/{vault}/shares/end?path={ACME}");
    api.post_done(&session, &end).await.unwrap();
    bob.manager.refresh().await.unwrap();
    assert!(bob.shared().is_none());
    assert!(!root_folder(bob.dir.path(), &root_vault).exists());

    for each in [&alice, &bob, &carol] {
        each.manager.stop();
    }
}

// The server is restored from a backup made before the page was shared. A guest has no vault of
// their own that could show it.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_page_a_restored_server_lost_stays_with_a_guest_until_answered() {
    let server = serve().await;
    let alice = device(&server, "alice", "laptop").await;
    let page = VaultPath::parse(ACME).unwrap();
    on_owner(&server, move |vault| {
        let saved = vault.save(&page, ACME_TEXT.as_bytes(), None, &owner());
        saved.unwrap()
    })
    .await;
    let route = format!("/api/v1/vaults/{}/shares?path={ACME}", owner_vault(&server));
    let to_carol = json!({ "email": "carol@example.com", "level": "edit" });
    let session = alice.session().await;
    let added: Value = alice
        .link
        .api()
        .put(&session, &route, &to_carol)
        .await
        .unwrap();
    let carol = device(&server, added["share"]["user"].as_str().unwrap(), "tablet").await;
    carol.manager.refresh().await.unwrap();
    carol.sync_shared().await;

    let data = cortex_server::config::DataDir::new(server.dir.path());
    let db = cortex_server::db::ServerDb::open(&data.server_db()).unwrap();
    db.conn()
        .execute_batch(
            "DELETE FROM shares;
             DELETE FROM list_markers WHERE id = (SELECT MAX(id) FROM list_markers);",
        )
        .unwrap();
    for _ in 0..2 {
        carol.manager.refresh().await.unwrap();
        assert!(carol.shared_text("acme.md").await.is_some());
    }
    let asked = lock(&carol.heard).iter().any(
        |event| matches!(event, SpaceEvent::Held(held) if held.gone && held.side == acme() && held.pages == 1),
    );
    assert!(asked);

    let side = acme();
    let answered = carol.manager.answer_gone(&side, 1, HeldAnswer::Keep).await;
    assert!(answered.unwrap());
    assert!(carol.shared().is_none());
    let kept = carol.dir.path().join("orphaned/shared/acme/acme.md");
    assert!(kept.is_file());
    for each in [&alice, &carol] {
        each.manager.stop();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_page_says_why_and_the_owners_edits_still_arrive() {
    const REASON: &str = "a link to a page its owner hasn't shared would stop being a link there";
    let server = serve().await;
    let alice = device(&server, "alice", "laptop").await;
    let vault = owner_vault(&server);
    let page = VaultPath::parse(ACME).unwrap();
    let at = page.clone();
    on_owner(&server, move |vault| {
        vault
            .save(&at, ACME_TEXT.as_bytes(), None, &owner())
            .unwrap()
    })
    .await;
    let route = format!("/api/v1/vaults/{vault}/shares?path={ACME}");
    let to_carol = json!({ "email": "carol@example.com", "level": "edit" });
    let added: Value = alice
        .link
        .api()
        .put(&alice.session().await, &route, &to_carol)
        .await
        .unwrap();
    let carol = device(&server, added["share"]["user"].as_str().unwrap(), "tablet").await;
    carol.manager.refresh().await.unwrap();
    carol.sync_shared().await;
    assert_eq!(carol.unsaved(), []);

    // Her edit puts the hidden link in code, which the server refuses.
    let seen = carol.shared_text("acme.md").await.unwrap();
    let root = carol.shared().unwrap();
    let mine = seen
        .replace("Pay: [[", "Pay: `x [[")
        .replace("]]\n\nNotes", "]]`\n\nNotes");
    put(&root.service, "acme.md", &mine).await;
    carol.sync_shared().await;
    let [told] = &carol.unsaved()[..] else {
        panic!("{:?}", carol.unsaved());
    };
    assert_eq!(
        (told.path.as_str(), told.copy),
        ("shared:acme:acme.md", false)
    );
    assert!(told.reason.ends_with(REASON), "{}", told.reason);
    assert_eq!(carol.shared_text("acme.md").await.as_ref(), Some(&mine));

    // Alice's edit arrives, and Carol's text goes to a copy.
    on_owner(&server, move |vault| {
        let (bytes, rev) = vault.read(&page).unwrap();
        let edited = String::from_utf8(bytes)
            .unwrap()
            .replace("# Acme", "# Acme Ltd");
        vault
            .save(&page, edited.as_bytes(), Some(&rev), &owner())
            .unwrap()
    })
    .await;
    carol.sync_shared().await;
    assert_eq!(
        carol.shared_text("acme.md").await,
        Some(seen.replace("# Acme", "# Acme Ltd"))
    );
    let [told] = &carol.unsaved()[..] else {
        panic!("{:?}", carol.unsaved());
    };
    assert!(told.copy && told.reason.ends_with(REASON), "{told:?}");
    let copy = told.path.strip_prefix("shared:acme:").unwrap().to_owned();
    let kept = carol.shared_text(&copy).await.unwrap();
    assert!(mine.ends_with(kept.trim_start_matches("---\n")), "{kept}");

    // Once put right, it syncs and nothing is left to say.
    put(&root.service, &copy, "# Mine\n").await;
    carol.sync_shared().await;
    assert_eq!(carol.unsaved(), []);
    for each in [&alice, &carol] {
        each.manager.stop();
    }
}
