// Settings → Agent access → Connect Claude Code: makes an agent token on the signed-in server
// and gives Claude Code that server's `/mcp` with it, for all the user's projects.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::{Host, Url};
use vault_core::ErrorCode;

use crate::App;
use crate::account_commands::{create_agent_token, revoke_agent_token, session};
use crate::agent_endpoint::{AgentAccess, mcp_server};
use crate::claude_cli::{ClaudeCli, inside_a_session};
use crate::commands::{CommandError, CommandResult};
use crate::server_link::ServerLink;

const NOT_INSTALLED: &str = "Claude Code isn’t installed on this computer, or CortexMD couldn’t find it. Install it, then try again.";
const INSIDE_A_SESSION: &str = "CortexMD was started from inside Claude Code, which then refuses this change. Quit CortexMD, open it from your app menu, then try again.";
const ALREADY_CONNECTING: &str = "Claude Code is already being connected. Wait a moment.";
const NOT_OURS: &str = "Claude Code already has a server named “cortexmd” that CortexMD didn’t add, so it was left as it is. To replace it, run “claude mcp remove --scope user cortexmd”, then try again.";
const SETTINGS_UNREADABLE: &str = "Couldn’t read Claude Code’s settings, so nothing was changed. Start Claude Code once to check them, then try again.";
const REFUSED_CHANGE: &str =
    "Claude Code didn’t take the connection. Update Claude Code, then try again.";
const ENTRY_LOST: &str =
    "Claude Code’s earlier CortexMD connection was removed and couldn’t be put back.";
const NEW_TOKEN_KEPT: &str =
    "The token made for it couldn’t be revoked either: revoke it under Agent tokens.";

// The token the button made last, to revoke when it makes another; never its secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeToken {
    pub server: String,
    pub user: String,
    pub id: String,
}

// `old_token_kept`: the token an earlier press made still works, as it couldn't be revoked.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeConnected {
    pub old_token_kept: bool,
}

impl App {
    // `device_name` tells this computer's token from others under Agent tokens.
    pub async fn connect_claude_code(&self, device_name: String) -> CommandResult<ClaudeConnected> {
        if inside_a_session() {
            return Err(CommandError::new(ErrorCode::PolicyDenied, INSIDE_A_SESSION));
        }
        let claude = self.paths.home.as_deref().and_then(ClaudeCli::find);
        connect(&self.server, &self.agents, claude, &device_name).await
    }
}

async fn connect(
    link: &ServerLink,
    agents: &AgentAccess,
    claude: Option<ClaudeCli>,
    device_name: &str,
) -> CommandResult<ClaudeConnected> {
    let _connecting = agents
        .connecting
        .try_lock()
        .map_err(|_| CommandError::new(ErrorCode::Busy, ALREADY_CONNECTING))?;
    let session = session(link).await?;
    let claude = claude.ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_INSTALLED))?;
    let before = agents.claude_token().await;
    let entry = claude.entry().await.map_err(|error| {
        eprintln!("Couldn't read Claude Code's settings: {error}");
        CommandError::new(ErrorCode::Internal, SETTINGS_UNREADABLE)
    })?;
    let servers = [
        Some(session.url.as_str()),
        before.as_ref().map(|token| token.server.as_str()),
    ];
    if entry
        .as_ref()
        .is_some_and(|entry| !is_ours(entry, &servers))
    {
        return Err(CommandError::new(ErrorCode::AlreadyExists, NOT_OURS));
    }

    let name = format!("Claude Code on {}", device_name.trim());
    let made = create_agent_token(link, &session, &name).await?;
    let server = mcp_server(&format!("{}/mcp", session.url), &made.token);
    if let Err(error) = replace(&claude, entry.as_ref(), &server).await {
        return Err(match revoke_agent_token(link, &session, &made.id).await {
            Ok(()) => error,
            Err(_) => CommandError::new(
                error.code(),
                format!("{} {NEW_TOKEN_KEPT}", error.message().unwrap_or_default()),
            ),
        });
    }

    let token = ClaudeToken {
        server: session.url.clone(),
        user: session.user.clone(),
        id: made.id,
    };
    if let Err(error) = agents.set_claude_token(token).await {
        // Connected all the same; the next press just can't revoke this one.
        eprintln!("Couldn't note which token Claude Code uses: {error}");
    }
    let old_token_kept = match before {
        None => false,
        Some(old) if old.server == session.url && old.user == session.user => {
            match revoke_agent_token(link, &session, &old.id).await {
                Ok(()) => false,
                Err(error) => error.code() != ErrorCode::NotFound,
            }
        }
        // Only the server and account it came from can revoke it.
        Some(_) => true,
    };
    Ok(ClaudeConnected { old_token_kept })
}

