// Settings → Account, Devices, Agent tokens and People (docs/03 §4, docs/06 §3, §4): the
// server's account routes, through `ServerApi` with this device's token.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use vault_core::ErrorCode;

use crate::AppState;
use crate::commands::{CommandError, CommandResult};
use crate::join_link;
use crate::peers::{PeerError, checked_email};
use crate::server_api::ApiError;
use crate::server_commands::{ServerInfo, info, open_server_side};
use crate::server_link::{ServerLink, Session};

const MAX_NAME_LEN: usize = 100;

pub(crate) const REFUSED: &str =
    "The server no longer accepts this device. Pair it again in Settings → Server.";
const NOT_PAIRED: &str = "Turn on Server and pair this device first.";
const ADMIN_ONLY: &str = "Only the server’s admin can do that.";
const UNEXPECTED: &str =
    "The server answered in a way CortexMD doesn’t understand. Check that both are up to date.";

// The server and this device's token, or why there are none.
pub(crate) async fn session(link: &ServerLink) -> CommandResult<Session> {
    match link.session().await {
        Some(Ok(session)) => Ok(session),
        Some(Err(_)) => Err(CommandError::new(ErrorCode::ServerOffline, REFUSED)),
        None => Err(CommandError::new(ErrorCode::NotFound, NOT_PAIRED)),
    }
}

// A failed call in words for the user; codes a route gives its own meaning are worded by
// its caller first.
pub(crate) fn failed(error: ApiError) -> CommandError {
    match error {
        ApiError::Offline => CommandError::coded(ErrorCode::ServerOffline),
        ApiError::Refused => CommandError::new(ErrorCode::ServerOffline, REFUSED),
        ApiError::RateLimited(_) => CommandError::new(
            ErrorCode::Busy,
            "Too many tries. Wait a few minutes, then try again.",
        ),
        ApiError::Code(ErrorCode::PolicyDenied, _) => {
            CommandError::new(ErrorCode::PolicyDenied, ADMIN_ONLY)
        }
        ApiError::Code(ErrorCode::NotFound, _) => CommandError::new(
            ErrorCode::NotFound,
            "That isn’t on the server anymore. Close Settings and open it again to see what is.",
        ),
        ApiError::Code(ErrorCode::PathInvalid, _) => CommandError::new(
            ErrorCode::PathInvalid,
            "The server can’t use what was entered. Check it, then try again.",
        ),
        ApiError::Code(code, _) => {
            eprintln!("The server refused an account call: {}", code.as_str());
            CommandError::new(code, "The server couldn’t do that. Try again in a moment.")
        }
        ApiError::Unexpected(_) => CommandError::new(ErrorCode::Internal, UNEXPECTED),
    }
}

// An entry the user typed that can't be used.
pub(crate) fn invalid(error: PeerError) -> CommandError {
    match error {
        PeerError::Invalid(why) => CommandError::new(ErrorCode::PathInvalid, why),
        PeerError::Duplicate => CommandError::new(
            ErrorCode::AlreadyExists,
            "A peer with that email is already in your list.",
        ),
        PeerError::NotFound => CommandError::coded(ErrorCode::NotFound),
    }
}

// One part of a route's path, as sent.
pub(crate) fn segment(text: &str) -> String {
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}

pub(crate) fn checked_name(name: &str, what: &'static str) -> CommandResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::new(ErrorCode::PathInvalid, what));
    }
    if name.chars().count() > MAX_NAME_LEN {
        let message = "That name is too long. Use 100 characters or fewer.";
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    Ok(name.to_owned())
}

// Who this device acts for. Times everywhere are unix seconds.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    user: String,
    name: String,
    email: String,
    admin: bool,
    guest: bool,
    device_id: String,
    can_email: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    device_id: String,
    name: String,
    created_at: i64,
    last_seen_at: Option<i64>,
    current: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    code: String,
    expires_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToken {
    #[serde(deserialize_with = "crate::peers::id_text")]
    id: String,
    name: String,
    created_at: i64,
    last_used_at: Option<i64>,
}

// A new agent token: the only time its secret is shown.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAgentToken {
    #[serde(deserialize_with = "crate::peers::id_text")]
    id: String,
    name: String,
    token: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    user: String,
    name: String,
    email: String,
    admin: bool,
    guest: bool,
    devices: u32,
    invite_pending: bool,
    created_at: i64,
}

#[derive(Deserialize)]
struct InviteAnswer {
    user: String,
    code: String,
    emailed: bool,
}

// An invite: the link to copy, and whether it was emailed too.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    user: String,
    link: String,
    emailed: bool,
}

fn invite(session: &Session, answer: InviteAnswer) -> Invite {
    Invite {
        link: join_link::build(&session.url, &answer.code),
        user: answer.user,
        emailed: answer.emailed,
    }
}

