// A server that lost pages or a whole space: the whole `App` against a real cortex-server, whose
// vaults this test empties as a rebuilt server's are.

use std::fs;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::App;
use crate::events::{EventSink, HELD_REMOVALS, SPACE_REMOVED};
use crate::lock;
use crate::server_accounts_e2e_tests::{ALICE, Launched, Shared};
use crate::server_copies::root_folder;
use crate::sides::Side;
use crate::sync_runner::tests::{put, text};

// Keeps what the window hears.
#[derive(Default)]
struct Window(Mutex<Vec<(String, Value)>>);

impl EventSink for Window {
    fn emit(&self, event: &str, payload: Value) {
        lock(&self.0).push((event.to_owned(), payload));
    }
}

impl Window {
    // What the window heard last of what waits on `side`.
    fn held(&self, side: &Side) -> Option<Value> {
        let heard = lock(&self.0);
        let last = heard
            .iter()
            .rfind(|(event, payload)| event == HELD_REMOVALS && payload["side"] == json!(side));
        last.map(|(_, payload)| payload.clone())
    }

    fn heard(&self, wanted: &str) -> bool {
        lock(&self.0).iter().any(|(event, _)| event == wanted)
    }
}

fn team() -> Side {
    Side::Space("team".to_owned())
}

fn launch(shared: &Shared) -> (Launched, Arc<Window>) {
    let window = Arc::new(Window::default());
    (shared.launch_with(window.clone()), window)
}

// Makes the server's `vault_id` one that was set up again: another log, and no pages.
async fn rebuild(shared: &Shared, vault_id: &str) {
    let hosted = shared.server.vaults.get_or_open(vault_id).await.unwrap();
    let slot = hosted.service.with_slot(Option::take).await.unwrap();
    let root = slot.as_ref().unwrap().root().to_path_buf();
    drop(slot);
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => fs::remove_dir_all(path).unwrap(),
            false => fs::remove_file(path).unwrap(),
        }
    }
    let cache = shared.server.dir.path().join("rebuilt-cache");
    let mut vault = vault_core::Vault::open(&root, &cache).unwrap();
    vault.serve_sync().unwrap();
    let put_in = hosted.service.with_slot(|slot| *slot = Some(vault)).await;
    put_in.unwrap();
}

fn own_vault(shared: &Shared) -> String {
    shared.server.directory.user(ALICE).unwrap().vault_id
}

async fn on_server(shared: &Shared, vault_id: &str, at: &str) -> Option<String> {
    let hosted = shared.server.vaults.get_or_open(vault_id).await.unwrap();
    text(&hosted.service, at).await
}

// Alice's page `diary.md`, and `plan.md` in the space Team, both synced.
async fn synced(shared: &Shared, app: &App) {
    shared.sign_in(app, ALICE).await;
    app.create_space("Team".to_owned()).await.unwrap();
    put(&app.sides.server, "diary.md", "diary\n").await;
    put(&app.sides.get(&team()), "plan.md", "plan\n").await;
    app.sync_now().await.unwrap();
    sync_team(app).await;
}

// Listed first, as the space opens a moment after launch.
async fn sync_team(app: &App) {
    app.spaces.refresh().await.unwrap();
    let syncer = app.spaces.syncer(&team()).unwrap();
    syncer.sync_and_wait().await;
}

// The space is gone from the server too, as one made after the backup is.
async fn drop_space(shared: &Shared) {
    let data = cortex_server::config::DataDir::new(shared.server.dir.path());
    let db = cortex_server::db::ServerDb::open(&data.server_db()).unwrap();
    let dropped = db
        .conn()
        .execute("DELETE FROM members WHERE vault_id = 's-team'", []);
    assert_eq!(dropped.unwrap(), 1);
}

