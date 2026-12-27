// Settings' Server, Account, Devices and Agent tokens sections (docs/03 §4) over app-core's
// server commands. The device token never leaves app-core; a new agent token's secret is
// handed to the window once and never logged.

use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{Device, MadeToken, Me, Server, Token, on_runtime, side_named, typed};

// What Settings → Server shows.
// - `active`: the Server side is open.
// - `signed_in`: this device has its token now; without it, Settings asks to sign in.
// - `token_saved`: false without a credential store, so signing in lasts this session.
// - `left_edits`: the sign-in or new address just asked for waits for `leave_edits`, as it
//   leaves these unsynced edits behind.
pub struct ServerState {
    pub left_edits: Option<LeftEdits>,
    pub enabled: bool,
    pub url: Option<String>,
    pub user: Option<String>,
    pub device_id: Option<String>,
    pub active: bool,
    pub signed_in: bool,
    pub token_saved: bool,
}

// Unsynced edits to spaces and shared pages that stop showing once a change is made.
// - `user`, `url`: whose they are, and the server they are for.
// - `places`: the spaces and shared pages holding them, by name.
// - `pages`: how many pages, 0 when that couldn't be read.
// - `next_url`, `next_user`: what comes instead; no user when only the address changes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftEdits {
    pub user: String,
    pub url: String,
    pub places: Vec<String>,
    pub pages: u32,
    pub next_url: String,
    pub next_user: Option<String>,
}

// `can_email`: the server can send email, so Forgot password is offered.
pub struct Account {
    pub name: String,
    pub email: String,
    pub admin: bool,
    pub guest: bool,
    pub can_email: bool,
}

// A device signed in as the user; times in unix seconds.
pub struct DeviceEntry {
    pub device_id: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub current: bool,
}

// A code that signs another of the user's devices in, the link carrying it and the server's
// address; `expires_at` in unix seconds. Shown once, never logged.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDeviceCode {
    pub link: String,
    pub code: String,
    pub server: String,
    pub expires_at: i64,
}

pub struct AgentTokenEntry {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

// Whether the server answers this device: offline when nothing answered in time, refused
// when it no longer accepts the device (sign in again).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncReach {
    Online,
    Offline,
    Refused,
}

// What sync is doing: `UpdateRequired` while the server needs a newer CortexMD, `Failed`
// after a disk error, until the next change tries again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    Idle,
    Syncing,
    UpdateRequired,
    Failed,
}

// The Server side's sync, as the sidebar's sync mark shows it (docs/03 §4); the same shape
// as the `sync-status` event's payload.
// - `reach`: None while the server is off or this device isn't signed in.
// - `last_synced`: unix seconds, None until a round finishes this session.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub reach: Option<SyncReach>,
    pub state: SyncState,
    pub last_synced: Option<i64>,
}

// A token just made: the only time its secret is shown.
pub struct NewAgentToken {
    pub id: String,
    pub name: String,
    pub token: String,
}

pub(crate) fn server_state(server: Server) -> ServerState {
    ServerState {
        left_edits: server.left_edits,
        enabled: server.enabled,
        url: server.url,
        user: server.user,
        device_id: server.device_id,
        active: server.active,
        signed_in: server.signed_in,
        token_saved: server.token_saved,
    }
}

fn account(me: Me) -> Account {
    Account {
        name: me.name,
        email: me.email,
        admin: me.admin,
        guest: me.guest,
        can_email: me.can_email,
    }
}

