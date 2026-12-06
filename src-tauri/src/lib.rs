mod commands;
mod vault_service;
mod watcher;

use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tauri::Manager;
use vault_core::Vault;

use crate::vault_service::VaultService;
use crate::watcher::VaultWatcher;

const VAULT_FOLDER: &str = "CortexMD";
const ATTACHMENTS_FOLDER: &str = ".attachments";
const DEVICE_ID_FILE: &str = "device-id";
// Whose vault this is, in history; one person per desktop vault for now.
pub(crate) const LOCAL_USER: &str = "local";
// Notes the launch pass takes into history per turn on the vault thread, so commands and
// the watcher wait at most a moment in between.
const ADOPT_CHUNK: usize = 25;

pub struct AppState {
    vault: VaultService,
    // Names this device's conflict copies (docs/03 §2).
    device_id: String,
    // Absolute `<vault>/.attachments`, the only folder the webview may read files from.
    attachments: PathBuf,
}

// Desktop vault location: `<home>/CortexMD` (docs/03 §5).
fn open_vault(root: &Path) -> Result<Vault, Box<dyn Error>> {
    fs::create_dir_all(root)?;
    Ok(Vault::open(root)?)
}

// A random id made on first launch and kept in the app's data folder.
fn device_id(data_dir: &Path) -> io::Result<String> {
    let file = data_dir.join(DEVICE_ID_FILE);
    match fs::read_to_string(&file) {
        Ok(id) if !id.trim().is_empty() => Ok(id.trim().to_owned()),
        Ok(_) => write_device_id(data_dir, &file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => write_device_id(data_dir, &file),
        Err(error) => Err(error),
    }
}

fn write_device_id(data_dir: &Path, file: &Path) -> io::Result<String> {
    // Eight hex chars keep conflict-copy names short.
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
    fs::create_dir_all(data_dir)?;
    fs::write(file, &id)?;
    Ok(id)
}

// Takes into history what other apps changed while CortexMD was closed, and on first
// launch keeps a copy of every note, a chunk at a time after the window is up.
async fn adopt_since_last_launch(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    let pending = match state.vault.run(|vault| vault.unadopted()).await {
        Ok(Ok(paths)) => paths,
        Ok(Err(error)) => {
            eprintln!("Couldn't check for outside changes: {error}");
            return;
        }
        Err(_) => return,
    };
    for chunk in pending.chunks(ADOPT_CHUNK) {
        let chunk = chunk.to_vec();
        match state
            .vault
            .run(move |vault| vault.adopt_external(&chunk, LOCAL_USER))
            .await
        {
            Ok(Ok(failed)) => watcher::report_unadopted(&failed),
            Ok(Err(error)) => eprintln!("Couldn't keep outside changes in history: {error}"),
            Err(_) => return,
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let paths = app.path();
            let root = paths.home_dir()?.join(VAULT_FOLDER);
            let vault = open_vault(&root)?;
            let device_id = device_id(&paths.app_data_dir()?)?;
            // Embeds load through the asset protocol, scoped to attachments (docs/03 §4).
            let attachments = root.join(ATTACHMENTS_FOLDER);
            app.asset_protocol_scope()
                .allow_directory(&attachments, true)?;
            app.manage(AppState {
                vault: VaultService::start(vault)?,
                device_id,
                attachments,
            });
            // Without a watcher the app still works; outside edits show on the next launch.
            match VaultWatcher::start(app.handle().clone(), &fs::canonicalize(&root)?) {
                Ok(watcher) => {
                    app.manage(watcher);
                }
                Err(error) => eprintln!("Not watching the vault for outside edits: {error}"),
            }
            tauri::async_runtime::spawn(adopt_since_last_launch(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::read_note,
            commands::save_note,
            commands::set_properties,
            commands::search_notes,
            commands::create_note,
            commands::create_sub_page,
            commands::sub_page_path,
            commands::move_blocks,
            commands::move_page,
            commands::bin_page,
            commands::list_bin,
            commands::restore_binned,
            commands::forget_binned,
            commands::duplicate_page,
            commands::page_info,
            commands::reveal_page,
            commands::note_history,
            commands::compare_version,
            commands::restore_version,
            commands::attachment_info,
            commands::import_attachment,
            commands::set_cover,
            commands::open_attachment,
        ])
        .run(tauri::generate_context!())
        .expect("CortexMD failed to start");
}
