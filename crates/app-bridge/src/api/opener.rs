// Show in file manager (docs/03 §4; React's PageMenu `reveal`) and links opened outside the
// app, desktop only: a phone's vault is private to the app.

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

// Only GitHub's own pages open from its views, as they link to nothing else.
fn github_link(url: &str) -> bool {
    url.strip_prefix("https://github.com/")
        .is_some_and(|rest| !rest.chars().any(|c| c.is_whitespace() || c.is_control()))
}

// A web or mail address. A page's text may come from anyone, so no other scheme reaches the
// system, which could run a file or another app's command.
fn web_link(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let address = match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.strip_prefix("//"),
        "mailto" => Some(rest),
        _ => None,
    };
    address.is_some_and(|address| {
        !address.is_empty()
            && !address
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    })
}

// Opens `url` in the system's app for it on a computer; a phone has no such opener here.
fn open_outside(url: &str) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        // Explorer splits an address at its commas; the system's link handler doesn't.
        let mut handler = Command::new("rundll32");
        handler.arg("url.dll,FileProtocolHandler");
        handler
    } else if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    } else {
        Command::new("xdg-open")
    };
    command.arg(url).spawn().map(|_| ())
}

async fn open_link(url: String) -> Result<(), BridgeError> {
    on_runtime(async move {
        open_outside(&url).map_err(|error| BridgeError {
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
        open_link(url).await
    }

    // Opens a web or mail link from a page's text. Says `UNSUPPORTED` as the one above does.
    pub async fn open_web_link(&self, url: String) -> Result<(), BridgeError> {
        if !web_link(&url) {
            return Err(invalid("Only web and mail links open from here."));
        }
        open_link(url).await
    }
}

#[cfg(test)]
mod tests {
    use super::{github_link, web_link};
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
    fn only_web_and_mail_links_open() {
        for opened in [
            "http://example.com",
            "HTTPS://example.com/a,b?q=1&r=2#part",
            "mailto:someone@example.com",
        ] {
            assert!(web_link(opened), "{opened}");
        }
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "cortexmd://open",
            "example.com",
            "-flag",
            "https:",
            "https://",
            "https:example.com",
            "mailto:",
            "https://example.com/a b",
            "https://example.com/\n--flag",
            "https://example.com/\"x",
            "",
        ] {
            assert!(!web_link(refused), "{refused}");
        }
    }

    #[test]
    fn a_file_is_refused_before_anything_opens() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let refused = runtime()
            .block_on(app.open_web_link("file:///etc/passwd".to_owned()))
            .unwrap_err();
        assert_eq!(refused.code, "PATH_INVALID");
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