pub(crate) async fn me(link: &ServerLink) -> CommandResult<Me> {
    let session = session(link).await?;
    link.api().get(&session, "/api/v1/me").await.map_err(failed)
}

#[tauri::command]
pub async fn server_me(state: State<'_, AppState>) -> CommandResult<Me> {
    me(&state.server).await
}

#[tauri::command]
pub async fn server_devices(state: State<'_, AppState>) -> CommandResult<Vec<Device>> {
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.get(&session, "/api/v1/devices").await.map_err(failed)
}

// Revokes a device; true when it was this one, which is then signed out here.
pub(crate) async fn revoke_device(link: &ServerLink, device_id: &str) -> CommandResult<bool> {
    let session = session(link).await?;
    let path = format!("/api/v1/devices/{}", segment(device_id));
    link.api().delete(&session, &path).await.map_err(failed)?;
    let this_device = link.settings().await.device_id.as_deref() == Some(device_id);
    if this_device {
        link.sign_out().await.map_err(CommandError::internal)?;
    }
    Ok(this_device)
}

// Revoking this device closes the Server side and resolves to the server settings after;
// another device, to null.
#[tauri::command]
pub async fn server_revoke_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
) -> CommandResult<Option<ServerInfo>> {
    if !revoke_device(&state.server, &device_id).await? {
        return Ok(None);
    }
    let settings = state.server.settings().await;
    open_server_side(&app, &state, &settings).await?;
    state.syncer.heard(None);
    Ok(Some(info(&state).await))
}

#[tauri::command]
pub async fn server_device_code(state: State<'_, AppState>) -> CommandResult<DeviceCode> {
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.post_empty(&session, "/api/v1/devices/code")
        .await
        .map_err(failed)
}

#[tauri::command]
pub async fn server_agent_tokens(state: State<'_, AppState>) -> CommandResult<Vec<AgentToken>> {
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.get(&session, "/api/v1/agent-tokens")
        .await
        .map_err(failed)
}

#[tauri::command]
pub async fn server_create_agent_token(
    state: State<'_, AppState>,
    name: String,
) -> CommandResult<NewAgentToken> {
    let name = checked_name(&name, "Name the token after the agent that will use it.")?;
    let session = session(&state.server).await?;
    let body = serde_json::json!({ "name": name });
    let api = state.server.api();
    api.post(&session, "/api/v1/agent-tokens", &body)
        .await
        .map_err(failed)
}

