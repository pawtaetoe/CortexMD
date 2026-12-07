// Takes in edits made to a hosted vault outside the server (a shell, `git checkout`),
// as the desktop app's watcher does (docs/02 §2, Out-of-Band Edits).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use tokio::runtime::Handle;
use vault_core::{Vault, VaultError, VaultService, in_hidden_folder};

use crate::domain::vault_host::ChangeSink;

// One rescan per burst of file events.
const SETTLE: Duration = Duration::from_millis(250);

// Dropping it stops watching.
pub struct VaultWatcher {
    _debouncer: Debouncer<RecommendedWatcher>,
}

impl VaultWatcher {
    // `owner`: whose vault it is, in history.
    pub fn start(
        root: &Path,
        owner: String,
        service: Arc<VaultService>,
        sink: ChangeSink,
        runtime: Handle,
    ) -> notify_debouncer_mini::notify::Result<Self> {
        let watched = root.to_path_buf();
        let mut debouncer = new_debouncer(SETTLE, move |result: DebounceEventResult| {
            let relevant = match result {
                // The index and history live under `.cortex`; their writes must not loop back.
                Ok(DebouncedEventBatch::Events(events)) => events
                    .iter()
                    .any(|event| !in_hidden_folder(&watched, &event.path)),
                // Events were missed, so any note may have changed.
                Ok(DebouncedEventBatch::Rescan) => true,
                Ok(_) | Err(_) => false,
            };
            if relevant {
                rescan(&runtime, &service, &sink, &owner);
            }
        })?;
        debouncer.watcher().watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

// Runs on the debouncer's thread, so it waits for the vault thread in place.
fn rescan(runtime: &Handle, service: &VaultService, sink: &ChangeSink, owner: &str) {
    let user = owner.to_owned();
    match runtime.block_on(service.run(move |vault| take_in(vault, &user))) {
        Ok(Ok(paths)) if !paths.is_empty() => sink.outside_change(paths, owner),
        Ok(Ok(_)) | Err(_) => {}
        Ok(Err(error)) => tracing::error!(%error, "Couldn't take in outside changes"),
    }
}

// The notes changed outside, also taken into history unless the vault is read-only.
fn take_in(vault: &mut Vault, user: &str) -> Result<Vec<String>, VaultError> {
    let paths = vault.rescan()?;
    if paths.is_empty() || vault.is_read_only() {
        return Ok(paths);
    }
    match vault.adopt_external(&paths, user) {
        Ok(failed) => {
            for (path, error) in failed {
                tracing::warn!(path = path.as_str(), %error, "Couldn't keep an outside change in history");
            }
        }
        Err(error) => tracing::error!(%error, "Couldn't keep outside changes in history"),
    }
    Ok(paths)
}
