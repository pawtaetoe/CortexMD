// Settings from the environment (docs/05 §2, Config Keys) and the `/data` layout.

use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use thiserror::Error;
use vault_core::RepoName;

use crate::domain::client_ip::TrustedProxy;

const DEFAULT_DATA_DIR: &str = "/data";
const DEFAULT_LISTEN: &str = "0.0.0.0:8080";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("CORTEX_TRUSTED_PROXY must be cloudflare or caddy, or unset")]
    TrustedProxy,
    #[error("CORTEX_LISTEN must be an address and port, like 0.0.0.0:8080")]
    Listen,
    #[error("GITHUB_AGENT_REPOS must list owner/repo names separated by commas; {0:?} isn't one")]
    AgentRepos(String),
}

#[derive(Clone, Debug)]
pub struct Config {
    pub data: DataDir,
    // The main listener (docs/02 §1, Two Listeners).
    pub listen: SocketAddr,
    pub trusted_proxy: TrustedProxy,
    // The backup deploy key, mounted read-only (docs/02 §5, Off-Site Backup).
    pub backup_key: Option<PathBuf>,
    pub github: Option<GitHubConfig>,
}

// The admin's GitHub mirror for their agents (docs/04 §2, §4), on with a token.
#[derive(Clone)]
pub struct GitHubConfig {
    // GITHUB_SERVER_TOKEN: never logged or printed, so `Debug` leaves it out.
    pub token: String,
    // GITHUB_AGENT_REPOS: the repositories agents may write to.
    pub agent_repos: Vec<RepoName>,
}

impl GitHubConfig {
    // From the two variables' values; none without a token. Every allowlist entry must
    // be `owner/repo`, set or not, so a typo stops the start.
    pub fn parse(
        token: Option<String>,
        agent_repos: Option<&str>,
    ) -> Result<Option<Self>, ConfigError> {
        let agent_repos = match agent_repos {
            Some(list) => parse_repos(list)?,
            None => Vec::new(),
        };
        Ok(token.map(|token| Self { token, agent_repos }))
    }
}

impl fmt::Debug for GitHubConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubConfig")
            .field("token", &"<redacted>")
            .field("agent_repos", &self.agent_repos)
            .finish()
    }
}

// Comma-separated `owner/repo` names; blank entries are skipped.
fn parse_repos(list: &str) -> Result<Vec<RepoName>, ConfigError> {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| RepoName::parse(entry).ok_or_else(|| ConfigError::AgentRepos(entry.into())))
        .collect()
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
            github: GitHubConfig::parse(
                var("GITHUB_SERVER_TOKEN").map(|token| token.trim().to_owned()),
                var("GITHUB_AGENT_REPOS").as_deref(),
            )?,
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

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "github_pat_secret";

    fn token() -> Option<String> {
        Some(TOKEN.to_owned())
    }

    #[test]
    fn a_token_turns_the_mirror_on_with_its_allowlist() {
        let github = GitHubConfig::parse(token(), Some(" o/r , O2/r.2,,"))
            .unwrap()
            .unwrap();
        assert_eq!(github.token, TOKEN);
        let names: Vec<&str> = github.agent_repos.iter().map(RepoName::as_str).collect();
        assert_eq!(names, ["o/r", "O2/r.2"]);

        let no_list = GitHubConfig::parse(token(), None).unwrap().unwrap();
        assert!(no_list.agent_repos.is_empty());
    }

    #[test]
    fn without_a_token_there_is_no_mirror() {
        assert!(GitHubConfig::parse(None, Some("o/r")).unwrap().is_none());
        assert!(GitHubConfig::parse(None, None).unwrap().is_none());
    }

    #[test]
    fn an_invalid_allowlist_entry_stops_the_start_and_names_it() {
        for (list, bad) in [("o/r,nope", "nope"), ("o/r/x", "o/r/x"), ("o/r#1", "o/r#1")] {
            let error = GitHubConfig::parse(token(), Some(list)).unwrap_err();
            assert!(
                matches!(&error, ConfigError::AgentRepos(entry) if entry == bad),
                "{list}"
            );
            assert!(error.to_string().contains("GITHUB_AGENT_REPOS"));
        }
        // Checked even without a token, so a typo isn't found only once one is set.
        assert!(GitHubConfig::parse(None, Some("nope")).is_err());
    }

    #[test]
    fn debug_output_never_shows_the_token() {
        let github = GitHubConfig::parse(token(), Some("o/r")).unwrap();
        let config = Config {
            data: DataDir::new("/data"),
            listen: DEFAULT_LISTEN.parse().unwrap(),
            trusted_proxy: TrustedProxy::None,
            backup_key: None,
            github,
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains(TOKEN), "{printed}");
        assert!(printed.contains("o/r"), "{printed}");
    }
}
