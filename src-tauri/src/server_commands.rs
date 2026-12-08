// Settings → Server (docs/03 §4): the switch, the address, pairing, the server's status, and
// the Server side's vault, a copy kept in the app's data folder (docs/02 §4).

use std::fs;
use std::path::Path;

use serde::Serialize;
use tauri::{AppHandle, State};
use vault_core::{ErrorCode, Vault, mark_server_vault};

use crate::account_commands::{failed, invalid};
use crate::commands::{CommandError, CommandResult};
use crate::peers::checked_email;
use crate::server_api::ApiError;
use crate::server_link::{PairError, Reach, ServerSettings, checked_url, copy_folder};
use crate::sync_runner::{RunOutcome, SyncStatus};
use crate::{AppState, allow_attachments};

// What Settings shows without asking the server.
// - `active`: the Server side is open, so the sidebar shows it.
// - `tokenSaved`: false when there is no credential store, so pairing lasts this session.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    enabled: bool,
    url: Option<String>,
    user: Option<String>,
    device_id: Option<String>,
    active: bool,
    token_saved: bool,
}

pub(crate) async fn info(state: &AppState) -> ServerInfo {
    let ServerSettings {
        enabled,
        url,
        user,
        device_id,
        ..
    } = state.server.settings().await;
    ServerInfo {
        enabled,
        url,
        user,
        device_id,
        active: state.sides.server_open().await,
        token_saved: state.server.token_saved().await,
    }
}

#[tauri::command]
pub async fn server_info(state: State<'_, AppState>) -> CommandResult<ServerInfo> {
    Ok(info(&state).await)
}

// Turns the server on or off at `url`; the Server side opens when it is on and paired, and
// closes when it is off. A non-HTTPS address is refused unless it is a private tunnel's.
#[tauri::command]
pub async fn set_server(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    url: Option<String>,
) -> CommandResult<ServerInfo> {
    let url = match url.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(typed) => {
            Some(checked_url(typed).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))?)
        }
    };
    if enabled && url.is_none() {
        let message = "Enter the server’s address first.";
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    let settings = state
        .server
        .set(enabled, url)
        .await
        .map_err(CommandError::internal)?;
    open_server_side(&app, &state, &settings).await?;
    Ok(info(&state).await)
}

// Pairs this device with the code `cortex-server pair <user>` printed, then opens the
// Server side.
#[tauri::command]
pub async fn pair_server(
    app: AppHandle,
    state: State<'_, AppState>,
    code: String,
    device_name: String,
) -> CommandResult<ServerInfo> {
    let device_name = device_name.trim();
    if code.trim().is_empty() || device_name.is_empty() {
        let message = "Enter the pairing code and a name for this device.";
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    let settings = state
        .server
        .pair(code.trim(), device_name)
        .await
        .map_err(pair_failed)?;
    open_server_side(&app, &state, &settings).await?;
    Ok(info(&state).await)
}

// Pairs this device with the server at `url` using the code from an invite or sign-in link,
// once the user confirmed it, then opens the Server side. A failed try changes nothing.
#[tauri::command]
pub async fn join_server(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    code: String,
    device_name: String,
) -> CommandResult<ServerInfo> {
    let url = checked_url(&url).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))?;
    let device_name = device_name.trim();
    if code.trim().is_empty() || device_name.is_empty() {
        let message = "Enter the code and a name for this device.";
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    let settings = state
        .server
        .join(&url, code.trim(), device_name)
        .await
        .map_err(|error| match error {
            PairError::BadCode => CommandError::new(
                ErrorCode::NotFound,
                "That link isn’t valid anymore: it was used or has expired. Ask for a new one.",
            ),
            other => pair_failed(other),
        })?;
    open_server_side(&app, &state, &settings).await?;
    Ok(info(&state).await)
}

// Asks the server at `url` to email a sign-in link to `email`. The server answers alike
// whether or not the address has an account; one that can't send email is refused saying so.
#[tauri::command]
pub async fn server_sign_in(
    state: State<'_, AppState>,
    url: String,
    email: String,
) -> CommandResult<()> {
    let url = checked_url(&url).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))?;
    let email = checked_email(&email).map_err(invalid)?;
    state
        .server
        .api()
        .sign_in(&url, &email)
        .await
        .map_err(|error| match error {
            ApiError::Code(ErrorCode::PolicyDenied, _) => {
                CommandError::new(ErrorCode::PolicyDenied, NO_EMAIL)
            }
            ApiError::RateLimited(_) => CommandError::new(
                ErrorCode::Busy,
                "Too many sign-in emails asked for. Wait 15 minutes, then try again.",
            ),
            other => failed(other),
        })
}

const NO_EMAIL: &str = "This server can’t send email. Ask its admin for an invite link.";

