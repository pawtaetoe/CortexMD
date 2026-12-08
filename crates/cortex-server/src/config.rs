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
const DEFAULT_PUBLIC_LISTEN: &str = "0.0.0.0:8081";
const DEFAULT_WEBVIEW_DIR: &str = "/app/webview";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("CORTEX_TRUSTED_PROXY must be cloudflare or caddy, or unset")]
    TrustedProxy,
    #[error("CORTEX_LISTEN must be an address and port, like 0.0.0.0:8080")]
    Listen,
    #[error("GITHUB_AGENT_REPOS must list owner/repo names separated by commas; {0:?} isn't one")]
    AgentRepos(String),
    #[error("with any SMTP_ setting, SMTP_HOST and SMTP_FROM are needed too")]
    SmtpIncomplete,
    #[error("SMTP_PORT must be a port number, like 465 or 587")]
    SmtpPort,
    #[error("SMTP_USER and SMTP_PASSWORD go together; set both or neither")]
    SmtpCredentials,
    #[error("set SMTP_PASSWORD or SMTP_PASSWORD_FILE, not both")]
    SmtpPasswordTwice,
    #[error("can't read SMTP_PASSWORD_FILE: {0}")]
    SmtpPasswordFile(std::io::Error),
    #[error("CORTEX_SERVER_URL is needed with SMTP, as emailed links point to it")]
    ServerUrlMissing,
    #[error(
        "CORTEX_SERVER_URL must be an http:// or https:// address, like https://notes.example.com"
    )]
    ServerUrl,
    #[error("CORTEX_PUBLIC_LINKS must be true or false")]
    PublicLinks,
    #[error("CORTEX_PUBLIC_URL is needed with public links, as every link points to it")]
    PublicUrlMissing,
    #[error("CORTEX_PUBLIC_URL must be an https:// address, like https://notes.example.com")]
    PublicUrl,
    #[error("CORTEX_PUBLIC_PROXY must be cloudflare or caddy, or unset")]
    PublicProxy,
    #[error("CORTEX_PUBLIC_LISTEN must be an address and port, like 0.0.0.0:8081")]
    PublicListen,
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
    // CORTEX_SERVER_URL: the main listener as clients reach it, put in emailed links.
    pub server_url: Option<String>,
    pub smtp: Option<SmtpConfig>,
    // With CORTEX_PUBLIC_LINKS=true: public links and their listener.
    pub public: Option<PublicConfig>,
}

// The public listener for page links (docs/02 §1, Two Listeners; docs/05 §2).
#[derive(Clone, Debug)]
pub struct PublicConfig {
    // CORTEX_PUBLIC_URL, without a trailing `/`.
    pub url: String,
    pub listen: SocketAddr,
    pub proxy: TrustedProxy,
    // The web view's built files (CORTEX_WEBVIEW_DIR).
    pub webview_dir: PathBuf,
}

impl PublicConfig {
    pub fn parse(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, ConfigError> {
        let on = match var("CORTEX_PUBLIC_LINKS").as_deref().map(str::trim) {
            None | Some("false") => false,
            Some("true") => true,
            Some(_) => return Err(ConfigError::PublicLinks),
        };
        if !on {
            return Ok(None);
        }
        let url = var("CORTEX_PUBLIC_URL").ok_or(ConfigError::PublicUrlMissing)?;
        let url = match parse_server_url(Some(&url), false) {
            Ok(Some(url)) if url.starts_with("https://") => url,
            _ => return Err(ConfigError::PublicUrl),
        };
        Ok(Some(Self {
            url,
            listen: var("CORTEX_PUBLIC_LISTEN")
                .unwrap_or_else(|| DEFAULT_PUBLIC_LISTEN.to_owned())
                .parse()
                .map_err(|_| ConfigError::PublicListen)?,
            proxy: TrustedProxy::parse(var("CORTEX_PUBLIC_PROXY").as_deref())
                .ok_or(ConfigError::PublicProxy)?,
            webview_dir: var("CORTEX_WEBVIEW_DIR")
                .unwrap_or_else(|| DEFAULT_WEBVIEW_DIR.to_owned())
                .into(),
        }))
    }
}

// The mail server for invites and sign-in links (docs/06 §3), over TLS only: implicit on
// port 465, STARTTLS on any other.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    // SMTP_USER and SMTP_PASSWORD; the password is never logged, so `Debug` leaves it out.
    pub credentials: Option<(String, String)>,
    // SMTP_FROM: an address, or `Name <address>`.
    pub from: String,
}

impl fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field(
                "credentials",
                &self
                    .credentials
                    .as_ref()
                    .map(|(user, _)| (user, "<redacted>")),
            )
            .field("from", &self.from)
            .finish()
    }
}

