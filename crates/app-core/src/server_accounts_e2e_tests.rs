// Two users of one server signing in on one device (docs/02 §4): the whole `App`, on an app
// data folder of its own, against a real cortex-server on a local port.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{Next, from_fn};
use axum::response::IntoResponse;
use cortex_server::config::DataDir;
use cortex_server::db::ServerDb;
use cortex_server::db::users::{self, NewUser};
use tokio::runtime::Runtime;

use crate::commands::CommandResult;
use crate::events::EventSink;
use crate::server_commands::ServerInfo;
use crate::server_copies::tests::old_folder;
use crate::server_copies::{copies_aside, root_folder, user_folder};
use crate::server_link::tests::{PASSWORD, Running, serve_with};
use crate::sides::Side;
use crate::sync_runner::tests::{put, text};
use crate::{App, AppPaths, Platform, StartOptions, Stores};

pub(crate) const ALICE: &str = "alice";
pub(crate) const BOB: &str = "bob";
const EDITED: &str = "first day\nedited offline\n";
const NEW: &str = "never synced\n";

struct NoWindow;

impl EventSink for NoWindow {
    fn emit(&self, _event: &str, _payload: serde_json::Value) {}
}

// The server, with Alice and Bob, and the device they share.
pub(crate) struct Shared {
    pub(crate) server: Running,
    device: tempfile::TempDir,
    // Outlives each launch of the app; the server runs on it.
    _runtime: Runtime,
}

// The app while it runs. Dropped in this order, so its background work ends with it.
pub(crate) struct Launched {
    pub(crate) app: App,
    pub(crate) runtime: Runtime,
}

impl Shared {
    pub(crate) fn new() -> Self {
        Self::with_routes(|router| router)
    }

    // As `new`, the server's router changed by `wrap` first.
    pub(crate) fn with_routes(wrap: impl FnOnce(axum::Router) -> axum::Router) -> Self {
        let runtime = Runtime::new().unwrap();
        let server = runtime.block_on(async {
            let server = serve_with(wrap).await;
            assert_eq!(server.add_user("Bob", "bob@example.com"), BOB);
            server.login(ALICE).await;
            server.login(BOB).await;
            server
        });
        Self {
            server,
            device: tempfile::tempdir().unwrap(),
            _runtime: runtime,
        }
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.device.path().join("data")
    }

    fn copy_of(&self, user: &str) -> PathBuf {
        user_folder(&self.data_dir(), &self.server.url, user)
    }

    pub(crate) fn launch(&self) -> Launched {
        self.launch_with(Arc::new(NoWindow))
    }

    pub(crate) fn launch_with(&self, sink: Arc<dyn EventSink>) -> Launched {
        let runtime = Runtime::new().unwrap();
        let home = self.device.path();
        let paths = AppPaths {
            data_dir: self.data_dir(),
            cache_dir: home.join("cache"),
            home: Some(home.to_path_buf()),
            default_vault: home.join("CortexMD"),
        };
        let options = StartOptions {
            agent_endpoint: false,
        };
        let stores = Stores::in_files(&self.data_dir());
        let app = App::start_with(
            paths,
            (Platform::Desktop, stores),
            sink,
            runtime.handle().clone(),
            options,
        )
        .unwrap();
        Launched { app, runtime }
    }

    pub(crate) async fn try_sign_in(&self, app: &App, user: &str) -> CommandResult<ServerInfo> {
        let email = format!("{user}@example.com");
        let (url, password) = (self.server.url.clone(), PASSWORD.to_owned());
        app.sign_in_server(url, email, password, "Laptop".to_owned())
            .await
    }

    // Signs `user` in and syncs.
    pub(crate) async fn sign_in(&self, app: &App, user: &str) {
        self.try_sign_in(app, user).await.unwrap();
        app.sync_now().await.unwrap();
    }

    // Alice signs in and syncs, then the server refuses her device, as after a password reset,
    // so what she types next stays unsent.
    async fn leave_alices_edits_unsent(&self, app: &App) {
        self.sign_in(app, ALICE).await;
        put(&app.sides.server, "diary.md", "first day\n").await;
        app.sync_now().await.unwrap();
        let on_server = self.on_server(ALICE, "diary.md").await;
        assert_eq!(on_server.as_deref(), Some("first day\n"));
        self.server.directory.revoke_device("alice-laptop").unwrap();
        put(&app.sides.server, "diary.md", EDITED).await;
        put(&app.sides.server, "private.md", NEW).await;
    }

    // Alice's unsent edits, in a copy where 0.5.0 kept it.
    fn left_by_0_5_0(&self) {
        let launched = self.launch();
        let edits = self.leave_alices_edits_unsent(&launched.app);
        launched.runtime.block_on(edits);
        drop(launched);
        let old = old_folder(&self.data_dir(), &self.server.url);
        fs::rename(self.copy_of(ALICE), old).unwrap();
    }

