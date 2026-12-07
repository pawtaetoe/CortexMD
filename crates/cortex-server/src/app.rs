// `cortex-server serve`: opens the directory and every vault, serves the main listener
// until SIGTERM or Ctrl-C, then lets the Git workers commit what is pending.

use std::error::Error;
use std::fs;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::domain::directory::Directory;
use crate::domain::events::EventBus;
use crate::domain::git::Git;
use crate::domain::git_worker::WorkerSettings;
use crate::domain::vault_host::VaultHost;
use crate::http::{AppState, router};

pub async fn serve(config: Config) -> Result<(), Box<dyn Error>> {
    let data = &config.data;
    fs::create_dir_all(data.root())?;
    if let Some(ssh) = data.known_hosts().parent() {
        fs::create_dir_all(ssh)?;
    }
    let directory = Arc::new(Directory::open(&data.server_db())?);
    if directory.users()?.is_empty() {
        tracing::warn!("No users yet: run `cortex-server init --admin <name> --email <email>`");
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
    let stop = CancellationToken::new();
    let state = AppState::new(
        directory,
        Arc::clone(&vaults),
        events.clone(),
        git,
        config.trusted_proxy,
        stop.clone(),
    );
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
    tracing::info!("Stopping");
    vaults.shutdown().await;
    Ok(())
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
