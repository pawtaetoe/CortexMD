use app_core::public_links::{IssuedLink, LinkChanges, LinkEntry, NewLinkSettings, PageLinks};
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn page_links(state: State<'_, App>, path: String) -> CommandResult<PageLinks> {
    state.page_links(path).await
}

#[tauri::command]
pub async fn create_link(
    state: State<'_, App>,
    path: String,
    settings: NewLinkSettings,
) -> CommandResult<IssuedLink> {
    state.create_link(path, settings).await
}

#[tauri::command]
pub async fn copy_link(state: State<'_, App>, id: String) -> CommandResult<String> {
    state.copy_link(id).await
}

#[tauri::command]
pub async fn update_link(
    state: State<'_, App>,
    path: String,
    id: String,
    change: LinkChanges,
) -> CommandResult<LinkEntry> {
    state.update_link(path, id, change).await
}

#[tauri::command]
pub async fn new_link_code(
    state: State<'_, App>,
    path: String,
    id: String,
) -> CommandResult<IssuedLink> {
    state.new_link_code(path, id).await
}

#[tauri::command]
pub async fn revoke_link(state: State<'_, App>, path: String, id: String) -> CommandResult<()> {
    state.revoke_link(path, id).await
}
