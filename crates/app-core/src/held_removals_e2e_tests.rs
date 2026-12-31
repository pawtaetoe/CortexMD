// A server that lost pages or a whole space: the whole `App` against a real cortex-server, whose
// vaults this test empties as a rebuilt server's are.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::Request;
use axum::http::Method;
use axum::middleware::{Next, from_fn};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::App;
use crate::events::{EventSink, HELD_REMOVALS, SPACE_REMOVED};
use crate::left_edits::LeftEdits;
use crate::lock;
use crate::server_accounts_e2e_tests::{ALICE, BOB, Launched, Shared};
use crate::server_copies::root_folder;
use crate::sides::Side;
use crate::space_record::SpaceRecord;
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

    // How many pages waited on `side`, each time the window heard.
    fn pages_asked(&self, side: &Side) -> Vec<u64> {
        let heard = lock(&self.0);
        let asked = heard
            .iter()
            .filter(|(event, payload)| event == HELD_REMOVALS && payload["side"] == json!(side));
        asked
            .map(|(_, payload)| payload["pages"].as_u64().unwrap())
            .collect()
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
            for (side, path) in [
                (Side::Server, "server:diary.md"),
                (team(), "space:team:plan.md"),
            ] {
                let asked = json!({
                    "side": side, "name": null, "pages": 1, "files": 0, "older": 0, "gone": false,
                    "list": [{ "path": path, "older": false }],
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
            {
                // The app never sees the server half emptied.
                let _paused = app.spaces.pause().await;
                rebuild(&shared, &own_vault(&shared)).await;
                drop_space(&shared).await;
            }
            app.sync_now().await.unwrap();
            app.spaces.refresh().await.unwrap();
            let asked = json!({
                "side": team(), "name": "Team", "pages": 1, "files": 0, "older": 0, "gone": true,
                "list": [{ "path": "space:team:plan.md", "older": false }],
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

// As `drop_space`, by restoring a backup from before the space was made: the marker made with it
// is gone too. The user's own vault hasn't changed since the backup, so it shows nothing.
async fn lose_space(shared: &Shared, app: &App) {
    // The app never sees the space gone with its marker still there.
    let _paused = app.spaces.pause().await;
    drop_space(shared).await;
    let data = cortex_server::config::DataDir::new(shared.server.dir.path());
    let db = cortex_server::db::ServerDb::open(&data.server_db()).unwrap();
    let newest = "DELETE FROM list_markers WHERE id = (SELECT MAX(id) FROM list_markers)";
    assert_eq!(db.conn().execute(newest, []).unwrap(), 1);
}

#[test]
fn a_space_newer_than_the_backup_waits_though_the_users_own_pages_are_unchanged() {
    let shared = Shared::new();
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        lose_space(&shared, app).await;
        app.spaces.refresh().await.unwrap();
        assert_eq!(window.held(&team()).unwrap()["gone"], true);

        // Another space there makes a newer marker, which tells nothing of the lost one. Deleted
        // on this device, it goes without a question.
        app.create_space("Board".to_owned()).await.unwrap();
        app.spaces.refresh().await.unwrap();
        assert_eq!(app.spaces.list().len(), 2);
        app.delete_space("board".to_owned()).await.unwrap();
        assert!(window.held(&Side::Space("board".to_owned())).is_none());
        let listed = app.spaces.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].slug, "team");
        let folder = root_folder(&shared.data_dir(), "s-team");
        assert!(folder.join("plan.md").is_file());

        app.answer_removals(team(), 1, false).await.unwrap();
        assert!(app.spaces.list().is_empty() && !folder.exists());
    });
}

#[test]
fn removing_a_lost_space_keeps_the_edits_that_never_synced() {
    let shared = Shared::new();
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        put(&app.sides.get(&team()), "same.md", "as synced\n").await;
        sync_team(app).await;
        lose_space(&shared, app).await;
        app.spaces.refresh().await.unwrap();
        assert_eq!(window.held(&team()).unwrap()["pages"], 2);

        // Put off, the space stays open and takes edits.
        put(&app.sides.get(&team()), "plan.md", "edited since\n").await;
        put(&app.sides.get(&team()), "added.md", "added since\n").await;
        app.spaces.refresh().await.unwrap();
        assert_eq!(window.held(&team()).unwrap()["pages"], 3);
        app.answer_removals(team(), 3, false).await.unwrap();
        assert!(app.spaces.list().is_empty());
        let kept = async |page: &str| {
            let at = format!("orphaned/team/{page}");
            text(&app.sides.server, &at).await
        };
        assert_eq!(kept("plan.md").await.as_deref(), Some("edited since\n"));
        assert_eq!(kept("added.md").await.as_deref(), Some("added since\n"));
        assert_eq!(kept("same.md").await, None);
    });
}

