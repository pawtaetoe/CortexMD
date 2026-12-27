// Settings → Server (docs/03 §4): the switch, the address, signing in with a password, the
// server's status, and the Server side's vault, a copy kept in the app's data folder
// (docs/02 §4).

use std::fs;
use std::path::Path;

use serde::Serialize;
use vault_core::{ErrorCode, Vault, mark_server_vault};

use crate::App;
use crate::account_commands::{failed, invalid};
use crate::commands::{CommandError, CommandResult};
use crate::left_edits::{Change, LeftEdits};
use crate::peers::checked_email;
use crate::server_api::ApiError;
use crate::server_copies::{move_old_copies, same_copy};
use crate::server_link::{Credentials, Reach, ServerSettings, SignInError, checked_url};
use crate::sync_runner::{RunOutcome, SyncStatus};

// What Settings shows without asking the server.
// - `active`: the Server side is open, so the sidebar shows it.
// - `signedIn`: this device has its token now, so the account can be reached.
// - `tokenSaved`: false when there is no credential store, so signing in lasts this session.
// - `leftEdits`: the change just asked for waits, as it leaves these unsynced edits behind;
//   `leave_edits` takes the answer.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub(crate) left_edits: Option<LeftEdits>,
    enabled: bool,
    url: Option<String>,
    user: Option<String>,
    device_id: Option<String>,
    active: bool,
    signed_in: bool,
    token_saved: bool,
}

pub(crate) async fn info(state: &App) -> ServerInfo {
    let ServerSettings {
        enabled,
        url,
        user,
        device_id,
        ..
    } = state.server.settings().await;
    ServerInfo {
        left_edits: None,
        enabled,
        url,
        user,
        device_id,
        active: state.sides.server_open().await,
        signed_in: state.server.signed_in().await,
        token_saved: state.server.token_saved().await,
    }
}

const NO_EMAIL: &str =
    "This server can’t send email. Ask its admin to reset your password or send a new invite.";

pub(crate) const WRONG_PASSWORD: &str =
    "That email and password don’t match. Check them and try again.";
const USED_LINK: &str =
    "That link isn’t valid anymore: it was used or has expired. Ask for a new one.";
const USED_DEVICE_CODE: &str = "That code isn’t valid anymore: it was used, has expired or was \
     mistyped. On your other device, choose Add a device again for a new one.";
const COPY_IN_USE: &str = "CortexMD couldn’t get your server pages on this device ready. Close \
     other apps that may be using them, then try again.";

// Words for a failed sign-in; `refused` says what a refusal means for this kind of try.
pub(crate) fn sign_in_failed(error: SignInError, refused: &str) -> CommandError {
    match error {
        SignInError::Unreachable => CommandError::new(
            ErrorCode::ServerOffline,
            "Couldn’t reach the server. Check the address and that the server is running.",
        ),
        SignInError::Refused => CommandError::new(ErrorCode::NotFound, refused),
        SignInError::TooManyTries => CommandError::new(
            ErrorCode::Busy,
            "Too many tries. Wait a few minutes, then try again.",
        ),
        SignInError::Rejected(message) => CommandError::new(ErrorCode::PolicyDenied, message),
        SignInError::CopyInUse => CommandError::new(ErrorCode::Busy, COPY_IN_USE),
        SignInError::Unexpected(error) => {
            eprintln!("Signing in failed: {error}");
            CommandError::new(
                ErrorCode::Internal,
                "The server answered in a way CortexMD doesn’t understand. Check that both are up to date.",
            )
        }
    }
}

// `url` checked, else words for the user.
fn server_url(url: &str) -> CommandResult<String> {
    checked_url(url).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
}

// `text` trimmed, refused with `missing` when empty.
fn required(text: &str, missing: &str) -> CommandResult<String> {
    match text.trim() {
        "" => Err(CommandError::new(ErrorCode::PathInvalid, missing)),
        trimmed => Ok(trimmed.to_owned()),
    }
}

// A password as typed, refused when empty; spaces count, so it is never trimmed.
fn typed_password(password: String) -> CommandResult<String> {
    if password.is_empty() {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "Enter a password.",
        ));
    }
    Ok(password)
}

