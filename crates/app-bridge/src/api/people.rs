// Joining a server from an invite or password-reset link, Forgot password, People for the
// server's admin, and Peers (docs/06 §3, §11; docs/03 §4). The device token stays in app-core;
// an invite link is handed to the window to copy and is never logged, nor is a password.

use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::settings::{ServerState, server_state};
use crate::core_calls::{Server, on_runtime, typed};

// A `cortexmd://join` link read and checked: the server's address, its host to name it by,
// the code, `reset` when it is for a forgotten password rather than an invite, and `device`
// when another of the user's devices made it, so no password is asked.
#[derive(Deserialize)]
pub struct JoinLink {
    pub server: String,
    pub host: String,
    pub code: String,
    pub reset: bool,
    pub device: bool,
}

// Someone on the server, as its admin sees them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPerson {
    pub user: String,
    pub name: String,
    pub email: String,
    pub admin: bool,
    pub guest: bool,
    pub devices: u32,
    pub invite_pending: bool,
    pub created_at: i64,
}

// An invite: the link to send, and whether the server emailed it too.
#[derive(Deserialize)]
pub struct PersonInvite {
    pub user: String,
    pub link: String,
    pub emailed: bool,
}

// One of the user's Peers; `user` their account on the server, if any.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub email: String,
    pub user: Option<String>,
    pub github_login: Option<String>,
}

// - `kept`: device (no server, so this device keeps them), server (just read) or saved (the
//   server's as last read, as it isn't answering).
#[derive(Deserialize)]
pub struct PeerList {
    pub peers: Vec<Peer>,
    pub kept: String,
}

impl CortexApp {
    // A link opened from another app (the command line or the OS): kept until the window
    // takes it, then the window hears `join-link`.
    #[flutter_rust_bridge::frb(sync)]
    pub fn join_link_arrived(&self, text: String) {
        self.app.join_link_arrived(&text);
    }

    // The link opened from another app, once; None when none waits. A link that can't be used
    // is refused saying why.
    #[flutter_rust_bridge::frb(sync)]
    pub fn take_join_link(&self) -> Result<Option<JoinLink>, BridgeError> {
        match self.app.take_join_link()? {
            Some(link) => Ok(Some(typed(link)?)),
            None => Ok(None),
        }
    }

    // A link pasted into Settings, read as an opened one is.
    #[flutter_rust_bridge::frb(sync)]
    pub fn read_join_link(&self, text: String) -> Result<JoinLink, BridgeError> {
        typed(app_core::join_link::read_join_link(text)?)
    }

