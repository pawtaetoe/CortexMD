// The main listener's routes (docs/02 §1): `/api/v1` for signed-in devices and `/mcp` for
// agents. Handlers parse, check access and delegate; they hold no vault logic.

mod accounts;
mod agent_tokens;
mod auth;
mod comments;
mod devices;
mod error;
mod events;
mod history;
mod links;
pub mod mcp;
mod me;
mod members;
mod peers;
mod people;
mod public;
mod share_root;
mod shares;
mod sign_in;
mod spaces;
mod sync;
mod vaults;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, patch, post};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::domain::client_ip::TrustedProxy;
use crate::domain::directory::Directory;
use crate::domain::events::EventBus;
use crate::domain::git::Git;
use crate::domain::github::ServerGitHub;
use crate::domain::links::PublicLinks;
use crate::domain::mail::Mail;
use crate::domain::passwords::Passwords;
use crate::domain::presence::{Presence, SystemClock};
use crate::domain::rate_limit::RateLimiter;
use crate::domain::sign_in::SignInQueue;
use crate::domain::vault_host::VaultHost;

pub use error::{ApiError, status_for};
pub use mcp::{AgentContext, McpServices};
pub use public::router as public_router;

// Setup and join attempts per client IP per window (docs/05 §2, Rate Limits).
const JOIN_ATTEMPTS: u32 = 10;
const JOIN_WINDOW: Duration = Duration::from_secs(60);
// Password sign-ins per client IP, and per email address so one account's guesses stay slow.
const LOGIN_IP_ATTEMPTS: u32 = 10;
const LOGIN_IP_WINDOW: Duration = Duration::from_secs(60);
const LOGIN_ADDRESS_ATTEMPTS: u32 = 5;
const LOGIN_ADDRESS_WINDOW: Duration = Duration::from_secs(15 * 60);
// Password-reset emails asked for per client IP and per email address (docs/06 §3).
const SIGN_IN_IP_ATTEMPTS: u32 = 10;
const SIGN_IN_IP_WINDOW: Duration = Duration::from_secs(60);
const SIGN_IN_ADDRESS_ATTEMPTS: u32 = 3;
const SIGN_IN_ADDRESS_WINDOW: Duration = Duration::from_secs(15 * 60);
// How often an open event stream checks its device is still signed in.
const DEVICE_RECHECK: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct AppState {
    pub directory: Arc<Directory>,
    pub vaults: Arc<VaultHost>,
    pub events: EventBus,
    pub git: Arc<Git>,
    pub proxy: TrustedProxy,
    // Account passwords; a cheaper cost in tests.
    pub passwords: Arc<Passwords>,
    pub join_limit: Arc<RateLimiter>,
    pub login_ip_limit: Arc<RateLimiter>,
    pub login_address_limit: Arc<RateLimiter<String>>,
    pub sign_in_ip_limit: Arc<RateLimiter>,
    pub sign_in_address_limit: Arc<RateLimiter<String>>,
    pub mcp: Arc<McpServices>,
    // Who is editing which page (docs/06 §8).
    pub presence: Arc<Presence>,
    // The admin's GitHub mirror, with GITHUB_SERVER_TOKEN; only their agents reach it.
    pub github: Option<Arc<ServerGitHub>>,
    // With SMTP: invite mail, and the queue password-reset mail goes through. Set by
    // `with_mail`.
    mail: Option<Arc<Mail>>,
    sign_ins: Option<SignInQueue>,
    // An open event stream ends within this long of its device's revocation.
    pub device_recheck: Duration,
    // With CORTEX_PUBLIC_LINKS: public links, served on the public listener.
    pub links: Option<Arc<PublicLinks>>,
}

impl AppState {
    // `stop` ends open MCP streams at shutdown.
    pub fn new(
        directory: Arc<Directory>,
        vaults: Arc<VaultHost>,
        events: EventBus,
        git: Arc<Git>,
        proxy: TrustedProxy,
        stop: CancellationToken,
    ) -> Self {
        Self {
            directory,
            vaults,
            presence: Arc::new(Presence::new(events.clone(), Arc::new(SystemClock))),
            events,
            git,
            proxy,
            passwords: Arc::new(Passwords::default()),
            join_limit: Arc::new(RateLimiter::new(JOIN_ATTEMPTS, JOIN_WINDOW)),
            login_ip_limit: Arc::new(RateLimiter::new(LOGIN_IP_ATTEMPTS, LOGIN_IP_WINDOW)),
            login_address_limit: Arc::new(RateLimiter::new(
                LOGIN_ADDRESS_ATTEMPTS,
                LOGIN_ADDRESS_WINDOW,
            )),
            sign_in_ip_limit: Arc::new(RateLimiter::new(SIGN_IN_IP_ATTEMPTS, SIGN_IN_IP_WINDOW)),
            sign_in_address_limit: Arc::new(RateLimiter::new(
                SIGN_IN_ADDRESS_ATTEMPTS,
                SIGN_IN_ADDRESS_WINDOW,
            )),
            mcp: Arc::new(McpServices::new(stop)),
            github: None,
            mail: None,
            sign_ins: None,
            device_recheck: DEVICE_RECHECK,
            links: None,
        }
    }