#[tauri::command]
pub async fn server_revoke_agent_token(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<()> {
    let session = session(&state.server).await?;
    let path = format!("/api/v1/agent-tokens/{}", segment(&id));
    state
        .server
        .api()
        .delete(&session, &path)
        .await
        .map_err(failed)
}

#[tauri::command]
pub async fn server_people(state: State<'_, AppState>) -> CommandResult<Vec<Person>> {
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.get(&session, "/api/v1/admin/people")
        .await
        .map_err(failed)
}

// Makes a full user with an invite; resolves to the link to copy and whether it was emailed.
pub(crate) async fn invite_person(
    link: &ServerLink,
    name: &str,
    email: &str,
) -> CommandResult<Invite> {
    let name = checked_name(name, "Enter the person’s name.")?;
    let email = checked_email(email).map_err(invalid)?;
    let session = session(link).await?;
    let body = serde_json::json!({ "name": name, "email": email });
    let answer = link
        .api()
        .post(&session, "/api/v1/admin/people", &body)
        .await
        .map_err(|error| match error {
            ApiError::Code(ErrorCode::AlreadyExists, _) => CommandError::new(
                ErrorCode::AlreadyExists,
                "Someone with that email is already on the server.",
            ),
            other => failed(other),
        })?;
    Ok(invite(&session, answer))
}

#[tauri::command]
pub async fn server_invite_person(
    state: State<'_, AppState>,
    name: String,
    email: String,
) -> CommandResult<Invite> {
    invite_person(&state.server, &name, &email).await
}

// A fresh invite for someone already on the server, as when they lost every device.
#[tauri::command]
pub async fn server_reinvite_person(
    state: State<'_, AppState>,
    user: String,
) -> CommandResult<Invite> {
    let session = session(&state.server).await?;
    let path = format!("/api/v1/admin/people/{}/invite", segment(&user));
    let answer = state
        .server
        .api()
        .post_empty(&session, &path)
        .await
        .map_err(failed)?;
    Ok(invite(&session, answer))
}

// Makes a guest a full user with a personal vault.
#[tauri::command]
pub async fn server_promote_person(state: State<'_, AppState>, user: String) -> CommandResult<()> {
    let session = session(&state.server).await?;
    let path = format!("/api/v1/admin/people/{}/promote", segment(&user));
    state
        .server
        .api()
        .post_done(&session, &path)
        .await
        .map_err(failed)
}

// Removes someone with their devices, agent tokens and Peers; the admin can't remove themself.
#[tauri::command]
pub async fn server_remove_person(state: State<'_, AppState>, user: String) -> CommandResult<()> {
    let session = session(&state.server).await?;
    let path = format!("/api/v1/admin/people/{}", segment(&user));
    state
        .server
        .api()
        .delete(&session, &path)
        .await
        .map_err(|error| match error {
            ApiError::Code(ErrorCode::PolicyDenied, _) => CommandError::new(
                ErrorCode::PolicyDenied,
                "You can’t remove yourself. Another admin would have to.",
            ),
            other => failed(other),
        })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::Path;
    use axum::routing::{delete, get, post};
    use serde_json::{Value, json};

    use super::*;
    use crate::agent_token::tests::MemoryStore;
    use crate::server_api::tests::serve;

    // A server pairing `alice` as `alice-laptop`, with the routes each test adds.
    async fn paired(routes: Router) -> (ServerLink, tempfile::TempDir) {
        let app = routes.route(
            "/api/v1/pair",
            post(|| async {
                axum::Json(
                    json!({ "user": "alice", "device_id": "alice-laptop", "token": "cxd_a_b" }),
                )
            }),
        );
        let (url, _) = serve(app).await;
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        link.join(&url, "ABCDE-FGHIJ", "Laptop").await.unwrap();
        (link, dir)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_asked_before_pairing() {
        let dir = tempfile::tempdir().unwrap();
        let link = ServerLink::new(dir.path().to_path_buf(), Arc::new(MemoryStore::new(true)));
        let error = me(&link).await.unwrap_err();
        assert_eq!(error.message(), Some(NOT_PAIRED));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn me_reads_who_this_device_acts_for() {
        let routes = Router::new().route(
            "/api/v1/me",
            get(|| async {
                axum::Json(json!({
                    "user": "alice", "name": "Alice", "email": "alice@example.com",
                    "admin": true, "guest": false, "deviceId": "alice-laptop", "canEmail": false,
                }))
            }),
        );
        let (link, _dir) = paired(routes).await;
        let me = me(&link).await.unwrap();
        assert_eq!(
            serde_json::to_value(me).unwrap()["deviceId"],
            json!("alice-laptop")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_invite_gives_a_join_link_to_this_server() {
        let sent = Arc::new(Mutex::new(None));
        let kept = Arc::clone(&sent);
        let routes = Router::new().route(
            "/api/v1/admin/people",
            post(move |axum::Json(body): axum::Json<Value>| async move {
                *kept.lock().unwrap() = Some(body);
                axum::Json(json!({ "user": "bea", "code": "KKKKK-MMMMM", "emailed": false }))
            }),
        );
        let (link, _dir) = paired(routes).await;
        let url = link.settings().await.url.unwrap();
        let invite = invite_person(&link, " Bea ", " bea@example.com ")
            .await
            .unwrap();
        assert_eq!(
            *sent.lock().unwrap(),
            Some(json!({ "name": "Bea", "email": "bea@example.com" }))
        );
        assert!(!invite.emailed);
        assert_eq!(invite.link, join_link::build(&url, "KKKKK-MMMMM"));

        let refused = invite_person(&link, "Bea", "not an email")
            .await
            .unwrap_err();
        assert_eq!(refused.code(), ErrorCode::PathInvalid);
        let unnamed = invite_person(&link, " ", "bea@example.com")
            .await
            .unwrap_err();
        assert_eq!(unnamed.message(), Some("Enter the person’s name."));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn revoking_this_device_signs_it_out_and_another_doesnt() {
        let routes = Router::new().route(
            "/api/v1/devices/{id}",
            delete(|Path(id): Path<String>| async move {
                assert!(["alice-phone", "alice-laptop"].contains(&id.as_str()));
            }),
        );
        let (link, _dir) = paired(routes).await;
        assert!(!revoke_device(&link, "alice-phone").await.unwrap());
        assert!(link.session().await.is_some());
        assert!(revoke_device(&link, "alice-laptop").await.unwrap());
        assert!(link.session().await.is_none());
        assert_eq!(link.settings().await.device_id, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_refused_device_is_told_to_pair_again() {
        let routes = Router::new().route(
            "/api/v1/me",
            get(|| async { axum::http::StatusCode::UNAUTHORIZED }),
        );
        let (link, _dir) = paired(routes).await;
        assert_eq!(me(&link).await.unwrap_err().message(), Some(REFUSED));
    }
}
