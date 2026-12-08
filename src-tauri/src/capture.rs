use app_core::{App, CommandResult};
use tauri::State;

#[tauri::command]
pub async fn capture(state: State<'_, App>, text: String) -> CommandResult<String> {
    state.capture(text).await
}