    // Turns on email: invites are mailed and Forgot password works. The returned task sends
    // reset mail and ends once every copy of this state is dropped.
    pub fn with_mail(&mut self, mail: Arc<Mail>) -> JoinHandle<()> {
        let (queue, task) = SignInQueue::start(Arc::clone(&self.directory), Arc::clone(&mail));
        self.mail = Some(mail);
        self.sign_ins = Some(queue);
        task
    }
}

pub fn router(state: AppState) -> Router {
    let admin_routes = Router::new()
        .route("/admin/people", get(people::list).post(people::add))
        .route("/admin/people/{user}", delete(people::remove))
        .route("/admin/people/{user}/invite", post(people::invite))
        .route("/admin/people/{user}/promote", post(people::promote))
        .route_layer(middleware::from_fn(auth::require_admin));
    let device_routes = Router::new()
        .route("/me", get(me::get).patch(me::edit))
        .route("/devices", get(devices::list))
        .route("/devices/{device_id}", delete(devices::revoke))
        .route("/device-codes", post(devices::add_code))
        .route(
            "/agent-tokens",
            get(agent_tokens::list).post(agent_tokens::create),
        )
        .route("/agent-tokens/{id}", delete(agent_tokens::revoke))
        .route("/peers", get(peers::list).post(peers::add))
        .route("/peers/import", post(peers::import))
        .route("/peers/{id}", delete(peers::remove).patch(peers::edit))
        .route("/vaults", get(vaults::list))
        .route("/spaces", post(spaces::create))
        .route(
            "/vaults/{vault_id}",
            patch(spaces::update).delete(spaces::delete),
        )
        .route("/vaults/{vault_id}/archive", post(spaces::archive))
        .route("/vaults/{vault_id}/transfer", post(spaces::transfer))
        .route("/vaults/{vault_id}/repos", post(spaces::link_repos))
        .route(
            "/vaults/{vault_id}/repos/{owner}/{name}",
            delete(spaces::unlink_repo),
        )
        .route(
            "/vaults/{vault_id}/members",
            get(members::list).post(members::add),
        )
        .route(
            "/vaults/{vault_id}/members/{user}",
            patch(members::set_role).delete(members::remove),
        )
        .route(
            "/vaults/{vault_id}/shares",
            get(shares::list).put(shares::put).delete(shares::remove),
        )
        .route("/vaults/{vault_id}/shares/impact", get(shares::impact))
        .route("/vaults/{vault_id}/shares/end", post(shares::end))
        .route("/vaults/{vault_id}/shares/forget", post(shares::forget))
        .route("/vaults/{vault_id}/shared-pages", get(shares::shared_pages))
        .route(
            "/vaults/{vault_id}/links",
            get(links::list)
                .post(links::create)
                .patch(links::update)
                .delete(links::revoke),
        )
        .route("/vaults/{vault_id}/comments", post(comments::post))
        .route("/vaults/{vault_id}/presence", post(spaces::presence))
        .route("/vaults/{vault_id}/changes", get(spaces::changes))
        .route("/events", get(events::stream))
        .route("/vaults/{vault_id}/history", get(history::page))
        .route("/vaults/{vault_id}/history/blob", get(history::blob))
        .route("/vaults/{vault_id}/sync/manifest", get(sync::manifest))
        .route("/vaults/{vault_id}/sync/move", post(sync::move_file))
        .merge(admin_routes)
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_device_once_received,
        ))
        // Streams its body to disk, and checks the sign-in again itself.
        .route(
            "/vaults/{vault_id}/sync/file",
            get(sync::get_file)
                .put(sync::put_file)
                .delete(sync::delete_file),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_device,
        ));
    let api = Router::new()
        .route("/setup", get(accounts::setup_status).post(accounts::set_up))
        .route("/login", post(accounts::log_in))
        .route("/join", post(accounts::join))
        .route("/device-codes/redeem", post(accounts::redeem_device_code))
        .route("/signin", post(sign_in::sign_in))
        .merge(device_routes);
    Router::new()
        .nest("/api/v1", api)
        .merge(mcp::routes(state.clone()))
        .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

// Runs blocking `work` (SQLite, git) off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?
}

// Logs each request by its route pattern, so query strings and ids stay out of the log.
async fn log_request(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |path| path.as_str().to_owned());
    let started = Instant::now();
    let response = next.run(request).await;
    tracing::info!(
        %method,
        route,
        status = response.status().as_u16(),
        ms = started.elapsed().as_millis() as u64,
        "Request",
    );
    response
}
