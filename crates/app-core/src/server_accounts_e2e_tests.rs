// Two users of one server signing in on one device (docs/02 §4): the whole `App`, on an app
// data folder of its own, against a real cortex-server on a local port.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::commands::CommandResult;
use crate::events::EventSink;
use crate::server_commands::ServerInfo;
use crate::server_copies::tests::old_folder;
use crate::server_copies::{root_folder, user_folder};
use crate::server_link::tests::{PASSWORD, Running, serve_with};
use crate::sides::Side;
use crate::sync_runner::tests::{put, text};
use crate::{App, AppPaths, Platform, StartOptions, Stores};

pub(crate) const ALICE: &str = "alice";
const BOB: &str = "bob";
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

    fn data_dir(&self) -> PathBuf {
        self.device.path().join("data")
    }

    fn copy_of(&self, user: &str) -> PathBuf {
        user_folder(&self.data_dir(), &self.server.url, user)
    }

    pub(crate) fn launch(&self) -> Launched {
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
            Arc::new(NoWindow),
            runtime.handle().clone(),
            options,
        )
        .unwrap();
        Launched { app, runtime }
    }

    async fn try_sign_in(&self, app: &App, user: &str) -> CommandResult<ServerInfo> {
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
        let page = Side::Server.qualify("secret.md");
        let base = app.read_note(page.clone()).await.unwrap();
        app.bin_page(page, base).await.unwrap();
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