impl CortexApp {
    pub async fn server_state(&self) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(server_state(typed(app.server_info().await?)?)) }).await
    }

    // Asks the server whether it answers, then says what sync is doing; later changes come as
    // `sync-status` events.
    pub async fn sync_status(&self) -> Result<SyncStatus, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.server_status().await?) }).await
    }

    // Turns the server on or off at `url`; a plain http address outside a private tunnel is
    // refused, saying why.
    pub async fn set_server(
        &self,
        enabled: bool,
        url: Option<String>,
    ) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(server_state(typed(app.set_server(enabled, url).await?)?)) })
            .await
    }

    // The user's answer when a sign-in or new address came back with `left_edits`: `go_on`
    // makes the change, else it is dropped.
    pub async fn leave_edits(&self, go_on: bool) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(server_state(typed(app.leave_edits(go_on).await?)?)) }).await
    }

    // The user's answer about the `count` files a `held-removals` event said wait on `side`:
    // `keep` puts them back on the server, else they are removed here.
    pub async fn answer_removals(
        &self,
        side: String,
        count: u32,
        keep: bool,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move { Ok(app.answer_removals(side, count as usize, keep).await?) }).await
    }

    // Whether the server at `server` still needs its first admin, so Settings offers to create
    // one rather than sign in.
    pub async fn server_needs_admin(&self, server: String) -> Result<bool, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.server_setup_status(server).await?) }).await
    }

    // Signs this device in at `server` with an email and password. The password goes to
    // app-core and the server only, and is never logged.
    pub async fn sign_in_to_server(
        &self,
        server: String,
        email: String,
        password: String,
        device_name: String,
    ) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let signed_in = app
                .sign_in_server(server, email, password, device_name)
                .await?;
            Ok(server_state(typed(signed_in)?))
        })
        .await
    }

    // Makes the first admin of the empty server at `server` and signs this device in as them.
    pub async fn create_server_admin(
        &self,
        server: String,
        name: String,
        email: String,
        password: String,
        device_name: String,
    ) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let made = app
                .create_server_admin(server, name, email, password, device_name)
                .await?;
            Ok(server_state(typed(made)?))
        })
        .await
    }

    pub async fn account(&self) -> Result<Account, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(account(typed(app.server_me().await?)?)) }).await
    }

    // Sets the name others see; a refusal comes back in words.
    pub async fn rename_account(&self, name: String) -> Result<Account, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(account(typed(app.server_rename_me(name).await?)?)) }).await
    }

    pub async fn devices(&self) -> Result<Vec<DeviceEntry>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let devices: Vec<Device> = typed(app.server_devices().await?)?;
            Ok(devices
                .into_iter()
                .map(|device| DeviceEntry {
                    device_id: device.device_id,
                    name: device.name,
                    created_at: device.created_at,
                    last_seen_at: device.last_seen_at,
                    current: device.current,
                })
                .collect())
        })
        .await
    }

    // A new code for adding a device, replacing any open one.
    pub async fn add_device(&self) -> Result<NewDeviceCode, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.server_add_device().await?) }).await
    }

    // Revokes a device. Revoking this one signs out here and closes the Server side, giving
    // the settings after; another, None.
    pub async fn revoke_device(
        &self,
        device_id: String,
    ) -> Result<Option<ServerState>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let after: Option<Server> = typed(app.server_revoke_device(device_id).await?)?;
            Ok(after.map(server_state))
        })
        .await
    }

    pub async fn agent_tokens(&self) -> Result<Vec<AgentTokenEntry>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let tokens: Vec<Token> = typed(app.server_agent_tokens().await?)?;
            Ok(tokens
                .into_iter()
                .map(|token| AgentTokenEntry {
                    id: token.id,
                    name: token.name,
                    created_at: token.created_at,
                    last_used_at: token.last_used_at,
                })
                .collect())
        })
        .await
    }

    pub async fn create_agent_token(&self, name: String) -> Result<NewAgentToken, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let made = app.server_create_agent_token(name).await?;
            // Read without `typed`, whose failure log could quote the secret.
            let made: MadeToken = serde_json::to_value(made)
                .and_then(serde_json::from_value)
                .map_err(|_| BridgeError::internal("A new agent token's answer didn't read."))?;
            Ok(NewAgentToken {
                id: made.id,
                name: made.name,
                token: made.token,
            })
        })
        .await
    }

    pub async fn revoke_agent_token(&self, id: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.server_revoke_agent_token(id).await?) }).await
    }

    // The app's version from app/pubspec.yaml, for Settings → About.
    #[flutter_rust_bridge::frb(sync)]
    pub fn app_version(&self) -> String {
        app_core::updater::APP_VERSION.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::StartPaths;
    use crate::runtime::runtime;

    #[test]
    fn without_a_server_settings_say_to_sign_in_first() {
        let dir = tempfile::tempdir().unwrap();
        let app = CortexApp::start(StartPaths {
            data_dir: dir.path().join("data").display().to_string(),
            cache_dir: dir.path().join("cache").display().to_string(),
            home: Some(dir.path().display().to_string()),
            default_vault: dir.path().join("CortexMD").display().to_string(),
            isolated: true,
        })
        .unwrap();
        let (state, account, refused, empty) = runtime().block_on(async {
            let state = app.server_state().await.unwrap();
            let account = app.account().await.err().unwrap();
            let refused = app
                .set_server(true, Some("http://example.com".to_owned()))
                .await
                .err()
                .unwrap();
            let empty = app
                .sign_in_to_server(
                    "https://notes.example.com".to_owned(),
                    "alice@example.com".to_owned(),
                    String::new(),
                    "Laptop".to_owned(),
                )
                .await
                .err()
                .unwrap();
            (state, account, refused, empty)
        });
        assert!(!state.enabled && !state.active && !state.signed_in);
        assert_eq!(account.message, "Turn on Server and sign in first.");
        assert_eq!(refused.code, "PATH_INVALID");
        // An empty password is refused before anything is sent.
        assert_eq!(empty.message, "Enter a password.");
    }

    #[test]
    fn without_a_server_sync_is_idle_and_unreached() {
        let dir = tempfile::tempdir().unwrap();
        let app = CortexApp::start(StartPaths {
            data_dir: dir.path().join("data").display().to_string(),
            cache_dir: dir.path().join("cache").display().to_string(),
            home: Some(dir.path().display().to_string()),
            default_vault: dir.path().join("CortexMD").display().to_string(),
            isolated: true,
        })
        .unwrap();
        let status = runtime().block_on(app.sync_status()).unwrap();
        assert_eq!(
            status,
            SyncStatus {
                reach: None,
                state: SyncState::Idle,
                last_synced: None,
            }
        );
    }
}
