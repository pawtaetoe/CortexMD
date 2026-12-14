// Show in file manager (docs/03 §4; React's PageMenu `reveal`), desktop only: a phone's vault
// is private to the app.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{invalid, on_runtime};

// Opens the system's file manager at `file`, selected where the system can: Finder and
// Explorer select it; elsewhere its folder opens.
fn reveal(file: &Path) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        open.arg("-R").arg(file);
        open
    } else if cfg!(windows) {
        let mut explorer = Command::new("explorer");
        explorer.arg(format!("/select,{}", file.display()));
        explorer
    } else {
        let mut open = Command::new("xdg-open");
        open.arg(file.parent().unwrap_or(file));
        open
    };
    // Not waited on: the file manager stays open after.
    command.spawn().map(|_| ())
}

// Only GitHub's own pages open, as the views link to nothing else.
fn github_link(url: &str) -> bool {
    url.strip_prefix("https://github.com/")
        .is_some_and(|rest| !rest.chars().any(|c| c.is_whitespace() || c.is_control()))
}

// Opens `url` in the default browser on a computer; a phone has no such opener here.
fn open_in_browser(url: &str) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        Command::new("explorer")
    } else if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    } else {
        Command::new("xdg-open")
    };
    command.arg(url).spawn().map(|_| ())
}

impl CortexApp {
    // Shows the page's file in the system's file manager.
    pub async fn reveal_page(&self, path: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.reveal_page(path, reveal).await?) }).await
    }

    // Opens a github.com page in the browser. A phone can't, and says so with code
    // `UNSUPPORTED`, for the window to offer the link another way.
    pub async fn open_github_link(&self, url: String) -> Result<(), BridgeError> {
        if !github_link(&url) {
            return Err(invalid("Only github.com pages open from here."));
        }
        on_runtime(async move {
            open_in_browser(&url).map_err(|error| BridgeError {
                code: if error.kind() == io::ErrorKind::Unsupported {
                    "UNSUPPORTED".to_owned()
                } else {
                    "INTERNAL".to_owned()
                },
                message: "The link couldn’t be opened from here.".to_owned(),
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::github_link;
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn only_https_github_pages_open() {
        assert!(github_link("https://github.com/o/r/actions/runs/9"));
        for refused in [
            "http://github.com/o/r",
            "https://github.com",
            "https://github.com.evil.example/o/r",
            "https://evil.example/https://github.com/o/r",
            "https://github.com/o/r run",
            "https://github.com/o/r\n--flag",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!github_link(refused), "{refused}");
        }
    }

    #[test]
    fn another_site_is_refused_before_anything_opens() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let refused = runtime()
            .block_on(app.open_github_link("https://example.com/".to_owned()))
            .unwrap_err();
        assert_eq!(refused.code, "PATH_INVALID");
    }

    // Only the refusal runs here, so a test never opens a window on the desktop.
    #[test]
    fn a_page_with_no_file_is_refused_before_anything_opens() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let refused = runtime()
            .block_on(app.reveal_page("Nowhere.md".to_owned()))
            .unwrap_err();
        assert_eq!(refused.code, "NOT_FOUND");
    }
}