// The question about its pages is still open as the user is taken out of the space.
#[test]
fn a_space_the_user_left_keeps_the_pages_that_wait_for_an_answer() {
    let shared = Shared::new();
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        rebuild(&shared, "s-team").await;
        sync_team(app).await;
        assert_eq!(window.held(&team()).unwrap()["pages"], 1);
        drop_space(&shared).await;
        app.spaces.refresh().await.unwrap();
        assert!(window.heard(SPACE_REMOVED));
        let kept = text(&app.sides.server, "orphaned/team/plan.md").await;
        assert_eq!(kept.as_deref(), Some("plan\n"));
    });
}

// Held pages stop showing once Bob signs in, and may be the only copies.
#[test]
fn someone_else_signing_in_waits_while_pages_are_held() {
    let shared = Shared::new();
    let (Launched { app, runtime }, _) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        rebuild(&shared, "s-team").await;
        sync_team(app).await;
        let asked = shared.try_sign_in(app, BOB).await.unwrap().left_edits;
        let asked = asked.expect("Bob waits");
        assert_eq!((asked.places, asked.pages), (vec!["Team".to_owned()], 1));
    });
}

// Also right after a restart, before the server is asked again.
#[test]
fn someone_else_signing_in_waits_while_a_lost_space_is_held() {
    let shared = Shared::new();
    {
        let (Launched { app, runtime }, _) = &launch(&shared);
        runtime.block_on(async {
            synced(&shared, app).await;
            lose_space(&shared, app).await;
            app.spaces.refresh().await.unwrap();
        });
    }
    let record = SpaceRecord::load(&shared.data_dir());
    let left = LeftEdits::find(&record, &shared.data_dir(), &shared.server.url, Some(BOB));
    let left = left.expect("Bob waits");
    assert_eq!((left.places, left.pages), (vec!["Team".to_owned()], 1));
    let (Launched { app, runtime }, _) = &launch(&shared);
    runtime.block_on(async {
        let asked = shared.try_sign_in(app, BOB).await.unwrap();
        assert_eq!(asked.left_edits.map(|left| left.pages), Some(1));
    });
}

// The user answers while a round waits on the server, which had left the page already.
fn answered_during_a_round(keep: bool) {
    let holding = Arc::new(AtomicBool::new(false));
    let (arrived, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let gate = (
        Arc::clone(&holding),
        Arc::clone(&arrived),
        Arc::clone(&release),
    );
    let shared = Shared::with_routes(|router| {
        router.layer(from_fn(move |request: Request, next: Next| {
            let (holding, arrived, release) = gate.clone();
            async move {
                if request.method() == Method::PUT && holding.swap(false, Ordering::Relaxed) {
                    arrived.notify_one();
                    release.notified().await;
                }
                next.run(request).await
            }
        }))
    });
    let (Launched { app, runtime }, window) = &launch(&shared);
    runtime.block_on(async {
        synced(&shared, app).await;
        rebuild(&shared, &own_vault(&shared)).await;
        app.sync_now().await.unwrap();
        assert_eq!(window.held(&Side::Server).unwrap()["pages"], 1);

        // Sent after `diary.md` is left, as a round goes by path.
        holding.store(true, Ordering::Relaxed);
        put(&app.sides.server, "later.md", "later\n").await;
        app.syncer.request();
        let sending = tokio::time::timeout(Duration::from_secs(30), arrived.notified());
        sending.await.expect("a round sends the page");
        app.answer_removals(Side::Server, 1, keep).await.unwrap();
        release.notify_one();
        app.sync_now().await.unwrap();

        let diary = keep.then_some("diary\n");
        let here = text(&app.sides.server, "diary.md").await;
        assert_eq!(here.as_deref(), diary);
        let there = on_server(&shared, &own_vault(&shared), "diary.md").await;
        assert_eq!(there.as_deref(), diary);
        assert_eq!(window.pages_asked(&Side::Server), [1, 0]);
    });
}

#[test]
fn pages_kept_during_a_round_arent_asked_about_again() {
    answered_during_a_round(true);
}

#[test]
fn pages_removed_during_a_round_arent_asked_about_again() {
    answered_during_a_round(false);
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