    // Alice's copy with unsent edits and a page binned offline, after `use_it` and then a
    // switch to `next`, where 0.5.0 kept it. The next launch finds no record of whose it is.
    fn left_for(&self, next: &Shared, use_it: impl AsyncFnOnce(&App)) {
        {
            let Launched { app, runtime } = &self.launch();
            runtime.block_on(async {
                self.sign_in(app, ALICE).await;
                put(&app.sides.server, "kept.md", "kept\n").await;
                self.leave_alices_edits_unsent(app).await;
                put(&app.sides.server, "gone.md", "binned offline\n").await;
                bin(app, "gone.md").await;
                use_it(app).await;
                next.sign_in(app, ALICE).await;
            });
        }
        let old = old_folder(&self.data_dir(), &self.server.url);
        fs::rename(self.copy_of(ALICE), old).unwrap();
    }

    // The copies moved aside.
    fn aside(&self) -> Vec<PathBuf> {
        copies_aside(&self.data_dir(), &self.server.url).unwrap()
    }

    // The page at `at` in `user`'s vault on the server.
    async fn on_server(&self, user: &str, at: &str) -> Option<String> {
        let vault_id = self.server.directory.user(user).unwrap().vault_id;
        let vault = self.server.vaults.get_or_open(&vault_id).await.unwrap();
        text(&vault.service, at).await
    }

    async fn assert_bob_has_nothing_of_alices(&self, app: &App) {
        for page in ["diary.md", "private.md"] {
            assert_eq!(self.on_server(BOB, page).await, None, "{page}");
            assert_eq!(text(&app.sides.server, page).await, None, "{page}");
        }
    }

    async fn assert_alices_edits_arrived(&self) {
        let diary = self.on_server(ALICE, "diary.md").await;
        assert_eq!(diary.as_deref(), Some(EDITED));
        let private = self.on_server(ALICE, "private.md").await;
        assert_eq!(private.as_deref(), Some(NEW));
    }
}

async fn bin(app: &App, at: &str) {
    let page = Side::Server.qualify(at);
    let base = app.read_note(page.clone()).await.unwrap();
    app.bin_page(page, base).await.unwrap();
}

async fn assert_alices_edits_open(app: &App) {
    let diary = text(&app.sides.server, "diary.md").await;
    assert_eq!(diary.as_deref(), Some(EDITED));
    let private = text(&app.sides.server, "private.md").await;
    assert_eq!(private.as_deref(), Some(NEW));
}

#[test]
fn unsent_edits_wait_for_their_user_and_never_reach_another() {
    let shared = Shared::new();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.leave_alices_edits_unsent(app).await;
        shared.sign_in(app, BOB).await;
        shared.assert_bob_has_nothing_of_alices(app).await;

        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

#[test]
fn another_user_never_sees_the_first_users_bin() {
    let shared = Shared::new();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, ALICE).await;
        put(&app.sides.server, "secret.md", "binned\n").await;
        bin(app, "secret.md").await;
        app.sync_now().await.unwrap();
        assert_eq!(app.list_bin(Some(Side::Server)).await.unwrap().len(), 1);

        shared.sign_in(app, BOB).await;
        assert!(app.list_bin(Some(Side::Server)).await.unwrap().is_empty());
    });
}

#[test]
fn an_upgrade_keeps_unsent_edits_and_sends_them_once_signed_in() {
    let shared = Shared::new();
    shared.left_by_0_5_0();
    // The second launch finds nothing left to move.
    for _ in 0..2 {
        let Launched { app, runtime } = &shared.launch();
        runtime.block_on(assert_alices_edits_open(app));
    }
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

#[test]
fn after_an_upgrade_another_user_starts_with_a_copy_of_their_own() {
    let shared = Shared::new();
    shared.left_by_0_5_0();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, BOB).await;
        shared.assert_bob_has_nothing_of_alices(app).await;

        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

#[test]
fn a_copy_left_after_signing_out_still_goes_to_its_user() {
    let shared = Shared::new();
    shared.left_by_0_5_0();
    // As signing out leaves it: the address without a user.
    let signed_out = serde_json::json!({ "enabled": true, "url": shared.server.url });
    fs::write(
        shared.data_dir().join("server.json"),
        signed_out.to_string(),
    )
    .unwrap();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, BOB).await;
        shared.assert_bob_has_nothing_of_alices(app).await;

        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

#[test]
fn unsent_edits_and_the_bin_come_back_with_an_earlier_server() {
    let (shared, next) = (Shared::new(), Shared::new());
    shared.left_for(&next, async |_| {});
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
        assert_alices_edits_open(app).await;
        let binned = app.list_bin(Some(Side::Server)).await.unwrap();
        assert_eq!(binned.len(), 1);
    });
}

#[test]
fn at_an_earlier_server_another_user_never_gets_the_copy() {
    let (shared, next) = (Shared::new(), Shared::new());
    shared.left_for(&next, async |_| {});
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, BOB).await;
        shared.assert_bob_has_nothing_of_alices(app).await;
        assert!(app.list_bin(Some(Side::Server)).await.unwrap().is_empty());
        assert_eq!(shared.aside().len(), 1);

        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

