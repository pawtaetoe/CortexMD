// Settings → Peers and the people pickers (docs/06 §11): the user's Peers on the server when
// one is on and paired, else on this device. Device Peers go up with `peers/import` the first
// time the server answers, and the server's list is kept on the device for offline pickers.

use serde::Serialize;
use tauri::State;
use vault_core::ErrorCode;

use crate::AppState;
use crate::account_commands::{REFUSED, failed, invalid, segment};
use crate::commands::{CommandError, CommandResult};
use crate::peers::{Peer, PeerBook, PeerChange, PeerDraft, PeerError, sorted};
use crate::server_api::ApiError;
use crate::server_link::{ServerLink, Session};

// Where the list shown came from.
// - `device`: no server, so this device keeps them.
// - `server`: the server's, just read.
// - `saved`: the server's as last read (with any not yet uploaded), as it isn't answering.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kept {
    Device,
    Server,
    Saved,
}

#[derive(Debug, Serialize)]
pub struct PeerList {
    peers: Vec<Peer>,
    kept: Kept,
}

fn duplicate(error: ApiError) -> CommandError {
    match error {
        ApiError::Code(ErrorCode::AlreadyExists, _) => invalid(PeerError::Duplicate),
        other => failed(other),
    }
}

fn kept(result: std::io::Result<Result<Peer, PeerError>>) -> CommandResult<Peer> {
    result.map_err(CommandError::internal)?.map_err(invalid)
}

// The saved list for whoever the settings name, with the Peers not uploaded yet.
async fn saved(link: &ServerLink, book: &PeerBook) -> PeerList {
    let settings = link.settings().await;
    let cached = settings
        .url
        .zip(settings.user)
        .and_then(|(url, user)| book.cached(&url, &user));
    let mut peers = cached.unwrap_or_default();
    peers.extend(book.device());
    PeerList {
        peers: sorted(peers),
        kept: Kept::Saved,
    }
}

pub(crate) async fn list(link: &ServerLink, book: &PeerBook) -> CommandResult<PeerList> {
    let session = match link.session().await {
        None => {
            return Ok(PeerList {
                peers: book.device(),
                kept: Kept::Device,
            });
        }
        Some(Err(_)) => return Ok(saved(link, book).await),
        Some(Ok(session)) => session,
    };
    let device = book.device();
    let read = if device.is_empty() {
        link.api().get(&session, "/api/v1/peers").await
    } else {
        let uploads: Vec<PeerDraft> = device
            .into_iter()
            .map(|peer| PeerDraft {
                name: peer.name,
                email: peer.email,
                github_login: peer.github_login,
            })
            .collect();
        let path = "/api/v1/peers/import";
        let merged: Result<Vec<Peer>, _> = link.api().post(&session, path, &uploads).await;
        if let Ok(peers) = &merged {
            book.uploaded(&session.url, &session.user, peers.clone())
                .map_err(CommandError::internal)?;
        }
        merged
    };
    match read {
        Ok(peers) => {
            if let Err(error) = book.keep(&session.url, &session.user, peers.clone()) {
                eprintln!("Couldn't keep the Peers for offline use: {error}");
            }
            Ok(PeerList {
                peers: sorted(peers),
                kept: Kept::Server,
            })
        }
        Err(ApiError::Offline) => Ok(saved(link, book).await),
        Err(error) => Err(failed(error)),
    }
}

// The server and token for a change, which needs the server answering.
async fn change_session(link: &ServerLink) -> CommandResult<Option<Session>> {
    match link.session().await {
        None => Ok(None),
        Some(Ok(session)) => Ok(Some(session)),
        Some(Err(_)) => Err(CommandError::new(ErrorCode::ServerOffline, REFUSED)),
    }
}

// Brings the offline copy in line with a change the server made.
fn follow(book: &PeerBook, session: &Session, change: impl FnOnce(&mut Vec<Peer>)) {
    let mut peers = book.cached(&session.url, &session.user).unwrap_or_default();
    change(&mut peers);
    if let Err(error) = book.keep(&session.url, &session.user, peers) {
        eprintln!("Couldn't keep the Peers for offline use: {error}");
    }
}

pub(crate) async fn add(
    link: &ServerLink,
    book: &PeerBook,
    draft: PeerDraft,
) -> CommandResult<Peer> {
    let Some(session) = change_session(link).await? else {
        return kept(book.add(draft));
    };
    let peer: Peer = link
        .api()
        .post(&session, "/api/v1/peers", &draft)
        .await
        .map_err(duplicate)?;
    follow(book, &session, |peers| peers.push(peer.clone()));
    Ok(peer)
}

pub(crate) async fn edit(
    link: &ServerLink,
    book: &PeerBook,
    id: &str,
    change: PeerChange,
) -> CommandResult<Peer> {
    let Some(session) = change_session(link).await? else {
        return kept(book.edit(id, &change));
    };
    let path = format!("/api/v1/peers/{}", segment(id));
    let peer: Peer = link
        .api()
        .patch(&session, &path, &change)
        .await
        .map_err(duplicate)?;
    follow(book, &session, |peers| {
        peers.retain(|each| each.id != peer.id);
        peers.push(peer.clone());
    });
    Ok(peer)
}

pub(crate) async fn remove(link: &ServerLink, book: &PeerBook, id: &str) -> CommandResult<()> {
    let Some(session) = change_session(link).await? else {
        return book
            .remove(id)
            .map_err(CommandError::internal)?
            .map_err(invalid);
    };
    let path = format!("/api/v1/peers/{}", segment(id));
    link.api().delete(&session, &path).await.map_err(failed)?;
    follow(book, &session, |peers| peers.retain(|each| each.id != id));
    Ok(())
}

