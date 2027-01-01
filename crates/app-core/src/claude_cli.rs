// Claude Code's own command, `claude`, as far as Settings → Agent access needs it: finding it,
// reading its user-wide `cortexmd` server, and adding or removing that server.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub(crate) const SERVER_NAME: &str = "cortexmd";
const SETTINGS_FILE: &str = ".claude.json";
const TIME_LIMIT: Duration = Duration::from_secs(30);
#[cfg(windows)]
const PROGRAMS: &[&str] = &["claude.exe", "claude.cmd"];
#[cfg(not(windows))]
const PROGRAMS: &[&str] = &["claude"];
// Where installers put it under the home folder; an app menu's PATH often lacks these.
const HOME_FOLDERS: &[&str] = &[
    ".local/bin",
    ".claude/local",
    ".npm-global/bin",
    ".bun/bin",
    ".volta/bin",
    "AppData/Roaming/npm",
];
#[cfg(not(windows))]
const SYSTEM_FOLDERS: &[&str] = &["/usr/local/bin", "/opt/homebrew/bin"];
#[cfg(windows)]
const SYSTEM_FOLDERS: &[&str] = &[];

// Claude Code refuses server changes read from stdin inside one of its own sessions.
pub(crate) fn inside_a_session() -> bool {
    std::env::var_os("CLAUDECODE").is_some()
}

pub(crate) struct ClaudeCli {
    program: PathBuf,
    home: PathBuf,
    settings: PathBuf,
    path: OsString,
}

impl ClaudeCli {
    // None when Claude Code isn't installed.
    pub(crate) fn find(home: &Path) -> Option<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let settings = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map_or_else(|| home.to_path_buf(), PathBuf::from)
            .join(SETTINGS_FILE);
        Self::find_in(home, settings, path)
    }

    fn find_in(home: &Path, settings: PathBuf, path: OsString) -> Option<Self> {
        let program = std::env::split_paths(&path)
            .filter(|folder| folder.is_absolute())
            .chain(HOME_FOLDERS.iter().map(|folder| home.join(folder)))
            .chain(SYSTEM_FOLDERS.iter().map(PathBuf::from))
            .flat_map(|folder| PROGRAMS.iter().map(move |name| folder.join(name)))
            .find(|program| program.is_file())?;
        Some(Self::new(program, home, settings, &path))
    }

    fn new(program: PathBuf, home: &Path, settings: PathBuf, path: &OsString) -> Self {
        // An npm install runs `node`, which sits beside it.
        let beside = program.parent().map(Path::to_path_buf);
        let folders = beside.into_iter().chain(std::env::split_paths(path));
        Self {
            path: std::env::join_paths(folders).unwrap_or_else(|_| path.clone()),
            program,
            home: home.to_path_buf(),
            settings,
        }
    }

    // The user-wide `cortexmd` server as Claude Code keeps it. It may hold a token: never log it.
    pub(crate) async fn entry(&self) -> io::Result<Option<Value>> {
        let text = match tokio::fs::read_to_string(&self.settings).await {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut settings: Value = serde_json::from_str(&text)?;
        Ok(settings
            .pointer_mut(&format!("/mcpServers/{SERVER_NAME}"))
            .map(Value::take))
    }

    // The server goes in on stdin, so its token never shows in the process list.
    pub(crate) async fn add(&self, server: &Value) -> io::Result<()> {
        let args = ["mcp", "add-json", "--scope", "user", SERVER_NAME, "-"];
        self.run(&args, &server.to_string()).await
    }

    pub(crate) async fn remove(&self) -> io::Result<()> {
        let args = ["mcp", "remove", "--scope", "user", SERVER_NAME];
        self.run(&args, "").await
    }

    // The command's output is dropped, as it may repeat the token.
    async fn run(&self, args: &[&str], input: &str) -> io::Result<()> {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .current_dir(&self.home)
            .env("PATH", &self.path)
            // The AppImage's own libraries are not for other programs.
            .env_remove("LD_LIBRARY_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let stdin = child.stdin.take();
        let finish = async {
            if let Some(mut stdin) = stdin {
                // One that stops before reading says why by its exit status.
                match stdin.write_all(input.as_bytes()).await {
                    Err(error) if error.kind() != io::ErrorKind::BrokenPipe => return Err(error),
                    _ => {}
                }
            }
            child.wait().await
        };
        let status = tokio::time::timeout(TIME_LIMIT, finish)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "`claude mcp` ended with {status}"
            )))
        }
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    // `test-data/fake-claude.sh` as `claude`, working in `home`.
    pub(crate) fn fake(home: &Path) -> ClaudeCli {
        let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-data/fake-claude.sh");
        let path = std::env::var_os("PATH").unwrap_or_default();
        ClaudeCli::new(program, home, home.join(SETTINGS_FILE), &path)
    }

    // The arguments of each `claude` run, one line each.
    pub(crate) fn calls(home: &Path) -> Vec<String> {
        let text = std::fs::read_to_string(home.join("calls")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    #[tokio::test]
    async fn a_server_is_added_over_stdin_read_back_and_removed() {
        let home = tempfile::tempdir().unwrap();
        let claude = fake(home.path());
        assert_eq!(claude.entry().await.unwrap(), None);

        let server = json!({ "type": "http", "headers": { "Authorization": "Bearer secret" } });
        claude.add(&server).await.unwrap();
        assert_eq!(claude.entry().await.unwrap(), Some(server.clone()));
        // A second one under the name is refused.
        assert!(claude.add(&server).await.is_err());
        claude.remove().await.unwrap();
        assert_eq!(claude.entry().await.unwrap(), None);
        assert!(claude.remove().await.is_err());

        let calls = calls(home.path());
        assert_eq!(calls[0], "mcp add-json --scope user cortexmd -");
        assert_eq!(calls[2], "mcp remove --scope user cortexmd");
        assert!(calls.iter().all(|call| !call.contains("secret")));
    }

    #[tokio::test]
    async fn damaged_settings_are_an_error_not_an_empty_entry() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join(SETTINGS_FILE), "{\"mcpServers\":").unwrap();
        assert!(fake(home.path()).entry().await.is_err());
    }

    #[test]
    fn it_is_found_on_the_path_first_then_in_the_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let find = |path: &Path| {
            let settings = home.path().join(SETTINGS_FILE);
            ClaudeCli::find_in(home.path(), settings, path.into()).map(|claude| claude.program)
        };
        let on_path = home.path().join("tools");
        let in_home = home.path().join(".local/bin");
        for folder in [&in_home, &on_path] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("claude"), "").unwrap();
        }
        assert_eq!(find(&on_path), Some(on_path.join("claude")));
        assert_eq!(find(Path::new("")), Some(in_home.join("claude")));
    }
}
