// Text shared to the app from another app on the phone, waiting in the data folder
// (docs/03 §5).

use app_core::share_inbox::SHARED_FOLDER;
use app_core::{App, CommandError, CommandResult};
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub async fn capture_shared(app: AppHandle, state: State<'_, App>) -> CommandResult<Vec<String>> {
    let dir = app
        .path()
        .data_dir()
        .map_err(CommandError::internal)?
        .join(SHARED_FOLDER);
    state.capture_shared(dir).await
}
