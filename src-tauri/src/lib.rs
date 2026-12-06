mod commands;
mod vault_commands;
mod vault_place;
mod vault_service;
mod watcher;

use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Manager};
use vault_core::{Vault, VaultError, VaultPath};

use crate::vault_service::VaultService;
use crate::watcher::VaultWatcher;

pub(crate) const VAULT_FOLDER: &str = "CortexMD";
pub(crate) const ATTACHMENTS_FOLDER: &str = ".attachments";
const DEVICE_ID_FILE: &str = "device-id";
// Whose vault this is, in history; one person per desktop vault for now.
pub(crate) const LOCAL_USER: &str = "local";
// Notes the launch pass takes into history per turn on the vault thread, so commands and
// the watcher wait at most a moment in between.
const ADOPT_CHUNK: usize = 25;

pub struct AppState {
    // The open vault; a switch swaps it on its thread (docs/03 §2).
    vault: VaultService,
    // Names this device's conflict copies (docs/03 §2).
    device_id: String,
    // Watches the open vault for outside edits; None if it couldn't start.
    watcher: Mutex<Option<VaultWatcher>>,
    // The folder picked in the vault panel, waiting to be opened; the webview never names one.
    chosen: Mutex<Option<PathBuf>>,
    // The chosen folder that couldn't open at launch, until another vault opens.
    unavailable: Mutex<Option<Unavailable>>,
    // Held while a switch runs, so two never overlap.
    switching: tokio::sync::Mutex<()>,
}

// Why the chosen vault folder couldn't open at launch.
#[derive(Clone, Debug)]
pub struct Unavailable {
    root: PathBuf,
    reason: String,
}

// A lock nothing can leave half-changed, so a panic elsewhere doesn't poison it for good.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// The default desktop vault, `<home>/CortexMD` (docs/03 §5), made if missing.
fn open_vault(root: &Path) -> Result<Vault, Box<dyn Error>> {
    fs::create_dir_all(root)?;
    Ok(Vault::open(root)?)
}

// The vault to open at launch: the chosen folder if it still is one, else the default with
// the reason. A folder that is gone is never made again.
fn open_at_launch(
    saved: Option<PathBuf>,
    default: &Path,
) -> Result<(Vault, Option<Unavailable>), Box<dyn Error>> {
    let Some(root) = saved else {
        return Ok((open_vault(default)?, None));
    };
    let reason = match vault_place::unusable(&root) {
        Some(reason) => reason.to_owned(),
        None => match Vault::open(&root) {
            Ok(vault) => return Ok((vault, None)),
            Err(error) => error.to_string(),
        },
    };
    Ok((open_vault(default)?, Some(Unavailable { root, reason })))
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

// Hooks the vault just opened at `root` (canonical) up to the app: the webview may load
// its attachments, a watcher follows outside edits, and history takes in what changed
// while it was closed. Without a watcher the app still works; outside edits then show
// when the vault next opens.
pub(crate) fn attach(app: &AppHandle, root: &Path) {
    // Embeds load through the asset protocol (docs/03 §4). An earlier vault's folder stays
    // allowed, as the scope can't shrink; the webview only names the open vault's files.
    let attachments = root.join(ATTACHMENTS_FOLDER);
    if let Err(error) = app
        .asset_protocol_scope()
        .allow_directory(&attachments, true)
    {
        eprintln!("Embeds in this vault won't load: {error}");
    }
    let state = app.state::<AppState>();
    let watcher = VaultWatcher::start(app.clone(), root)
        .inspect_err(|error| eprintln!("Not watching the vault for outside edits: {error}"))
        .ok();
    *lock(&state.watcher) = watcher;
    tauri::async_runtime::spawn(adopt_since_last_open(app.clone(), root.to_path_buf()));
}

// Takes into history what other apps changed while the vault at `root` was closed, and on
// its first open keeps a copy of every note, a chunk at a time after the window is up.
// Stops if another vault opens meanwhile; that one has its own pass.
async fn adopt_since_last_open(app: AppHandle, root: PathBuf) {
    let state = app.state::<AppState>();
    let at = root.clone();
    let pending = match state
        .vault
        .run(move |vault| (vault.root() == at).then(|| vault.unadopted()))
        .await
    {
        Ok(Some(Ok(paths))) => paths,
        Ok(Some(Err(error))) => {
            eprintln!("Couldn't check for outside changes: {error}");
            return;
        }
        Ok(None) | Err(_) => return,
    };
    for chunk in pending.chunks(ADOPT_CHUNK) {
        let chunk = chunk.to_vec();
        let at = root.clone();
        match state
            .vault
            .run(move |vault| adopt_chunk(vault, &at, &chunk))
            .await
        {
            Ok(Some(Ok(failed))) => watcher::report_unadopted(&failed),
            Ok(Some(Err(error))) => eprintln!("Couldn't keep outside changes in history: {error}"),
            Ok(None) | Err(_) => return,
        }
    }
}

// One chunk of the pass, or None once the vault at `root` is no longer the open one.
fn adopt_chunk(
    vault: &mut Vault,
    root: &Path,
    chunk: &[String],
) -> Option<Result<Vec<(VaultPath, VaultError)>, VaultError>> {
    (vault.root() == root).then(|| vault.adopt_external(chunk, LOCAL_USER))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let paths = app.path();
            let data_dir = paths.app_data_dir()?;
            let saved = vault_place::saved_root(&data_dir).unwrap_or_else(|error| {
                eprintln!("Couldn't read which vault folder was chosen: {error}");
                None
            });
            let default = paths.home_dir()?.join(VAULT_FOLDER);
            let (vault, unavailable) = open_at_launch(saved, &default)?;
            let root = vault.root().to_path_buf();
            app.manage(AppState {
                vault: VaultService::start(vault)?,
                device_id: device_id(&data_dir)?,
                watcher: Mutex::new(None),
                chosen: Mutex::new(None),
                unavailable: Mutex::new(unavailable),
                switching: tokio::sync::Mutex::new(()),
            });
            attach(app.handle(), &root);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::read_note,
            commands::save_note,
            commands::set_properties,
            commands::search_notes,
            commands::linked_from,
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
            vault_commands::vault_info,
            vault_commands::choose_vault_folder,
            vault_commands::open_chosen_vault,
            vault_commands::reopen_saved_vault,
        ])
        .run(tauri::generate_context!())
        .expect("CortexMD failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_opens_the_chosen_vault_or_falls_back_without_making_it() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("CortexMD");
        let chosen = dir.path().join("Notes");
        fs::create_dir_all(chosen.join(".cortex")).unwrap();

        let (vault, unavailable) = open_at_launch(Some(chosen.clone()), &default).unwrap();
        assert_eq!(vault.root(), fs::canonicalize(&chosen).unwrap());
        assert!(unavailable.is_none());
        assert!(!default.exists());
        drop(vault);

        let gone = dir.path().join("Unplugged");
        let (vault, unavailable) = open_at_launch(Some(gone.clone()), &default).unwrap();
        assert_eq!(vault.root(), fs::canonicalize(&default).unwrap());
        assert_eq!(unavailable.unwrap().root, gone);
        assert!(!gone.exists());
    }

    #[test]
    fn the_launch_pass_stops_once_another_vault_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        fs::write(dir.path().join("a.md"), "# A\n").unwrap();
        let chunk = ["a.md".to_owned()];
        assert!(adopt_chunk(&mut vault, Path::new("/elsewhere"), &chunk).is_none());
        let root = vault.root().to_path_buf();
        assert!(
            adopt_chunk(&mut vault, &root, &chunk)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }
}
