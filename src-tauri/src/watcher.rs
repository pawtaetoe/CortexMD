use std::path::{Component, Path};
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use tauri::{AppHandle, Emitter, Manager};
use vault_core::{Vault, VaultError, VaultPath};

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
                rescan(&app, &root_for_events);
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

// Runs on the debouncer's thread, so it waits for the vault thread in place.
fn rescan(app: &AppHandle, root: &Path) {
    let state = app.state::<AppState>();
    let root = root.to_path_buf();
    let changed =
        tauri::async_runtime::block_on(state.vault.run(move |vault| rescan_vault(vault, &root)));
    match changed {
        Ok(Ok(Some(paths))) if !paths.is_empty() => {
            let _ = app.emit(VAULT_CHANGED, paths);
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
