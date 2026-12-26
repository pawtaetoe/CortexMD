// Make into a space… and Move back to personal (docs/06 §6): the whole `App` against a real
// cortex-server on a local port.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::{Next, from_fn};
use axum::response::IntoResponse;

use crate::App;
use crate::server_accounts_e2e_tests::{ALICE, Launched, Shared};
use crate::sides::Side;
use crate::sync_runner::RunOutcome;
use crate::sync_runner::tests::{put, text};

const VIEWS: &str = "properties:\n- name: Priority\n  type: text\nviews:\n- name: Board\n";
const STEP_VIEWS: &str = "views:\n- name: Steps\n";

fn space(slug: &str) -> Side {
    Side::Space(slug.to_owned())
}

async fn sync_space(app: &App, slug: &str) -> RunOutcome {
    let syncer = app.spaces.syncer(&space(slug)).unwrap();
    syncer.sync_and_wait().await
}

// The file at `at` in this device's copy of the space, and in the server's.
async fn in_space(shared: &Shared, app: &App, slug: &str, at: &str) -> [Option<String>; 2] {
    let vault = shared.server.vaults.get_or_open(&format!("s-{slug}")).await;
    [
        text(&app.sides.get(&space(slug)), at).await,
        text(&vault.unwrap().service, at).await,
    ]
}

#[test]
fn saved_views_follow_a_page_into_a_space_and_back() {
    let shared = Shared::new();
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, ALICE).await;
        let server = &app.sides.server;
        put(server, "plan.md", "Plan\n").await;
        put(server, "plan.views.yaml", VIEWS).await;
        put(server, "plan/step.md", "Step\n").await;
        put(server, "plan/step.views.yaml", STEP_VIEWS).await;

        app.make_space(Side::Server.qualify("plan.md"), "Team".to_owned())
            .await
            .unwrap();
        let settled = RunOutcome::Synced { settled: true };
        assert_eq!(sync_space(app, "team").await, settled);
        for (at, views) in [
            ("plan.views.yaml", VIEWS),
            ("plan/step.views.yaml", STEP_VIEWS),
        ] {
            let held = in_space(&shared, app, "team", at).await;
            assert_eq!(held, [Some(views.to_owned()), Some(views.to_owned())]);
            assert_eq!(text(server, at).await, None);
        }

        let top = app.space_to_personal("team".to_owned()).await.unwrap();
        assert_eq!(top, Side::Server.qualify("team.md"));
        let back = text(server, "team/plan.views.yaml").await;
        assert_eq!(back.as_deref(), Some(VIEWS));
        let back = text(server, "team/plan/step.views.yaml").await;
        assert_eq!(back.as_deref(), Some(STEP_VIEWS));
    });
}

#[test]
fn a_later_page_of_the_same_name_becomes_its_own_space() {
    let failing = Arc::new(AtomicBool::new(false));
    let fails = Arc::clone(&failing);
    // While `failing`, uploads to a space get no answer the app can use.
    let shared = Shared::with_routes(|router| {
        router.layer(from_fn(move |request: Request, next: Next| {
            let refused = fails.load(Ordering::Relaxed)
                && request.method() == Method::PUT
                && request.uri().path().contains("/vaults/s-");
            async move {
                match refused {
                    true => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    false => next.run(request).await,
                }
            }
        }))
    });
    let Launched { app, runtime } = &shared.launch();
    runtime.block_on(async {
        shared.sign_in(app, ALICE).await;
        let plan = Side::Server.qualify("plan.md");
        put(&app.sides.server, "plan.md", "For the team\n").await;

        // The page moves into the space, but its upload fails.
        failing.store(true, Ordering::Relaxed);
        let team = app.make_space(plan.clone(), "Team".to_owned()).await;
        assert_eq!(team.unwrap().slug, "team");
        let held = in_space(&shared, app, "team", "plan.md").await;
        assert_eq!(held, [Some("For the team\n".to_owned()), None]);
        failing.store(false, Ordering::Relaxed);

        put(&app.sides.server, "plan.md", "Salary notes\n").await;
        let private = app.make_space(plan, "Private".to_owned()).await;
        assert_eq!(private.unwrap().slug, "private");
        sync_space(app, "private").await;
        let held = in_space(&shared, app, "private", "plan.md").await;
        assert_eq!(held.map(|text| text.unwrap()), ["Salary notes\n"; 2]);

        // The first space's own sync finishes the upload.
        let settled = RunOutcome::Synced { settled: true };
        assert_eq!(sync_space(app, "team").await, settled);
        let held = in_space(&shared, app, "team", "plan.md").await;
        assert_eq!(held.map(|text| text.unwrap()), ["For the team\n"; 2]);
        let held = in_space(&shared, app, "team", "plan-2.md").await;
        assert_eq!(held, [None, None]);
    });
}