// A guest has no vault of their own to tell by, and can still sign in.
#[test]
fn at_an_earlier_server_a_guest_never_gets_the_copy() {
    let (shared, next) = (Shared::new(), Shared::new());
    let server = DataDir::new(shared.server.dir.path());
    let db = ServerDb::open(&server.server_db()).unwrap();
    let guest = NewUser {
        name: "gail",
        display_name: "Gail",
        email: "gail@example.com",
        vault_id: None,
        admin: false,
    };
    users::insert(db.conn(), &guest).unwrap();
    shared.left_for(&next, async |_| {});
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.server.login("gail").await;
        shared.sign_in(app, "gail").await;
        assert_eq!(text(&app.sides.server, "private.md").await, None);
        assert_eq!(shared.aside().len(), 1);
    });
}

// 0.5.0 opened and synced the same copy for both.
#[test]
fn a_copy_two_users_synced_goes_to_neither() {
    let (shared, next) = (Shared::new(), Shared::new());
    shared.left_for(&next, async |app| {
        app.server.sign_out().await.unwrap();
        app.sides
            .server
            .with_slot(|slot| *slot = None)
            .await
            .unwrap();
        fs::rename(shared.copy_of(ALICE), shared.copy_of(BOB)).unwrap();
        shared.sign_in(app, BOB).await;
        app.server.sign_out().await.unwrap();
        app.sides
            .server
            .with_slot(|slot| *slot = None)
            .await
            .unwrap();
        fs::rename(shared.copy_of(BOB), shared.copy_of(ALICE)).unwrap();
    });
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        for user in [BOB, ALICE] {
            shared.sign_in(app, user).await;
            assert!(app.list_bin(Some(Side::Server)).await.unwrap().is_empty());
        }
    });
    let aside = shared.aside();
    assert_eq!(aside.len(), 1);
    assert_eq!(
        fs::read_to_string(aside[0].join("private.md")).unwrap(),
        NEW
    );
}

// Else a fresh copy would take the place of the one that couldn't be told yet.
#[test]
fn a_sign_in_that_cant_tell_whose_a_copy_is_changes_nothing() {
    let failing = Arc::new(AtomicBool::new(false));
    let fails = Arc::clone(&failing);
    let shared = Shared::with_routes(|router| {
        router.layer(from_fn(move |request: Request, next: Next| {
            let refused =
                fails.load(Ordering::Relaxed) && request.uri().path().ends_with("/sync/manifest");
            async move {
                match refused {
                    true => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    false => next.run(request).await,
                }
            }
        }))
    });
    let next = Shared::new();
    shared.left_for(&next, async |_| {});
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        let before = app.server.settings().await;
        failing.store(true, Ordering::Relaxed);
        assert!(shared.try_sign_in(app, ALICE).await.is_err());
        assert_eq!(app.server.settings().await, before);
        assert!(!shared.copy_of(ALICE).exists());
        assert_eq!(shared.aside().len(), 1);

        failing.store(false, Ordering::Relaxed);
        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

// Windows and root ignore the folder's mode.
#[cfg(unix)]
#[test]
fn an_earlier_servers_copy_that_cant_move_yet_waits_for_the_next_sign_in() {
    use std::os::unix::fs::PermissionsExt;

    let (shared, next) = (Shared::new(), Shared::new());
    shared.left_for(&next, async |_| {});
    let Launched { app, runtime } = &shared.launch();
    let copies = root_folder(&shared.data_dir(), "");
    let allow = |mode| fs::set_permissions(&copies, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    if fs::create_dir(copies.join("probe")).is_ok() {
        return;
    }
    runtime.block_on(async {
        let before = app.server.settings().await;
        assert!(shared.try_sign_in(app, ALICE).await.is_err());
        assert_eq!(app.server.settings().await, before);
        assert_eq!(shared.aside().len(), 1);

        allow(0o755);
        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

// Windows and root ignore the folder's mode.
#[cfg(unix)]
#[test]
fn a_copy_that_cant_move_yet_waits_and_no_one_signs_in_over_it() {
    use std::os::unix::fs::PermissionsExt;

    let shared = Shared::new();
    shared.left_by_0_5_0();
    let copies = root_folder(&shared.data_dir(), "");
    let allow = |mode| fs::set_permissions(&copies, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    if fs::create_dir(copies.join("probe")).is_ok() {
        return;
    }
    {
        let Launched { app, runtime } = &shared.launch();
        runtime.block_on(async {
            assert!(!app.sides.server_open().await);
            let refused = shared.try_sign_in(app, BOB).await;
            assert!(refused.is_err());
            assert_eq!(
                app.server.settings().await.user.as_deref(),
                Some(ALICE),
                "a refused sign-in changes nothing",
            );
        });
    }
    allow(0o755);

    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        assert_alices_edits_open(app).await;
        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}

#[test]
fn a_copy_that_wont_open_doesnt_leave_the_earlier_users_open() {
    let shared = Shared::new();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.leave_alices_edits_unsent(app).await;
        // A file where Bob's folder would go.
        fs::write(shared.copy_of(BOB), "").unwrap();
        assert!(shared.try_sign_in(app, BOB).await.is_err());
        assert!(!app.sides.server_open().await);

        shared.sign_in(app, ALICE).await;
        shared.assert_alices_edits_arrived().await;
    });
}