// Syncs after a page moved into or out of the Server side; None once the server has it,
// else words for the user. The move stands either way, undone by restoring from the Bin.
pub async fn after_move_across(state: &App) -> Option<String> {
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
pub async fn server_answers(state: &App) -> CommandResult<()> {
    match state.server.reach().await {
        Some(Reach::Online) => Ok(()),
        Some(Reach::Refused) => Err(CommandError::new(
            ErrorCode::ServerOffline,
            "The server no longer accepts this device. Sign in again in Settings, then move the page.",
        )),
        Some(Reach::Offline) | None => Err(CommandError::new(
            ErrorCode::ServerOffline,
            "Moving pages to or from Server needs the server, and it isn’t answering. Nothing was moved.",
        )),
    }
}

// Opens the copy of the server `settings` name as the Server side when it is on and signed in,
// else closes the Server side. Its folder is made and marked on first use. A copy of another
// user's or server closes first, so it isn't left open if the new one won't open.
pub async fn open_server_side(state: &App, settings: &ServerSettings) -> CommandResult<()> {
    let root = settings.copy_folder(state.server.data_dir());
    let wanted = root.clone();
    let is_other =
        move |vault: &mut Vault| !wanted.is_some_and(|folder| same_copy(vault.root(), &folder));
    let other = state
        .sides
        .server
        .with_slot(move |slot| slot.take_if(is_other))
        .await?;
    // Closing joins a copy's attachment worker, off the async workers.
    state.runtime.spawn_blocking(move || drop(other));
    let opened = match root {
        Some(root) => {
            let index_cache = state.server_index_cache.clone();
            let open = move || open_copy(&root, &index_cache);
            let vault = state
                .runtime
                .spawn_blocking(open)
                .await
                .map_err(CommandError::internal)??;
            state.sink.allow_attachments(vault.root());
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
    state.runtime.spawn_blocking(move || drop(old));
    if open {
        state.syncer.opened().await;
    } else {
        state.syncer.heard(None);
    }
    // The stream follows the new sign-in, and the spaces open or close with it.
    state.events.relinked();
    state.spaces.refresh_soon();
    Ok(())
}

// Moves the copies kept as up to 0.5.0, had that failed at launch. Changing who is signed in
// would lose whose they are, so a sign-in waits until they have moved.
async fn finish_moving_copies(state: &App) -> CommandResult<()> {
    let data_dir = state.server.data_dir().to_path_buf();
    state
        .runtime
        .spawn_blocking(move || move_old_copies(&data_dir))
        .await
        .map_err(CommandError::internal)?
        .map_err(|error| {
            eprintln!("Couldn't move the server's copies to their own folders: {error}");
            CommandError::new(ErrorCode::Busy, COPY_IN_USE)
        })
}

// The Server side's copy at `root`, made and marked as one if new.
pub fn open_copy(root: &Path, index_cache: &Path) -> CommandResult<Vault> {
    fs::create_dir_all(root).map_err(CommandError::internal)?;
    mark_server_vault(root)?;
    Ok(Vault::open(root, index_cache)?)
}

impl App {
    pub async fn server_info(&self) -> CommandResult<ServerInfo> {
        Ok(info(self).await)
    }

    // Turns the server on or off at `url`; the Server side opens when it is on and signed in, and
    // closes when it is off. A non-HTTPS address is refused unless it is a private tunnel's.
    // Another address waits for an answer when it leaves unsynced edits behind.
    pub async fn set_server(
        &self,
        enabled: bool,
        url: Option<String>,
    ) -> CommandResult<ServerInfo> {
        let url = match url.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(typed) => Some(server_url(typed)?),
        };
        if enabled && url.is_none() {
            let message = "Enter the server’s address first.";
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
        let moves = self.server.settings().await.url != url;
        // Turning the server off opens no copy and forgets no user.
        if enabled || moves {
            finish_moving_copies(self).await?;
        }
        if moves && let Some(url) = url {
            return self.change_or_ask(Change::Address { enabled, url }).await;
        }
        let settings = self
            .server
            .set(enabled, url)
            .await
            .map_err(CommandError::internal)?;
        open_server_side(self, &settings).await?;
        Ok(info(self).await)
    }

    // Whether the server at `url` still needs its first admin, so Settings offers to create one.
    pub async fn server_setup_status(&self, url: String) -> CommandResult<bool> {
        let url = server_url(&url)?;
        self.server
            .needs_admin(&url)
            .await
            .map_err(|error| sign_in_failed(error, WRONG_PASSWORD))
    }

    // Signs this device in at `url` with an email and password, then opens the Server side.
    // A failed try changes nothing. Like every way to sign in, as someone else it waits for an
    // answer when it leaves unsynced edits behind.
    pub async fn sign_in_server(
        &self,
        url: String,
        email: String,
        password: String,
        device_name: String,
    ) -> CommandResult<ServerInfo> {
        let credentials = Credentials::Login {
            email: required(&email, "Enter your email address.")?,
            password: typed_password(password)?,
        };
        self.connect_server(&url, credentials, &device_name, WRONG_PASSWORD)
            .await
    }

    // Makes the first admin of the empty server at `url` and signs this device in as them.
    pub async fn create_server_admin(
        &self,
        url: String,
        name: String,
        email: String,
        password: String,
        device_name: String,
    ) -> CommandResult<ServerInfo> {
        let credentials = Credentials::Setup {
            name: required(&name, "Enter your name.")?,
            email: checked_email(&email).map_err(invalid)?,
            password: typed_password(password)?,
        };
        self.connect_server(&url, credentials, &device_name, WRONG_PASSWORD)
            .await
    }

    // Sets the password an invite or reset link's code allows, once the user confirmed the
    // link, and signs this device in at `url`. A failed try changes nothing.
    pub async fn join_server(
        &self,
        url: String,
        code: String,
        password: String,
        device_name: String,
    ) -> CommandResult<ServerInfo> {
        let credentials = Credentials::Join {
            code: required(&code, "Enter the code from the link.")?,
            password: typed_password(password)?,
        };
        self.connect_server(&url, credentials, &device_name, USED_LINK)
            .await
    }

    // Signs this device in at `url` with a code from another of the user's devices, leaving
    // the password as it is. A failed try changes nothing.
    pub async fn join_server_with_code(
        &self,
        url: String,
        code: String,
        device_name: String,
    ) -> CommandResult<ServerInfo> {
        let credentials = Credentials::Device {
            code: required(&code, "Enter the code from your other device.")?,
        };
        self.connect_server(&url, credentials, &device_name, USED_DEVICE_CODE)
            .await
    }

    async fn connect_server(
        &self,
        url: &str,
        credentials: Credentials,
        device_name: &str,
        refused: &str,
    ) -> CommandResult<ServerInfo> {
        let url = server_url(url)?;
        let device_name = required(device_name, "Enter a name for this device.")?;
        finish_moving_copies(self).await?;
        // Only the server's answer says whom a code or password signs in.
        let paired = self
            .server
            .pair(&url, &credentials, &device_name)
            .await
            .map_err(|error| sign_in_failed(error, refused))?;
        self.change_or_ask(Change::SignIn { url, paired }).await
    }

    // Asks the server at `url` to email a password-reset link to `email` (Forgot password).
    // The server answers alike whether or not the address has an account; one that can't send
    // email is refused saying so.
    pub async fn server_sign_in(&self, url: String, email: String) -> CommandResult<()> {
        let url = server_url(&url)?;
        let email = checked_email(&email).map_err(invalid)?;
        self.server
            .api()
            .sign_in(&url, &email)
            .await
            .map_err(|error| match error {
                ApiError::Code(ErrorCode::PolicyDenied, _) => {
                    CommandError::new(ErrorCode::PolicyDenied, NO_EMAIL)
                }
                ApiError::RateLimited(_) => CommandError::new(
                    ErrorCode::Busy,
                    "Too many reset emails asked for. Wait 15 minutes, then try again.",
                ),
                other => failed(other),
            })
    }

    // Asks the server whether it answers, then reports as sync sees it.
    pub async fn server_status(&self) -> CommandResult<SyncStatus> {
        self.syncer.heard(self.server.reach().await);
        Ok(self.syncer.status())
    }

    // Syncs the Server side (docs/02 §4), joining a round under way, then reports; the spaces
    // sync alongside.
    pub async fn sync_now(&self) -> CommandResult<SyncStatus> {
        self.spaces.request_all();
        self.syncer.sync_and_wait().await;
        Ok(self.syncer.status())
    }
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
