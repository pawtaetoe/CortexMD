// `cortex-server serve`: opens the directory and every vault, serves the main listener, and
// the public one with public links on, until SIGTERM or Ctrl-C, then lets the Git workers
// commit what is pending.

use std::error::Error;
use std::fs;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use github_sync::{ApiError, HttpApi, Mirror};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config::{Config, GitHubConfig};
use crate::domain::directory::Directory;
use crate::domain::events::EventBus;
use crate::domain::git::Git;
use crate::domain::git_worker::WorkerSettings;
use crate::domain::github::ServerGitHub;
use crate::domain::github_worker::{GitHubWorker, GitHubWorkerContext, REFRESH_EVERY};
use crate::domain::link_guard::LinkGuard;
use crate::domain::links::{LinkKey, PublicLinks};
use crate::domain::mail::{Mail, SmtpMailer};
use crate::domain::mirror_thread::MirrorThread;
use crate::domain::passwords::Passwords;
use crate::domain::presence::{Presence, SystemClock};
use crate::domain::vault_host::VaultHost;
use crate::http::{AppState, public_router, router};

// How long the stop waits for queued sign-in email.
const MAIL_DRAIN: Duration = Duration::from_secs(20);
// How often stale presence is dropped; an entry lasts at most this past its 45 s.
const PRESENCE_SWEEP: Duration = Duration::from_secs(5);

pub async fn serve(config: Config) -> Result<(), Box<dyn Error>> {
    let data = &config.data;
    fs::create_dir_all(data.root())?;
    if let Some(ssh) = data.known_hosts().parent() {
        fs::create_dir_all(ssh)?;
    }
    let directory = Arc::new(Directory::open(&data.server_db())?);
    if directory.users()?.is_empty() {
        // Whoever reaches a server without users can make themself its admin.
        tracing::warn!(
            "No users yet: run `cortex-server init --admin <name> --email <email>`, or create \
            the admin in the app before others can reach this server"
        );
    }
    let events = EventBus::default();
    let git = Arc::new(Git::new(config.backup_key.as_deref(), &data.known_hosts()));
    let vaults = Arc::new(
        VaultHost::start(
            data,
            Arc::clone(&directory),
            events.clone(),
            Arc::clone(&git),
            WorkerSettings::default(),
        )
        .await?,
    );
    let github = match &config.github {
        Some(github) => start_github(github, &directory, &vaults).await,
        None => None,
    };
    let (github, github_worker) = github.unzip();
    let stop = CancellationToken::new();
    let mut state = AppState::new(
        directory,
        Arc::clone(&vaults),
        events.clone(),
        git,
        config.trusted_proxy,
        stop.clone(),
    );
    state.github = github;
    if let Some(public) = &config.public {
        state.links = Some(Arc::new(PublicLinks {
            key: LinkKey::load_or_create(&data.link_key())?,
            url: public.url.clone(),
            passwords: Passwords::default(),
            guard: LinkGuard::new(Arc::new(SystemClock)),
            proxy: public.proxy,
            webview: public.webview_dir.clone(),
        }));
    }
    let sweeper = sweep_presence(Arc::clone(&state.presence), stop.clone());
    let sign_in_task = match (&config.smtp, &config.server_url) {
        (Some(smtp), Some(server_url)) => {
            let mailer = SmtpMailer::new(smtp)?;
            tracing::info!(host = %smtp.host, port = smtp.port, "Email on");
            Some(state.with_mail(Arc::new(Mail::new(Arc::new(mailer), server_url.clone()))))
        }
        _ => None,
    };
    let public = match &config.public {
        Some(public) => {
            let listener = TcpListener::bind(public.listen).await?;
            tracing::info!(listen = %public.listen, "Serving public links");
            let stopped = stop.clone();
            let serving = axum::serve(
                listener,
                public_router(state.clone()).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { stopped.cancelled().await });
            Some(tokio::spawn(serving.into_future()))
        }
        None => None,
    };
    let listener = TcpListener::bind(config.listen).await?;
    tracing::info!(listen = %config.listen, "Serving");
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // Event and MCP streams never end on their own, so they would hold the shutdown open.
        events.close();
        stop.cancel();
    })
    .await?;
    if let Some(public) = public {
        match public.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "The public listener stopped badly"),
            Err(error) => tracing::warn!(%error, "The public listener stopped badly"),
        }
    }
    tracing::info!("Stopping");
    if let Err(error) = sweeper.await {
        tracing::warn!(%error, "Presence sweeper stopped badly");
    }
    // The router is gone, so the queue drains: sign-ins already asked for still go out.
    if let Some(task) = sign_in_task
        && tokio::time::timeout(MAIL_DRAIN, task).await.is_err()
    {
        tracing::warn!("Stopped before every queued sign-in email went out");
    }
    if let Some(worker) = github_worker {
        worker.stop().await;
    }
    vaults.shutdown().await;
    Ok(())
}

// The admin's GitHub mirror at `<their vault>/.cortex/github.db` and its refresh worker,
// each on its own connection; logged and left off if it can't start.
async fn start_github(
    config: &GitHubConfig,
    directory: &Directory,
    vaults: &VaultHost,
) -> Option<(Arc<ServerGitHub>, GitHubWorker)> {
    let admin = match directory.users() {
        Ok(users) => users.into_iter().find(|user| user.admin),
        Err(error) => {
            tracing::error!(%error, "GitHub mirror off: couldn't read the users");
            return None;
        }
    };
    let Some(vault) = admin.and_then(|admin| vaults.get(&admin.vault_id)) else {
        tracing::warn!("GitHub mirror off: no admin vault is open");
        return None;
    };
    let db = vault.root.join(".cortex").join("github.db");
    let open = || {
        let token = config.token.clone();
        let db = db.clone();
        move || -> github_sync::Result<Mirror> {
            let api = HttpApi::new(&token).map_err(ApiError::from)?;
            Mirror::open(&db, Some(Box::new(api)))
        }
    };
    // One after the other, so the second finds the schema made.
    let started = match MirrorThread::start(open()).await {
        Ok(tools) => MirrorThread::start(open())
            .await
            .map(|worker| (tools, worker)),
        Err(error) => Err(error),
    };
    let (tools, worker) = match started {
        Ok(threads) => threads,
        Err(error) => {
            tracing::error!(%error, "GitHub mirror off");
            return None;
        }
    };
    let owner = &vault.owner.name;
    let github = ServerGitHub::new(owner, tools, config.agent_repos.clone());
    let worker = GitHubWorker::start(GitHubWorkerContext {
        mirror: worker,
        vault: Arc::clone(&vault.service),
        owner: owner.clone(),
        allowlist: config.agent_repos.clone(),
        every: REFRESH_EVERY,
    });
    tracing::info!(agent_repos = config.agent_repos.len(), "GitHub mirror on");
    Some((Arc::new(github), worker))
}

// Drops stale presence every few seconds until `stop`.
fn sweep_presence(presence: Arc<Presence>, stop: CancellationToken) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(PRESENCE_SWEEP);
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                _ = every.tick() => presence.sweep(),
            }
        }
    })
}

async fn shutdown_signal() {
    let interrupt = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "Can't listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "Can't listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}
