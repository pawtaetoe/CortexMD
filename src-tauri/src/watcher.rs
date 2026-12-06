use std::path::{Component, Path};
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use tauri::{AppHandle, Emitter, Manager};
use vault_core::{VaultError, VaultPath};

use crate::{AppState, LOCAL_USER};

// One rescan per burst of file events, such as an editor's save or a `git checkout`.
const SETTLE: Duration = Duration::from_millis(250);

// The event the webview hears, with the changed note paths.
pub const VAULT_CHANGED: &str = "vault-changed";

// Watches the vault for edits made outside the app (docs/03 §2, External Editors) and tells
// the webview which notes changed. Dropping it stops watching.
pub struct VaultWatcher {
    _debouncer: Debouncer<RecommendedWatcher>,
}

impl VaultWatcher {
    pub fn start(app: AppHandle, root: &Path) -> notify_debouncer_mini::notify::Result<Self> {
        let root_for_events = root.to_path_buf();
        let mut debouncer = new_debouncer(SETTLE, move |result: DebounceEventResult| {
            let relevant = match result {
                // The index and history live under `.cortex`; their writes must not loop back.
                Ok(DebouncedEventBatch::Events(events)) => events
                    .iter()
                    .any(|event| !hidden(&root_for_events, &event.path)),
                // Events were missed, so any note may have changed.
                Ok(DebouncedEventBatch::Rescan) => true,
                Ok(_) | Err(_) => false,
            };
            if relevant {
                rescan(&app);
            }
        })?;
        debouncer.watcher().watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

// Whether `path` is inside a hidden folder of the vault, or is a hidden file.
fn hidden(root: &Path, path: &Path) -> bool {
    let inside = path.strip_prefix(root).unwrap_or(path);
    inside.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    })
}

// Runs on the debouncer's thread, so it waits for the vault thread in place. The changed
// notes also go into their history; failing that, the webview still hears of them.
fn rescan(app: &AppHandle) {
    let state = app.state::<AppState>();
    let changed = tauri::async_runtime::block_on(state.vault.run(|vault| {
        let paths = vault.rescan()?;
        match vault.adopt_external(&paths, LOCAL_USER) {
            Ok(failed) => report_unadopted(&failed),
            Err(error) => eprintln!("Couldn't keep outside changes in history: {error}"),
        }
        Ok::<_, vault_core::VaultError>(paths)
    }));
    match changed {
        Ok(Ok(paths)) if !paths.is_empty() => {
            let _ = app.emit(VAULT_CHANGED, paths);
        }
        Ok(Ok(_)) => {}
        Ok(Err(error)) => eprintln!("Couldn't take in outside changes: {error}"),
        Err(_) => {}
    }
}

// Notes whose outside change could not be read; the next change or launch tries again.
pub fn report_unadopted(failed: &[(VaultPath, VaultError)]) {
    for (path, error) in failed {
        eprintln!("Couldn't keep {} in history: {error}", path.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_paths_are_the_apps_own_folders_and_dotfiles() {
        let root = Path::new("/home/me/CortexMD");
        assert!(hidden(root, &root.join(".cortex/index.db-wal")));
        assert!(hidden(root, &root.join("plan/.plan.md.swp")));
        assert!(!hidden(root, &root.join("plan/steps.md")));
        assert!(!hidden(root, root));
    }
}