// `{ peers, kept }`: the Peers by name, and where they came from (`Kept`).
#[tauri::command]
pub async fn peers_list(state: State<'_, AppState>) -> CommandResult<PeerList> {
    list(&state.server, &state.peers).await
}

#[tauri::command]
pub async fn peer_add(
    state: State<'_, AppState>,
    name: String,
    email: String,
    github_login: Option<String>,
) -> CommandResult<Peer> {
    let draft = PeerDraft::checked(&name, &email, github_login.as_deref()).map_err(invalid)?;
    add(&state.server, &state.peers, draft).await
}

// Changes the fields given; a blank `githubLogin` clears it.
#[tauri::command]
pub async fn peer_edit(
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    email: Option<String>,
    github_login: Option<String>,
) -> CommandResult<Peer> {
    let change = PeerChange::checked(
        name.as_deref(),
        email.as_deref(),
        github_login.as_deref().map(Some),
    )
    .map_err(invalid)?;
    edit(&state.server, &state.peers, &id, change).await
}

#[tauri::command]
pub async fn peer_remove(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    remove(&state.server, &state.peers, &id).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::routing::{get, post};
    use serde_json::{Value, json};

    use super::*;
    use crate::agent_token::tests::MemoryStore;
    use crate::server_api::tests::serve;

    // A server pairing `alice` and keeping her Peers, recording each upload.
    async fn peer_server(uploads: Arc<Mutex<Vec<Value>>>) -> (String, tokio::task::AbortHandle) {
        let listed = json!([{ "id": 1, "name": "Bea", "email": "bea@example.com", "user": "bea", "githubLogin": "bea-k" }]);
        let on_list = listed.clone();
        let app = Router::new()
            .route(
                "/api/v1/pair",
                post(|| async {
                    axum::Json(
                        json!({ "user": "alice", "device_id": "alice-laptop", "token": "cxd_a_b" }),
                    )
                }),
            )
            .route(
                "/api/v1/peers",
                get(move || async move { axum::Json(on_list) }),
            )
            .route(
                "/api/v1/peers/import",
                post(move |axum::Json(body): axum::Json<Value>| async move {
                    uploads.lock().unwrap().push(body);
                    axum::Json(listed)
                }),
            );
        serve(app).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn device_peers_go_up_once_and_the_servers_list_stays_for_offline_use() {
        let uploads = Arc::new(Mutex::new(Vec::new()));
        let (url, server) = peer_server(Arc::clone(&uploads)).await;
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new(true));
        let link = ServerLink::new(dir.path().to_path_buf(), store.clone());
        let book = PeerBook::load(dir.path());

        // No server: kept on the device.
        let draft = PeerDraft::checked("Bea", "BEA@example.com", None).unwrap();
        add(&link, &book, draft).await.unwrap();
        let before = list(&link, &book).await.unwrap();
        assert_eq!(before.kept, Kept::Device);
        assert_eq!(before.peers.len(), 1);

        link.join(&url, "ABCDE-FGHIJ", "Laptop").await.unwrap();
        let after = list(&link, &book).await.unwrap();
        assert_eq!(after.kept, Kept::Server);
        assert_eq!(after.peers[0].user.as_deref(), Some("bea"));
        assert_eq!(after.peers[0].id, "1");
        assert_eq!(
            *uploads.lock().unwrap(),
            [json!([{ "name": "Bea", "email": "BEA@example.com", "githubLogin": null }])]
        );
        assert!(book.device().is_empty());
        // Uploaded once only.
        list(&link, &book).await.unwrap();
        assert_eq!(uploads.lock().unwrap().len(), 1);

        // The server gone (a fresh client, so no kept connection answers), the pickers still
        // have the list, with a peer added meanwhile waiting to go up.
        server.abort();
        let next = ServerLink::new(dir.path().to_path_buf(), store);
        next.load_token().await;
        let reloaded = PeerBook::load(dir.path());
        assert!(
            add(
                &next,
                &reloaded,
                PeerDraft::checked("Cy", "c@x", None).unwrap()
            )
            .await
            .is_err()
        );
        let offline = list(&next, &reloaded).await.unwrap();
        assert_eq!(offline.kept, Kept::Saved);
        assert_eq!(offline.peers, after.peers);
    }

    #[tokio::test]
    async fn a_duplicate_email_on_the_server_reads_as_one() {
        let app = Router::new()
            .route(
                "/api/v1/pair",
                post(|| async {
                    axum::Json(
                        json!({ "user": "alice", "device_id": "alice-laptop", "token": "cxd_a_b" }),
                    )
                }),
            )
            .route(
                "/api/v1/peers",
                post(|| async {
                    let body = json!({ "code": "ALREADY_EXISTS" });
                    (axum::http::StatusCode::CONFLICT, axum::Json(body))
                }),
            );
        let (url, _server) = serve(app).await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        link.join(&url, "ABCDE-FGHIJ", "Laptop").await.unwrap();
        let draft = PeerDraft::checked("Bea", "bea@example.com", None).unwrap();
        let error = add(&link, &PeerBook::load(dir.path()), draft)
            .await
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::AlreadyExists);
        assert_eq!(
            error.message(),
            Some("A peer with that email is already in your list.")
        );
    }
}
