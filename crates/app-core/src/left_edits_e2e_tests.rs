// Unsynced edits in a space when someone else signs in or the server changes: the whole `App`
// against a real cortex-server that stops taking Alice's edits.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::{Next, from_fn};
use axum::response::IntoResponse;

use crate::App;
use crate::left_edits::LeftEdits;
use crate::server_accounts_e2e_tests::{ALICE, BOB, Launched, Shared};
use crate::server_commands::ServerInfo;
use crate::server_copies::root_folder;
use crate::server_link::tests::PASSWORD;
use crate::sides::Side;
use crate::sync_runner::tests::{put, text};

const EDITED: &str = "plan\nedited offline\n";
const NEW: &str = "never synced\n";

// The server, which refuses every page sent to it while `refusing` is on.
struct Device {
    shared: Shared,
    refusing: Arc<AtomicBool>,
}

fn team() -> Side {
    Side::Space("team".to_owned())
}

impl Device {
    fn new() -> Self {
        let refusing = Arc::new(AtomicBool::new(false));
        let refuses = Arc::clone(&refusing);
        let shared = Shared::with_routes(|router| {
            router.layer(from_fn(move |request: Request, next: Next| {
                let refused = refuses.load(Ordering::Relaxed) && request.method() == Method::PUT;
                async move {
                    match refused {
                        true => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                        false => next.run(request).await,
                    }
                }
            }))
        });
        Self { shared, refusing }
    }

    // Alice signs in and syncs a page of the space Team.
    async fn synced(&self, app: &App) {
        self.shared.sign_in(app, ALICE).await;
        app.create_space("Team".to_owned()).await.unwrap();
        put(&app.sides.get(&team()), "plan.md", "plan\n").await;
        self.sync_team(app).await;
    }

    // As `synced`, then she edits that page and adds one while the server takes neither.
    async fn edited(&self, app: &App) {
        self.synced(app).await;
        self.refusing.store(true, Ordering::Relaxed);
        let space = app.sides.get(&team());
        put(&space, "plan.md", EDITED).await;
        put(&space, "new.md", NEW).await;
    }

    async fn sync_team(&self, app: &App) {
        let syncer = app.spaces.syncer(&team()).unwrap();
        syncer.sync_and_wait().await;
    }

    async fn signs_in(&self, app: &App, user: &str) -> ServerInfo {
        self.shared.try_sign_in(app, user).await.unwrap()
    }

    fn left_for(&self, next_url: &str, next_user: Option<&str>) -> Option<LeftEdits> {
        Some(LeftEdits {
            user: ALICE.to_owned(),
            url: self.shared.server.url.clone(),
            places: vec!["Team".to_owned()],
            pages: 2,
            next_url: next_url.to_owned(),
            next_user: next_user.map(str::to_owned),
        })
    }

    fn left_for_bob(&self) -> Option<LeftEdits> {
        self.left_for(&self.shared.server.url, Some(BOB))
    }

    fn assert_edits_on_disk(&self) {
        let folder = root_folder(&self.shared.data_dir(), "s-team");
        let read = |page| fs::read_to_string(folder.join(page)).unwrap();
        assert_eq!(
            (read("plan.md").as_str(), read("new.md").as_str()),
            (EDITED, NEW)
        );
    }
}

async fn assert_signed_in_as(app: &App, user: Option<&str>) {
    assert_eq!(app.server.settings().await.user.as_deref(), user);
}

#[test]
fn another_user_waits_for_an_answer_and_cancelling_keeps_the_edits_syncing() {
    let device = Device::new();
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;

        let asked = device.signs_in(app, BOB).await;
        assert_eq!(asked.left_edits, device.left_for_bob());
        assert_signed_in_as(app, Some(ALICE)).await;

        let after = app.leave_edits(false).await.unwrap();
        assert_eq!(after.left_edits, None);
        assert_signed_in_as(app, Some(ALICE)).await;
        let devices = device.shared.server.directory.devices().unwrap();
        let bobs = devices.iter().filter(|device| device.user == BOB);
        let signed_out: Vec<bool> = bobs.map(|device| device.revoked).collect();
        assert_eq!(signed_out, [true]);

        device.refusing.store(false, Ordering::Relaxed);
        device.sync_team(app).await;
        assert_eq!(device.signs_in(app, BOB).await.left_edits, None);
    });
}