// SMTP's submission port, with STARTTLS, when SMTP_PORT is unset.
const DEFAULT_SMTP_PORT: u16 = 587;

impl SmtpConfig {
    // From the SMTP_ variables (`var` reads one, blank as unset); none if none is set.
    // The password comes from SMTP_PASSWORD or the file SMTP_PASSWORD_FILE names, as
    // Docker secrets are mounted.
    pub fn parse(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, ConfigError> {
        let password = match (var("SMTP_PASSWORD"), var("SMTP_PASSWORD_FILE")) {
            (Some(_), Some(_)) => return Err(ConfigError::SmtpPasswordTwice),
            (Some(password), None) => Some(password),
            (None, Some(path)) => Some(
                std::fs::read_to_string(path.trim())
                    .map_err(ConfigError::SmtpPasswordFile)?
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
            ),
            (None, None) => None,
        };
        let host = var("SMTP_HOST").map(|host| host.trim().to_owned());
        let port = var("SMTP_PORT");
        let user = var("SMTP_USER").map(|user| user.trim().to_owned());
        let from = var("SMTP_FROM").map(|from| from.trim().to_owned());
        if host.is_none()
            && port.is_none()
            && user.is_none()
            && from.is_none()
            && password.is_none()
        {
            return Ok(None);
        }
        let (Some(host), Some(from)) = (host, from) else {
            return Err(ConfigError::SmtpIncomplete);
        };
        let port = match port {
            Some(port) => port.trim().parse().map_err(|_| ConfigError::SmtpPort)?,
            None => DEFAULT_SMTP_PORT,
        };
        let credentials = match (user, password) {
            (Some(user), Some(password)) => Some((user, password)),
            (None, None) => None,
            _ => return Err(ConfigError::SmtpCredentials),
        };
        Ok(Some(Self {
            host,
            port,
            credentials,
            from,
        }))
    }
}

// CORTEX_SERVER_URL as links carry it: an http(s) address without a trailing `/`. Needed
// when SMTP is set.
fn parse_server_url(url: Option<&str>, smtp: bool) -> Result<Option<String>, ConfigError> {
    let Some(url) = url.map(str::trim) else {
        return if smtp {
            Err(ConfigError::ServerUrlMissing)
        } else {
            Ok(None)
        };
    };
    let host = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(ConfigError::ServerUrl)?;
    let valid = !host.is_empty()
        && !host.starts_with('/')
        && !url
            .chars()
            .any(|char| char.is_whitespace() || char.is_control());
    if valid {
        Ok(Some(url.trim_end_matches('/').to_owned()))
    } else {
        Err(ConfigError::ServerUrl)
    }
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
        let smtp = SmtpConfig::parse(var)?;
        Ok(Self {
            public: PublicConfig::parse(var)?,
            server_url: parse_server_url(var("CORTEX_SERVER_URL").as_deref(), smtp.is_some())?,
            smtp,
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

    // The key link codes are hashed with, kept outside `server.db` (docs/05 §2).
    pub fn link_key(&self) -> PathBuf {
        self.root.join("keys").join("link.key")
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
            server_url: None,
            smtp: SmtpConfig::parse(vars(&FULL_SMTP)).unwrap(),
            public: None,
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains(TOKEN), "{printed}");
        assert!(!printed.contains("smtp-secret"), "{printed}");
        assert!(printed.contains("o/r"), "{printed}");
        assert!(printed.contains("mailer"), "{printed}");
    }

    const FULL_SMTP: [(&str, &str); 5] = [
        ("SMTP_HOST", "smtp.example.com"),
        ("SMTP_PORT", "465"),
        ("SMTP_USER", "mailer"),
        ("SMTP_PASSWORD", "smtp-secret"),
        ("SMTP_FROM", "CortexMD <notes@example.com>"),
    ];

    fn vars<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn no_smtp_setting_means_no_mail() {
        assert!(SmtpConfig::parse(vars(&[])).unwrap().is_none());
    }

    #[test]
    fn full_smtp_settings_parse() {
        let smtp = SmtpConfig::parse(vars(&FULL_SMTP)).unwrap().unwrap();
        assert_eq!(smtp.host, "smtp.example.com");
        assert_eq!(smtp.port, 465);
        assert_eq!(
            smtp.credentials,
            Some(("mailer".to_owned(), "smtp-secret".to_owned())),
        );
        assert_eq!(smtp.from, "CortexMD <notes@example.com>");
    }

    #[test]
    fn host_and_from_alone_use_starttls_without_login() {
        let smtp = SmtpConfig::parse(vars(&[
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_FROM", "notes@example.com"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(smtp.port, 587);
        assert!(smtp.credentials.is_none());
    }

    #[test]
    fn any_smtp_setting_needs_host_and_from() {
        for missing in ["SMTP_HOST", "SMTP_FROM"] {
            let set: Vec<_> = FULL_SMTP
                .into_iter()
                .filter(|(key, _)| *key != missing)
                .collect();
            assert!(
                matches!(
                    SmtpConfig::parse(vars(&set)),
                    Err(ConfigError::SmtpIncomplete)
                ),
                "{missing}"
            );
        }
    }

    #[test]
    fn a_user_without_a_password_is_refused() {
        let set: Vec<_> = FULL_SMTP
            .into_iter()
            .filter(|(key, _)| *key != "SMTP_PASSWORD")
            .collect();
        assert!(matches!(
            SmtpConfig::parse(vars(&set)),
            Err(ConfigError::SmtpCredentials)
        ));
    }

    #[test]
    fn a_bad_port_is_refused() {
        let mut set = FULL_SMTP;
        set[1] = ("SMTP_PORT", "smtps");
        assert!(matches!(
            SmtpConfig::parse(vars(&set)),
            Err(ConfigError::SmtpPort)
        ));
    }

    #[test]
    fn the_password_can_come_from_a_secret_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("smtp_password");
        std::fs::write(&file, "from-file\n").unwrap();
        let path = file.to_str().unwrap();
        let mut set: Vec<_> = FULL_SMTP
            .into_iter()
            .filter(|(key, _)| *key != "SMTP_PASSWORD")
            .collect();
        set.push(("SMTP_PASSWORD_FILE", path));
        let smtp = SmtpConfig::parse(vars(&set)).unwrap().unwrap();
        assert_eq!(smtp.credentials.unwrap().1, "from-file");

        set.push(("SMTP_PASSWORD", "too"));
        assert!(matches!(
            SmtpConfig::parse(vars(&set)),
            Err(ConfigError::SmtpPasswordTwice)
        ));
    }

    #[test]
    fn public_links_stay_off_unless_turned_on_with_an_https_url() {
        assert!(PublicConfig::parse(vars(&[])).unwrap().is_none());
        assert!(
            PublicConfig::parse(vars(&[("CORTEX_PUBLIC_LINKS", "false")]))
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            PublicConfig::parse(vars(&[("CORTEX_PUBLIC_LINKS", "yes")])),
            Err(ConfigError::PublicLinks)
        ));
        assert!(matches!(
            PublicConfig::parse(vars(&[("CORTEX_PUBLIC_LINKS", "true")])),
            Err(ConfigError::PublicUrlMissing)
        ));
        let on = [
            ("CORTEX_PUBLIC_LINKS", "true"),
            ("CORTEX_PUBLIC_URL", "http://notes.example.com"),
        ];
        assert!(matches!(
            PublicConfig::parse(vars(&on)),
            Err(ConfigError::PublicUrl)
        ));
        let on = [
            ("CORTEX_PUBLIC_LINKS", "true"),
            ("CORTEX_PUBLIC_URL", "https://notes.example.com/"),
            ("CORTEX_PUBLIC_PROXY", "cloudflare"),
        ];
        let public = PublicConfig::parse(vars(&on)).unwrap().unwrap();
        assert_eq!(public.url, "https://notes.example.com");
        assert_eq!(public.listen, DEFAULT_PUBLIC_LISTEN.parse().unwrap());
        assert_eq!(public.proxy, TrustedProxy::Cloudflare);
        assert_eq!(public.webview_dir, PathBuf::from(DEFAULT_WEBVIEW_DIR));
    }

    #[test]
    fn the_server_url_is_needed_with_smtp_and_must_be_http() {
        assert_eq!(parse_server_url(None, false).unwrap(), None);
        assert!(matches!(
            parse_server_url(None, true),
            Err(ConfigError::ServerUrlMissing)
        ));
        assert_eq!(
            parse_server_url(Some(" https://notes.example.com/ "), true).unwrap(),
            Some("https://notes.example.com".to_owned()),
        );
        assert_eq!(
            parse_server_url(Some("http://100.64.0.1:8080"), false).unwrap(),
            Some("http://100.64.0.1:8080".to_owned()),
        );
        for bad in [
            "notes.example.com",
            "https://",
            "ftp://x.y",
            "https://a b.c",
        ] {
            assert!(
                matches!(
                    parse_server_url(Some(bad), false),
                    Err(ConfigError::ServerUrl)
                ),
                "{bad}"
            );
        }
    }
}
