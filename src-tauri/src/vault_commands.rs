use app_core::vault_commands::*;
use app_core::{App, CommandResult};
#[cfg(desktop)]
use tauri::AppHandle;
use tauri::State;

#[tauri::command]
pub async fn vault_info(state: State<'_, App>) -> CommandResult<VaultState> {
    state.vault_info().await
}

// Shows the folder picker, starting beside the open folder, and checks the folder picked.
#[cfg(desktop)]
#[tauri::command]
pub async fn choose_vault_folder(
    app: AppHandle,
    state: State<'_, App>,
) -> CommandResult<Option<FolderChoice>> {
    state
        .choose_vault_folder(|near| {
            crate::pick(
                &app,
                move |dialog| {
                    let dialog = dialog.set_title("Choose a folder for your vault");
                    match near.as_deref().and_then(std::path::Path::parent) {
                        Some(beside) if beside.is_dir() => dialog.set_directory(beside),
                        _ => dialog,
                    }
                },
                true,
            )
        })
        .await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn open_chosen_vault(state: State<'_, App>) -> CommandResult<VaultInfo> {
    state.open_chosen_vault().await
}

#[tauri::command]
pub async fn reopen_vault(state: State<'_, App>) -> CommandResult<VaultInfo> {
    state.reopen_vault().await
}

#[tauri::command]
pub async fn list_vaults(state: State<'_, App>) -> CommandResult<Vec<KnownVault>> {
    state.list_vaults().await
}

#[tauri::command]
pub async fn open_known_vault(state: State<'_, App>, root: String) -> CommandResult<VaultInfo> {
    state.open_known_vault(root).await
}

#[tauri::command]
pub async fn forget_vault(state: State<'_, App>, root: String) -> CommandResult<()> {
    state.forget_vault(root).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn show_unavailable_folder(state: State<'_, App>) -> CommandResult<()> {
    state
        .show_unavailable_folder(|root| tauri_plugin_opener::reveal_item_in_dir(root))
        .await
}