#[test]
fn going_on_signs_the_other_user_in_and_leaves_the_files() {
    let device = Device::new();
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;
        device.signs_in(app, BOB).await;

        let after = app.leave_edits(true).await.unwrap();
        assert_eq!(after.left_edits, None);
        assert_signed_in_as(app, Some(BOB)).await;
        app.spaces.refresh().await.unwrap();
        assert!(app.spaces.list().is_empty());
        device.assert_edits_on_disk();
    });
}

#[test]
fn signing_out_first_still_asks_the_next_user_but_never_the_same_one() {
    let device = Device::new();
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;
        let this = app.server.settings().await.device_id.unwrap();
        app.server_revoke_device(this).await.unwrap();

        let asked = device.signs_in(app, BOB).await;
        assert_eq!(asked.left_edits, device.left_for_bob());
        app.leave_edits(false).await.unwrap();
        assert_signed_in_as(app, None).await;

        assert_eq!(device.signs_in(app, ALICE).await.left_edits, None);
        assert_signed_in_as(app, Some(ALICE)).await;
        app.spaces.refresh().await.unwrap();
        let plan = text(&app.sides.get(&team()), "plan.md").await;
        assert_eq!(plan.as_deref(), Some(EDITED));
    });
}

#[test]
fn an_expired_sign_in_asks_the_next_user_after_a_restart() {
    let device = Device::new();
    {
        let Launched { app, runtime } = &device.shared.launch();
        runtime.block_on(device.edited(app));
    }
    let directory = &device.shared.server.directory;
    directory.revoke_device("alice-laptop").unwrap();
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        let asked = device.signs_in(app, BOB).await;
        assert_eq!(asked.left_edits, device.left_for_bob());
    });
}

#[test]
fn a_link_that_signs_another_user_in_asks_too() {
    let device = Device::new();
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;
        let invite = device.shared.server.directory.invite(BOB).unwrap();
        let url = device.shared.server.url.clone();
        let password = PASSWORD.to_owned();
        let asked = app
            .join_server(url, invite.code, password, "Laptop".to_owned())
            .await
            .unwrap();
        assert_eq!(asked.left_edits, device.left_for_bob());
        assert_signed_in_as(app, Some(ALICE)).await;
    });
}

#[test]
fn signing_in_at_another_server_asks_even_for_the_same_name() {
    let (device, next) = (Device::new(), Shared::new());
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;
        let asked = next.try_sign_in(app, ALICE).await.unwrap();
        let left = device.left_for(&next.server.url, Some(ALICE));
        assert_eq!(asked.left_edits, left);
    });
}

#[test]
fn another_address_asks_once_for_the_whole_switch() {
    let (device, next) = (Device::new(), Shared::new());
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.edited(app).await;
        let before = app.server.settings().await;
        let next_url = next.server.url.clone();

        let asked = app.set_server(true, Some(next_url.clone())).await.unwrap();
        assert_eq!(asked.left_edits, device.left_for(&next_url, None));
        app.leave_edits(false).await.unwrap();
        assert_eq!(app.server.settings().await, before);

        app.set_server(true, Some(next_url.clone())).await.unwrap();
        app.leave_edits(true).await.unwrap();
        assert_eq!(app.server.settings().await.url, Some(next_url));
        assert_signed_in_as(app, None).await;

        // Back at the first server, someone else is asked again.
        assert_eq!(
            device.signs_in(app, BOB).await.left_edits,
            device.left_for_bob()
        );
        app.leave_edits(false).await.unwrap();

        let signed_in = next.try_sign_in(app, ALICE).await.unwrap();
        assert_eq!(signed_in.left_edits, None);
        assert_signed_in_as(app, Some(ALICE)).await;
        device.assert_edits_on_disk();
    });
}

#[test]
fn with_everything_synced_no_one_is_asked() {
    let (device, next) = (Device::new(), Shared::new());
    let Launched { app, runtime } = &device.shared.launch();
    runtime.block_on(async {
        device.synced(app).await;
        assert_eq!(device.signs_in(app, BOB).await.left_edits, None);
        assert_signed_in_as(app, Some(BOB)).await;
        let next_url = Some(next.server.url.clone());
        assert_eq!(
            app.set_server(true, next_url).await.unwrap().left_edits,
            None
        );
    });
}
