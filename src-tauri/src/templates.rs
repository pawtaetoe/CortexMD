use app_core::templates::*;
use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn new_from_template(
    state: State<'_, App>,
    template: String,
    title: String,
) -> CommandResult<NewPage> {
    state.new_from_template(template, title).await
}

#[tauri::command]
pub async fn open_today(state: State<'_, App>) -> CommandResult<String> {
    state.open_today().await
}