    // Sets the password a link's code allows and signs this device in at `server`, once the
    // user confirmed; a used or expired code changes nothing.
    pub async fn join_server(
        &self,
        server: String,
        code: String,
        password: String,
        device_name: String,
    ) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let joined = app.join_server(server, code, password, device_name).await?;
            Ok(server_state(typed::<Server>(joined)?))
        })
        .await
    }

    // Signs this device in at `server` with a code from another of the user's devices; a used,
    // expired or mistyped code changes nothing.
    pub async fn join_server_with_code(
        &self,
        server: String,
        code: String,
        device_name: String,
    ) -> Result<ServerState, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let joined = app.join_server_with_code(server, code, device_name).await?;
            Ok(server_state(typed::<Server>(joined)?))
        })
        .await
    }

    // Forgot password: asks the server at `server` to email a reset link; it answers alike
    // whether or not the address has an account.
    pub async fn sign_in_by_email(&self, server: String, email: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.server_sign_in(server, email).await?) }).await
    }

    pub async fn server_people(&self) -> Result<Vec<ServerPerson>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.server_people().await?) }).await
    }

    pub async fn invite_person(
        &self,
        name: String,
        email: String,
    ) -> Result<PersonInvite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.server_invite_person(name, email).await?) }).await
    }

    // A fresh invite for someone already on the server.
    pub async fn reinvite_person(&self, user: String) -> Result<PersonInvite, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.server_reinvite_person(user).await?) }).await
    }

    // Makes a guest a full user.
    pub async fn promote_person(&self, user: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.server_promote_person(user).await?) }).await
    }

    // Removes someone with their devices, agent tokens and access.
    pub async fn remove_person(&self, user: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.server_remove_person(user).await?) }).await
    }

    pub async fn peers(&self) -> Result<PeerList, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.peers_list().await?) }).await
    }

    pub async fn add_peer(
        &self,
        name: String,
        email: String,
        github_login: Option<String>,
    ) -> Result<Peer, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.peer_add(name, email, github_login).await?) }).await
    }

    // Changes the fields given; an empty `github_login` clears it.
    pub async fn edit_peer(
        &self,
        id: String,
        name: Option<String>,
        email: Option<String>,
        github_login: Option<String>,
    ) -> Result<Peer, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.peer_edit(id, name, email, github_login).await?) }).await
    }

    // Removing a peer changes nobody's access.
    pub async fn remove_peer(&self, id: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.peer_remove(id).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn an_opened_link_waits_once_and_a_bad_one_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        assert!(app.take_join_link().unwrap().is_none());
        app.join_link_arrived(
            "cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code=ABCDE-FGHIJ".to_owned(),
        );
        let link = app.take_join_link().unwrap().unwrap();
        assert_eq!(link.host, "notes.example.com");
        assert_eq!(link.code, "ABCDE-FGHIJ");
        assert!(app.take_join_link().unwrap().is_none());
        app.join_link_arrived("https://example.com".to_owned());
        let refused = app.take_join_link().err().unwrap();
        assert_eq!(refused.code, "PATH_INVALID");
        assert!(
            refused
                .message
                .starts_with("That isn’t a CortexMD invite link.")
        );
    }

    #[test]
    fn a_pasted_link_reads_as_an_opened_one() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let link = app
            .read_join_link("cortexmd://join?server=https://a.example.com&code=K1".to_owned())
            .unwrap();
        assert_eq!(link.server, "https://a.example.com");
        assert!(!link.reset);
        let reset = app
            .read_join_link(
                "cortexmd://join?server=https://a.example.com&code=K1&reset=1".to_owned(),
            )
            .unwrap();
        assert!(reset.reset);
        assert!(!reset.device);
        let device = app
            .read_join_link(
                "cortexmd://join?server=https://a.example.com&code=K1&device=1".to_owned(),
            )
            .unwrap();
        assert!(device.device);
        assert!(app.read_join_link("cortexmd://pair".to_owned()).is_err());
    }

    #[test]
    fn a_code_join_without_a_code_or_name_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let join = |code: &str, name: &str| {
            runtime()
                .block_on(app.join_server_with_code(
                    "https://a.example.com".to_owned(),
                    code.to_owned(),
                    name.to_owned(),
                ))
                .err()
                .unwrap()
                .message
        };
        assert_eq!(join(" ", "Phone"), "Enter the code from your other device.");
        assert_eq!(join("ABCDE-FGHJK", " "), "Enter a name for this device.");
        let state = runtime().block_on(app.server_state()).unwrap();
        assert!(!state.enabled);
    }

    #[test]
    fn without_a_server_peers_live_on_this_device() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (added, listed, edited, after) = runtime().block_on(async {
            let added = app
                .add_peer("Grace".to_owned(), "grace@example.com".to_owned(), None)
                .await
                .unwrap();
            let listed = app.peers().await.unwrap();
            let edited = app
                .edit_peer(added.id.clone(), None, None, Some("grace-h".to_owned()))
                .await
                .unwrap();
            app.remove_peer(added.id.clone()).await.unwrap();
            let after = app.peers().await.unwrap();
            (added, listed, edited, after)
        });
        assert_eq!(added.name, "Grace");
        assert_eq!(listed.kept, "device");
        assert_eq!(listed.peers.len(), 1);
        assert_eq!(edited.github_login.as_deref(), Some("grace-h"));
        assert!(after.peers.is_empty());
    }

    #[test]
    fn a_join_without_a_password_or_name_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let join = |password: &str, name: &str| {
            runtime()
                .block_on(app.join_server(
                    "https://a.example.com".to_owned(),
                    "K1".to_owned(),
                    password.to_owned(),
                    name.to_owned(),
                ))
                .err()
                .unwrap()
                .message
        };
        assert_eq!(join("", "Laptop"), "Enter a password.");
        assert_eq!(
            join("violet kettle orbit", " "),
            "Enter a name for this device."
        );
        let state = runtime().block_on(app.server_state()).unwrap();
        assert!(!state.enabled);
    }
}
