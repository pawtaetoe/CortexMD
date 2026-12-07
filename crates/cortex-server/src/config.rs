// Settings from the environment (docs/05 §2, Config Keys) and the `/data` layout.

use std::env;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::domain::client_ip::TrustedProxy;

const DEFAULT_DATA_DIR: &str = "/data";
const DEFAULT_LISTEN: &str = "0.0.0.0:8080";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("CORTEX_TRUSTED_PROXY must be cloudflare or caddy, or unset")]
    TrustedProxy,
    #[error("CORTEX_LISTEN must be an address and port, like 0.0.0.0:8080")]
    Listen,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub data: DataDir,
    // The main listener (docs/02 §1, Two Listeners).
    pub listen: SocketAddr,
    pub trusted_proxy: TrustedProxy,
    // The backup deploy key, mounted read-only (docs/02 §5, Off-Site Backup).
    pub backup_key: Option<PathBuf>,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let var = |name: &str| env::var(name).ok().filter(|value| !value.trim().is_empty());
        Ok(Self {
            data: DataDir::new(var("CORTEX_DATA_DIR").unwrap_or_else(|| DEFAULT_DATA_DIR.into())),
            listen: var("CORTEX_LISTEN")
                .unwrap_or_else(|| DEFAULT_LISTEN.to_owned())
                .parse()
                .map_err(|_| ConfigError::Listen)?,
            trusted_proxy: TrustedProxy::parse(var("CORTEX_TRUSTED_PROXY").as_deref())
                .ok_or(ConfigError::TrustedProxy)?,
            backup_key: var("CORTEX_BACKUP_KEY").map(PathBuf::from),
        })
    }
}

// Where everything under `/data` lives.
#[derive(Clone, Debug)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn server_db(&self) -> PathBuf {
        self.root.join("server.db")
    }

    pub fn vault_root(&self, vault_id: &str) -> PathBuf {
        self.root.join("vaults").join(vault_id)
    }

    // A read-only vault's index (docs/05 §3), outside the vault it can't write to.
    pub fn index_cache(&self, vault_id: &str) -> PathBuf {
        self.root
            .join("cache")
            .join("read-only-indexes")
            .join(vault_id)
    }

    // SSH hosts the backup push has met, kept across restarts.
    pub fn known_hosts(&self) -> PathBuf {
        self.root.join("ssh").join("known_hosts")
    }
}
