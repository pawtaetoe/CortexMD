use std::path::Path;
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use std::sync::Arc;

use tokio::runtime::Handle;
use vault_core::{Vault, VaultError, VaultQueue, in_hidden_folder};

use crate::LOCAL_USER;
use crate::app::report_unadopted;
use crate::events::{EventSink, VAULT_CHANGED, emit};

// One rescan per burst of file events, such as an editor's save or a `git checkout`.
const SETTLE: Duration = Duration::from_millis(250);

// Watches the vault for edits made outside the app (docs/03 §2, External Editors) and tells
// the window which notes changed. Dropping it stops watching.
pub struct VaultWatcher {
    _debouncer: Debouncer<RecommendedWatcher>,
}

// What a rescan needs: the Local side's vault thread, the window, and the runtime to wait on.
struct Rescan {
    local: VaultQueue,
    sink: Arc<dyn EventSink>,
    runtime: Handle,
}

impl VaultWatcher {
    pub fn start(
        local: VaultQueue,
        sink: Arc<dyn EventSink>,
        runtime: Handle,
        root: &Path,
    ) -> notify_debouncer_mini::notify::Result<Self> {
        let app = Rescan {
            local,
            sink,
            runtime,
        };
        let root_for_events = root.to_path_buf();
        let mut debouncer = new_debouncer(SETTLE, move |result: DebounceEventResult| {
            let relevant = match result {
                // The index and history live under `.cortex`; their writes must not loop back.
                Ok(DebouncedEventBatch::Events(events)) => events
                    .iter()
                    .any(|event| !in_hidden_folder(&root_for_events, &event.path)),
                // Events were missed, so any note may have changed.
                Ok(DebouncedEventBatch::Rescan) => true,
                Ok(_) | Err(_) => false,
            };
            if relevant {
                rescan(&app, &root_for_events);
            }
        })?;
        debouncer.watcher().watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

// Runs on the debouncer's thread, so it waits for the vault thread in place.
fn rescan(app: &Rescan, root: &Path) {
    let root = root.to_path_buf();
    let changed = app
        .runtime
        .block_on(app.local.run(move |vault| rescan_vault(vault, &root)));
    match changed {
        Ok(Ok(Some(paths))) if !paths.is_empty() => {
            emit(app.sink.as_ref(), VAULT_CHANGED, paths);
        }
        Ok(Ok(_)) => {}
        Ok(Err(error)) => eprintln!("Couldn't take in outside changes: {error}"),
        Err(_) => {}
    }
}

// The notes changed outside the app, also taken into their history unless the vault is
// read-only; failing that, the webview still hears of them. None once the vault at `root` is
// no longer the open one: a stopped watcher may still report a last burst.
fn rescan_vault(vault: &mut Vault, root: &Path) -> Result<Option<Vec<String>>, VaultError> {
    if vault.root() != root {
        return Ok(None);
    }
    let paths = vault.rescan()?;
    if vault.is_read_only() {
        return Ok(Some(paths));
    }
    match vault.adopt_external(&paths, LOCAL_USER) {
        Ok(failed) => report_unadopted(&failed),
        Err(error) => eprintln!("Couldn't keep outside changes in history: {error}"),
    }
    Ok(Some(paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rescan_for_a_vault_no_longer_open_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path(), cache.path()).unwrap();
        std::fs::write(dir.path().join("a.md"), "# A\n").unwrap();
        let other = Path::new("/elsewhere");
        assert_eq!(rescan_vault(&mut vault, other).unwrap(), None);
        let root = vault.root().to_path_buf();
        assert_eq!(
            rescan_vault(&mut vault, &root).unwrap(),
            Some(vec!["a.md".to_owned()]),
        );
    }
}