// Whether CortexMD wrote this entry: this computer's own endpoint, or `/mcp` on one of `servers`.
fn is_ours(entry: &Value, servers: &[Option<&str>]) -> bool {
    let Some(text) = entry["url"].as_str() else {
        return false;
    };
    let on_a_server = servers
        .iter()
        .flatten()
        .any(|server| text.strip_prefix(server) == Some("/mcp"));
    let on_this_computer = Url::parse(text).is_ok_and(|url| {
        let loopback = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(name)) => name == "localhost",
            None => false,
        };
        loopback && url.path() == "/mcp"
    });
    on_a_server || on_this_computer
}

// Puts `server` in place of `old`, which goes back if Claude Code refuses the new one.
async fn replace(claude: &ClaudeCli, old: Option<&Value>, server: &Value) -> CommandResult<()> {
    let refused = |error: std::io::Error| {
        eprintln!("Claude Code didn't take the connection: {error}");
        CommandError::new(ErrorCode::Internal, REFUSED_CHANGE)
    };
    if old.is_some() {
        claude.remove().await.map_err(refused)?;
    }
    let Err(error) = claude.add(server).await else {
        return Ok(());
    };
    let error = refused(error);
    if let Some(old) = old
        && let Err(lost) = claude.add(old).await
    {
        eprintln!("Couldn't put Claude Code's earlier connection back: {lost}");
        return Err(error.led_by(ENTRY_LOST));
    }
    Err(error)
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::Path as RoutePath;
    use axum::http::StatusCode;
    use axum::routing::{delete, post};
    use serde_json::json;

    use super::*;
    use crate::agent_endpoint::tests::idle_access;
    use crate::agent_token::tests::MemoryStore;
    use crate::claude_cli::tests::{calls, fake};
    use crate::server_api::tests::serve;
    use crate::server_link::tests::{stub_sign_in, with_stub_sign_in};

    // A signed-in app beside a stand-in server and a stand-in Claude Code in `dir`.
    struct Setup {
        link: ServerLink,
        agents: AgentAccess,
        url: String,
        dir: tempfile::TempDir,
        made: Arc<Mutex<Vec<String>>>,
        revoked: Arc<Mutex<Vec<String>>>,
    }

    impl Setup {
        // `revoking` is how the server answers a revoke.
        async fn new(revoking: StatusCode) -> Self {
            let made = Arc::new(Mutex::new(Vec::new()));
            let revoked = Arc::new(Mutex::new(Vec::new()));
            let (names, ids) = (Arc::clone(&made), Arc::clone(&revoked));
            let routes = Router::new()
                .route(
                    "/api/v1/agent-tokens",
                    post(move |axum::Json(body): axum::Json<Value>| async move {
                        let mut names = names.lock().unwrap();
                        names.push(body["name"].as_str().unwrap().to_owned());
                        let id = format!("t{}", names.len());
                        let token = format!("secret-{id}");
                        axum::Json(json!({ "id": id, "name": body["name"], "token": token }))
                    }),
                )
                .route(
                    "/api/v1/agent-tokens/{id}",
                    delete(move |RoutePath(id): RoutePath<String>| async move {
                        ids.lock().unwrap().push(id);
                        revoking
                    }),
                );
            let (url, _) = serve(with_stub_sign_in(routes)).await;
            let dir = tempfile::tempdir().unwrap();
            let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
            stub_sign_in(&link, &url).await;
            Self {
                link,
                agents: idle_access(dir.path()),
                url,
                dir,
                made,
                revoked,
            }
        }

        fn home(&self) -> &Path {
            self.dir.path()
        }

        async fn connect(&self) -> CommandResult<ClaudeConnected> {
            connect(&self.link, &self.agents, Some(fake(self.home())), "desk").await
        }

        async fn entry(&self) -> Option<Value> {
            fake(self.home()).entry().await.unwrap()
        }

        fn revoked(&self) -> Vec<String> {
            self.revoked.lock().unwrap().clone()
        }
    }

    fn entry_for(url: &str, token: &str) -> Value {
        json!({
            "type": "http",
            "url": format!("{url}/mcp"),
            "headers": { "Authorization": format!("Bearer {token}") },
        })
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn connecting_adds_the_server_and_again_replaces_and_revokes_the_old_token() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        let connected = setup.connect().await.unwrap();
        assert!(!connected.old_token_kept);
        assert_eq!(*setup.made.lock().unwrap(), ["Claude Code on desk"]);
        assert_eq!(
            setup.entry().await,
            Some(entry_for(&setup.url, "secret-t1"))
        );
        assert!(setup.revoked().is_empty());

        let connected = setup.connect().await.unwrap();
        assert!(!connected.old_token_kept);
        assert_eq!(
            setup.entry().await,
            Some(entry_for(&setup.url, "secret-t2"))
        );
        assert_eq!(setup.revoked(), ["t1"]);
        // The kept note holds the id, never the secret.
        let kept = std::fs::read_to_string(setup.home().join("agent-access.json")).unwrap();
        assert!(kept.contains("t2") && !kept.contains("secret"), "{kept}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn this_computers_own_endpoint_is_replaced() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        let local = entry_for("http://127.0.0.1:47700", "local");
        fake(setup.home()).add(&local).await.unwrap();
        setup.connect().await.unwrap();
        assert_eq!(
            setup.entry().await,
            Some(entry_for(&setup.url, "secret-t1"))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_someone_else_added_is_left_and_no_token_is_made() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        let theirs = entry_for("https://other.example.com", "theirs");
        fake(setup.home()).add(&theirs).await.unwrap();
        let error = setup.connect().await.unwrap_err();
        assert_eq!(error.message(), Some(NOT_OURS));
        assert_eq!(setup.entry().await, Some(theirs));
        assert!(setup.made.lock().unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_refused_change_puts_the_old_entry_back_and_revokes_the_new_token() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        setup.connect().await.unwrap();
        std::fs::write(setup.home().join("refuse-add"), "").unwrap();
        let error = setup.connect().await.unwrap_err();
        assert_eq!(error.message(), Some(REFUSED_CHANGE));
        assert_eq!(
            setup.entry().await,
            Some(entry_for(&setup.url, "secret-t1"))
        );
        assert_eq!(setup.revoked(), ["t2"]);
        // The first token is still the one to revoke next time.
        setup.connect().await.unwrap();
        assert_eq!(setup.revoked(), ["t2", "t1"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_token_that_cant_be_revoked_is_said() {
        let setup = Setup::new(StatusCode::INTERNAL_SERVER_ERROR).await;
        setup.connect().await.unwrap();
        assert!(setup.connect().await.unwrap().old_token_kept);
        std::fs::write(setup.home().join("refuse-add"), "").unwrap();
        let error = setup.connect().await.unwrap_err();
        assert!(error.message().unwrap().ends_with(NEW_TOKEN_KEPT));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_claude_code_or_a_sign_in_nothing_is_made() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        let error = connect(&setup.link, &setup.agents, None, "desk")
            .await
            .unwrap_err();
        assert_eq!(error.message(), Some(NOT_INSTALLED));
        assert!(setup.made.lock().unwrap().is_empty());

        setup.link.sign_out().await.unwrap();
        let error = setup.connect().await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
        assert!(calls(setup.home()).is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_press_while_connecting_is_refused() {
        let setup = Setup::new(StatusCode::NO_CONTENT).await;
        let _first = setup.agents.connecting.lock().await;
        let error = setup.connect().await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::Busy);
    }

    #[test]
    fn only_our_own_addresses_count_as_ours() {
        let servers = [Some("https://notes.example.com"), None];
        for (url, ours) in [
            ("https://notes.example.com/mcp", true),
            ("http://localhost:47700/mcp", true),
            ("http://[::1]:5000/mcp", true),
            ("http://127.0.0.1:47700/other", false),
            ("https://notes.example.com.evil.test/mcp", false),
            ("https://127.0.0.1.evil.test/mcp", false),
            ("", false),
        ] {
            assert_eq!(is_ours(&json!({ "url": url }), &servers), ours, "{url}");
        }
        assert!(!is_ours(&json!({ "command": "cortexmd" }), &servers));
    }
}
