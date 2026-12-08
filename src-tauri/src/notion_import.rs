use app_core::notion_import::*;
use app_core::{App, CommandResult};
use tauri::{AppHandle, State};

use crate::pick;

// Picks a zip and imports it, telling the webview of each page done. Resolves to null when
// the picker is cancelled.
#[tauri::command]
pub async fn import_notion(
    app: AppHandle,
    state: State<'_, App>,
) -> CommandResult<Option<NotionImport>> {
    let zip = pick(
        &app,
        |dialog| {
            dialog
                .set_title("Choose a Notion export")
                .add_filter("Notion export", &["zip"])
        },
        false,
    );
    state.import_notion(zip).await
}
