// The app's logic under any UI (docs/agent/phase8-native-ui-plan.md, 8a): the sides,
// sync, spaces, shares, GitHub, peers, presence, comments and the server link, with no
// window toolkit's types. `App` holds it all; its methods are the window's commands.

pub mod account_commands;
// Desktop only: the loopback MCP endpoint for agents (docs/02 §6, Not on Mobile) and the
// watcher for other apps' edits, as no other app edits a phone's private vault.
#[cfg(feature = "desktop")]
pub mod agent_commands;
#[cfg(feature = "desktop")]
pub mod agent_endpoint;
#[cfg(feature = "desktop")]
mod agent_github;
#[cfg(feature = "desktop")]
mod agent_guard;
#[cfg(feature = "desktop")]
mod agent_host;
#[cfg(any(feature = "desktop", test))]
mod agent_token;
mod app;
pub mod calendar_commands;
pub mod capture;
#[cfg(feature = "desktop")]
mod claude_cli;
#[cfg(feature = "desktop")]
pub mod claude_connect;
pub mod commands;
mod comment_queue;
pub mod events;
pub mod github;
pub mod github_admin;
pub mod github_admin_commands;
mod github_admin_gate;
pub mod github_commands;
pub mod github_live;
mod github_live_code;
pub mod github_live_pulls;
#[cfg(test)]
mod github_lock_tests;
pub mod github_locks;
mod github_settings;
pub mod held_removals;
#[cfg(test)]
mod held_removals_e2e_tests;
mod hex;
mod invalid;
mod invitee;
pub mod join_link;
pub mod left_edits;
#[cfg(test)]
mod left_edits_e2e_tests;
pub mod link_commands;
#[cfg(test)]
mod links_e2e_tests;
pub mod mention_commands;
pub mod notion_import;
mod orphans;
mod page_comments;
pub mod peer_commands;
pub mod peers;
pub mod presence;
pub mod public_links;
pub mod review_notes;
pub mod secret_store;
#[cfg(test)]
mod server_accounts_e2e_tests;
mod server_api;
pub mod server_commands;
mod server_copies;
mod server_events;
mod server_link;
pub mod share_commands;
pub mod share_inbox;
#[cfg(test)]
mod shares_e2e_tests;
pub mod sides;
pub mod space_commands;
pub mod space_history;
mod space_links;
mod space_moves;
#[cfg(test)]
mod space_moves_e2e_tests;
mod space_record;
mod space_sync;
pub mod spaces;
#[cfg(test)]
mod spaces_e2e_tests;
pub mod sync_runner;
pub mod task_commands;
pub mod templates;
pub mod updater;
pub mod vault_commands;
mod vault_place;
pub mod view_commands;
#[cfg(feature = "desktop")]
mod watcher;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use vault_core::{Vault, VaultError};

// The crates whose types the `App` methods take and give.
pub use {github_sync, vault_core};

pub use crate::app::{App, AppPaths, Platform, StartOptions, Stores, Unavailable};
pub use crate::commands::{CommandError, CommandResult};
pub use crate::events::EventSink;

pub const VAULT_FOLDER: &str = "CortexMD";
pub const ATTACHMENTS_FOLDER: &str = ".attachments";
// Whose vault this is, in history; one person per desktop vault for now.
pub(crate) const LOCAL_USER: &str = "local";

// A lock nothing can leave half-changed, so a panic elsewhere doesn't poison it for good.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// Opens the vault at `root`, renaming pages whose names won't work on every device
// (docs/03 §2); the window lists them. A failure there leaves the vault open as it is.
pub(crate) fn open_renaming(root: &Path, index_cache: &Path) -> Result<Vault, VaultError> {
    let mut vault = Vault::open(root, index_cache)?;
    match vault.rename_non_portable(&commands::human()) {
        Ok(skipped) => {
            for (path, error) in skipped {
                eprintln!("Left {path} as it was while renaming pages for every device: {error}");
            }
        }
        Err(error) => eprintln!("Couldn't finish renaming pages for every device: {error}"),
    }
    Ok(vault)
}
