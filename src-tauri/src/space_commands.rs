use app_core::presence::PageEditors;
use app_core::space_commands::*;
use app_core::space_history::ChangeVersions;
use app_core::spaces::{Member, Space};
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub fn list_spaces(state: State<'_, App>) -> Vec<Space> {
    state.list_spaces()
}

#[tauri::command]
pub async fn create_space(state: State<'_, App>, name: String) -> CommandResult<Space> {
    state.create_space(name).await
}

#[tauri::command]
pub async fn rename_space(state: State<'_, App>, slug: String, name: String) -> CommandResult<()> {
    state.rename_space(slug, name).await
}

#[tauri::command]
pub async fn set_space_agents(
    state: State<'_, App>,
    slug: String,
    agents: String,
) -> CommandResult<()> {
    state.set_space_agents(slug, agents).await
}

#[tauri::command]
pub async fn delete_space(state: State<'_, App>, slug: String) -> CommandResult<()> {
    state.delete_space(slug).await
}

#[tauri::command]
pub async fn transfer_space(
    state: State<'_, App>,
    slug: String,
    user: String,
) -> CommandResult<()> {
    state.transfer_space(slug, user).await
}

#[tauri::command]
pub async fn space_members(state: State<'_, App>, slug: String) -> CommandResult<Vec<Member>> {
    state.space_members(slug).await
}

#[tauri::command]
pub async fn add_space_member(
    state: State<'_, App>,
    slug: String,
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    role: String,
) -> CommandResult<AddedMember> {
    state.add_space_member(slug, user, email, name, role).await
}

#[tauri::command]
pub async fn set_space_role(
    state: State<'_, App>,
    slug: String,
    user: String,
    role: String,
) -> CommandResult<()> {
    state.set_space_role(slug, user, role).await
}

#[tauri::command]
pub async fn remove_space_member(
    state: State<'_, App>,
    slug: String,
    user: String,
) -> CommandResult<()> {
    state.remove_space_member(slug, user).await
}

#[tauri::command]
pub async fn make_space(state: State<'_, App>, path: String, name: String) -> CommandResult<Space> {
    state.make_space(path, name).await
}

#[tauri::command]
pub async fn space_to_personal(state: State<'_, App>, slug: String) -> CommandResult<String> {
    state.space_to_personal(slug).await
}

#[tauri::command]
pub async fn space_changes(
    state: State<'_, App>,
    slug: String,
    before: Option<String>,
) -> CommandResult<Vec<SpaceChange>> {
    state.space_changes(slug, before).await
}

#[tauri::command]
pub async fn space_change_versions(
    state: State<'_, App>,
    path: String,
    commit: String,
) -> CommandResult<ChangeVersions> {
    state.space_change_versions(path, commit).await
}

#[tauri::command]
pub fn set_editing(state: State<'_, App>, path: Option<String>) {
    state.set_editing(path)
}

#[tauri::command]
pub fn space_presence(state: State<'_, App>, slug: String) -> Vec<PageEditors> {
    state.space_presence(slug)
}
