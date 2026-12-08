use app_core::presence::PageEditors;
use app_core::share_commands::*;
use app_core::spaces::{SharedPage, SharedRoot};
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub fn shared_roots(state: State<'_, App>) -> Vec<SharedRoot> {
    state.shared_roots()
}

#[tauri::command]
pub fn shared_presence(state: State<'_, App>, slug: String) -> Vec<PageEditors> {
    state.shared_presence(slug)
}

#[tauri::command]
pub fn shared_pages(state: State<'_, App>) -> Vec<SharedPage> {
    state.shared_pages()
}

#[tauri::command]
pub async fn page_shares(state: State<'_, App>, path: String) -> CommandResult<PageShares> {
    state.page_shares(path).await
}

#[tauri::command]
pub async fn share_page(
    state: State<'_, App>,
    path: String,
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    level: String,
) -> CommandResult<SharedWith> {
    state.share_page(path, user, email, name, level).await
}

#[tauri::command]
pub async fn unshare_page(state: State<'_, App>, path: String, user: String) -> CommandResult<()> {
    state.unshare_page(path, user).await
}

#[tauri::command]
pub async fn share_impact(
    state: State<'_, App>,
    path: String,
    to: String,
) -> CommandResult<ShareImpact> {
    state.share_impact(path, to).await
}

#[tauri::command]
pub async fn end_shares(state: State<'_, App>, path: String) -> CommandResult<()> {
    state.end_shares(path).await
}