fn pair_failed(error: PairError) -> CommandError {
    match error {
        PairError::Unreachable => CommandError::new(
            ErrorCode::ServerOffline,
            "Couldn’t reach the server. Check the address and that the server is running.",
        ),
        PairError::BadCode => CommandError::new(
            ErrorCode::NotFound,
            "That pairing code isn’t valid or has expired. Run cortex-server pair for a new one.",
        ),
        PairError::TooManyTries => CommandError::new(
            ErrorCode::Busy,
            "Too many pairing tries. Wait a minute, then try again.",
        ),
        PairError::Unexpected(error) => {
            eprintln!("Pairing failed: {error}");
            CommandError::new(
                ErrorCode::Internal,
                "The server answered in a way CortexMD doesn’t understand. Check that both are up to date.",
            )
        }
    }
}

// Asks the server whether it answers, then reports as sync sees it.
#[tauri::command]
pub async fn server_status(state: State<'_, AppState>) -> CommandResult<SyncStatus> {
    state.syncer.heard(state.server.reach().await);
    Ok(state.syncer.status())
}

// Syncs the Server side (docs/02 §4), joining a round under way, then reports; the spaces
// sync alongside.
#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> CommandResult<SyncStatus> {
    state.spaces.request_all();
    state.syncer.sync_and_wait().await;
    Ok(state.syncer.status())
}

// Syncs after a page moved into or out of the Server side; None once the server has it,
// else words for the user. The move stands either way, undone by restoring from the Bin.
pub async fn after_move_across(state: &AppState) -> Option<String> {
    let problem = match state.syncer.sync_and_wait().await {
        RunOutcome::Synced { settled: true } => return None,
        RunOutcome::Synced { settled: false } => "some of it is still syncing",
        RunOutcome::Offline | RunOutcome::NotPaired => "the server stopped answering",
        RunOutcome::Refused => "the server no longer accepts this device",
        RunOutcome::UpdateRequired => "the server needs a newer CortexMD",
        RunOutcome::Failed => "syncing failed on this device",
    };
    Some(format!(
        "Moved, but it hasn’t reached the server yet: {problem}. It syncs when it can, or restore it from the Bin to undo the move."
    ))
}

// Refuses a move into or out of the Server side unless the server answers, so a page never
// exists only in an unsynced copy (docs/02 §4, Moves Across Sides); after the move,
// `after_move_across` waits for it to reach the server.
pub async fn server_answers(state: &AppState) -> CommandResult<()> {
    match state.server.reach().await {
        Some(Reach::Online) => Ok(()),
        Some(Reach::Refused) => Err(CommandError::new(
            ErrorCode::ServerOffline,
            "The server no longer accepts this device. Pair it again in Settings, then move the page.",
        )),
        Some(Reach::Offline) | None => Err(CommandError::new(
            ErrorCode::ServerOffline,
            "Moving pages to or from Server needs the server, and it isn’t answering. Nothing was moved.",
        )),
    }
}

// Opens the copy of the server `settings` name as the Server side when it is on and paired,
// else closes the Server side. Its folder is made and marked on first use.
pub async fn open_server_side(
    app: &AppHandle,
    state: &AppState,
    settings: &ServerSettings,
) -> CommandResult<()> {
    let root = match (&settings.url, &settings.device_id) {
        (Some(url), Some(_)) if settings.enabled => Some(copy_folder(state.server.data_dir(), url)),
        _ => None,
    };
    let opened = match root {
        Some(root) => {
            let index_cache = state.server_index_cache.clone();
            let open = move || open_copy(&root, &index_cache);
            let vault = tauri::async_runtime::spawn_blocking(open)
                .await
                .map_err(CommandError::internal)??;
            allow_attachments(app, vault.root());
            Some(vault)
        }
        None => None,
    };
    let open = opened.is_some();
    let old = state
        .sides
        .server
        .with_slot(move |slot| std::mem::replace(slot, opened))
        .await?;
    // Closing joins the old copy's attachment worker, off the async workers.
    tauri::async_runtime::spawn_blocking(move || drop(old));
    if open {
        state.syncer.opened().await;
    } else {
        state.syncer.heard(None);
    }
    // The stream follows the new pairing, and the spaces open or close with it.
    state.events.relinked();
    state.spaces.refresh_soon();
    Ok(())
}

// The Server side's copy at `root`, made and marked as one if new.
pub fn open_copy(root: &Path, index_cache: &Path) -> CommandResult<Vault> {
    fs::create_dir_all(root).map_err(CommandError::internal)?;
    mark_server_vault(root)?;
    Ok(Vault::open(root, index_cache)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_copy_is_marked_as_the_server_side() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("server-vaults/abc");
        let vault = open_copy(&root, &dir.path().join("cache")).unwrap();
        assert!(!vault.is_read_only());
        let marker = fs::read_to_string(root.join(".cortex/vault.json")).unwrap();
        assert!(marker.contains("\"storage\": \"server\""));
    }
}
