// Show in file manager (docs/03 §4; React's PageMenu `reveal`), desktop only: a phone's vault
// is private to the app.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::on_runtime;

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

impl CortexApp {
    // Shows the page's file in the system's file manager.
    pub async fn reveal_page(&self, path: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.reveal_page(path, reveal).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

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
