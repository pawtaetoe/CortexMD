use app_core::peer_commands::*;
use app_core::peers::Peer;
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn peers_list(state: State<'_, App>) -> CommandResult<PeerList> {
    state.peers_list().await
}

#[tauri::command]
pub async fn peer_add(
    state: State<'_, App>,
    name: String,
    email: String,
    github_login: Option<String>,
) -> CommandResult<Peer> {
    state.peer_add(name, email, github_login).await
}

#[tauri::command]
pub async fn peer_edit(
    state: State<'_, App>,
    id: String,
    name: Option<String>,
    email: Option<String>,
    github_login: Option<String>,
) -> CommandResult<Peer> {
    state.peer_edit(id, name, email, github_login).await
}

#[tauri::command]
pub async fn peer_remove(state: State<'_, App>, id: String) -> CommandResult<()> {
    state.peer_remove(id).await
}