#[test]
fn an_emptied_server_asks_in_each_side_and_an_unanswered_question_outlives_a_restart() {
    let shared = Shared::new();
    {
        let (Launched { app, runtime }, window) = &launch(&shared);
        runtime.block_on(async {
            synced(&shared, app).await;
            rebuild(&shared, &own_vault(&shared)).await;
            rebuild(&shared, "s-team").await;
            app.sync_now().await.unwrap();
            sync_team(app).await;
            for side in [Side::Server, team()] {
                let asked = json!({
                    "side": side, "name": null, "pages": 1, "files": 0, "older": 0, "gone": false,
                });
                assert_eq!(window.held(&side), Some(asked));
            }
        });
    }
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        app.sync_now().await.unwrap();
        sync_team(app).await;
        assert_eq!(window.held(&Side::Server).unwrap()["pages"], 1);
        assert!(text(&app.sides.server, "diary.md").await.is_some());

        // An answer about what no longer waits changes nothing.
        app.answer_removals(Side::Server, 2, false).await.unwrap();
        assert!(text(&app.sides.server, "diary.md").await.is_some());

        app.answer_removals(Side::Server, 1, true).await.unwrap();
        app.answer_removals(team(), 1, false).await.unwrap();
        assert_eq!(window.held(&Side::Server).unwrap()["pages"], 0);
        app.sync_now().await.unwrap();
        sync_team(app).await;
        let diary = on_server(&shared, &own_vault(&shared), "diary.md").await;
        assert_eq!(diary.as_deref(), Some("diary\n"));
        assert_eq!(text(&app.sides.get(&team()), "plan.md").await, None);
        assert_eq!(on_server(&shared, "s-team", "plan.md").await, None);
    });
}

// Whichever answer, nothing of the space goes before it, over a restart too.
fn a_lost_space_waits(keep: bool) {
    let shared = Shared::new();
    let folder = root_folder(&shared.data_dir(), "s-team");
    {
        let (Launched { app, runtime }, window) = &launch(&shared);
        runtime.block_on(async {
            synced(&shared, app).await;
            rebuild(&shared, &own_vault(&shared)).await;
            drop_space(&shared).await;
            app.sync_now().await.unwrap();
            app.spaces.refresh().await.unwrap();
            let asked = json!({
                "side": team(), "name": "Team", "pages": 1, "files": 0, "older": 0, "gone": true,
            });
            assert_eq!(window.held(&team()), Some(asked));
            // Settling the user's own pages doesn't settle the space.
            app.answer_removals(Side::Server, 1, true).await.unwrap();
            app.sync_now().await.unwrap();
        });
    }
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        app.sync_now().await.unwrap();
        app.spaces.refresh().await.unwrap();
        assert_eq!(window.held(&team()).unwrap()["gone"], true);
        assert!(folder.join("plan.md").is_file());
        assert_eq!(app.spaces.list().len(), 1);

        app.answer_removals(team(), 1, keep).await.unwrap();
        assert_eq!(window.held(&team()).unwrap()["pages"], 0);
        assert!(!folder.exists());
        assert!(app.spaces.list().is_empty());
        assert!(!window.heard(SPACE_REMOVED));
        app.sync_now().await.unwrap();
        let kept = on_server(&shared, &own_vault(&shared), "orphaned/team/plan.md").await;
        assert_eq!(kept.as_deref(), keep.then_some("plan\n"));
    });
}

#[test]
fn a_space_lost_with_the_server_is_kept_in_the_users_own_pages() {
    a_lost_space_waits(true);
}

#[test]
fn a_space_lost_with_the_server_is_removed_only_once_answered() {
    a_lost_space_waits(false);
}

// Also once the server went back before, and all its spaces were there then.
#[test]
fn a_space_the_user_left_goes_without_a_question() {
    let shared = Shared::new();
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        rebuild(&shared, &own_vault(&shared)).await;
        app.sync_now().await.unwrap();
        app.answer_removals(Side::Server, 1, true).await.unwrap();
        app.sync_now().await.unwrap();
        app.spaces.refresh().await.unwrap();

        drop_space(&shared).await;
        app.spaces.refresh().await.unwrap();
        assert!(app.spaces.list().is_empty());
        assert!(window.held(&team()).is_none());
        assert!(window.heard(SPACE_REMOVED));
        assert!(!root_folder(&shared.data_dir(), "s-team").exists());
    });
}
