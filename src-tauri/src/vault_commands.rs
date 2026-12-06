// Choosing and switching the vault folder (docs/03 §5). The folder is picked and checked
// here, never named by the webview, and the open vault is swapped in place (docs/03 §2).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use vault_core::{
    FolderKind, Vault, VaultError, folder_name, inspect_folder, is_vault, remove_vault_data,
};

use crate::commands::{CommandError, CommandResult};
use crate::{AppState, Unavailable, VAULT_FOLDER, attach, lock, vault_place};

// The open vault: `root` to show and to key what the webview keeps per vault, and the
// chosen folder that couldn't open at launch, if any.
#[derive(Debug, Serialize)]
pub struct VaultInfo {
    root: String,
    name: String,
    unavailable: Option<UnavailableInfo>,
}

#[derive(Debug, Serialize)]
pub struct UnavailableInfo {
    name: String,
    reason: String,
}

// What the picked folder would be; `notes` counts its Markdown files, `more` if there are
// more than were counted.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum FolderChoice {
    Refused {
        message: String,
    },
    Current {
        name: String,
    },
    Ready {
        name: String,
    },
    Confirm {
        name: String,
        notes: usize,
        more: bool,
    },
}

// What a picked folder turned out to be once checked.
enum Checked {
    Current,
    Fits(PathBuf, FolderKind),
}

// A path as the user would type it: no `\\?\` prefix on Windows.
fn shown(path: &Path) -> String {
    dunce::simplified(path).display().to_string()
}

fn info(state: &AppState, root: &Path) -> VaultInfo {
    let unavailable = lock(&state.unavailable).clone();
    VaultInfo {
        root: shown(root),
        name: folder_name(root),
        unavailable: unavailable.map(|Unavailable { root, reason }| UnavailableInfo {
            name: folder_name(&root),
            reason,
        }),
    }
}

async fn open_root(state: &AppState) -> CommandResult<PathBuf> {
    Ok(state.vault.run(|vault| vault.root().to_path_buf()).await?)
}

fn home(app: &AppHandle) -> CommandResult<PathBuf> {
    let home = app
        .path()
        .home_dir()
        .map_err(|error| CommandError::new("INTERNAL", error.to_string()))?;
    Ok(fs::canonicalize(&home).unwrap_or(home))
}

// Whether `picked` may be the vault: plain-text name, not a whole drive or home folder,
// not inside or around another vault. Reads the folder, so it runs off the async workers.
fn check_folder(picked: &Path, home: &Path, current: &Path) -> CommandResult<Checked> {
    let root = fs::canonicalize(picked).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => VaultError::NotFound(picked.display().to_string()).into(),
        _ => CommandError::from(VaultError::from(error)),
    })?;
    if root.to_str().is_none() {
        return Err(CommandError::new(
            "PATH_INVALID",
            "Folder names must be plain text. Choose or rename another folder.",
        ));
    }
    if root == current {
        return Ok(Checked::Current);
    }
    if vault_place::too_broad(&root, home) {
        return Err(CommandError::new(
            "TOO_BROAD",
            "Choose a folder inside your home folder, not the whole drive or home folder.",
        ));
    }
    let kind = inspect_folder(&root)?;
    Ok(Checked::Fits(root, kind))
}

// Asks for a folder, starting beside the open vault; None if the user cancels.
async fn pick_folder(app: &AppHandle, current: &Path) -> Option<PathBuf> {
    let (picked, choice) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Choose a folder for your vault");
    if let Some(beside) = current.parent() {
        dialog = dialog.set_directory(beside);
    }
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.pick_folder(move |folder| {
        let _ = picked.send(folder);
    });
    choice.await.ok().flatten()?.into_path().ok()
}

// Runs blocking folder work off the async workers.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CommandResult<T> + Send + 'static,
) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| CommandError::new("INTERNAL", error.to_string()))?
}

#[tauri::command]
pub async fn vault_info(state: State<'_, AppState>) -> CommandResult<VaultInfo> {
    let root = open_root(&state).await?;
    Ok(info(&state, &root))
}

// Shows the folder picker and checks the folder picked, keeping it for `open_chosen_vault`.
// Resolves to null when the user cancels.
#[tauri::command]
pub async fn choose_vault_folder(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<FolderChoice>> {
    let current = open_root(&state).await?;
    let Some(picked) = pick_folder(&app, &current).await else {
        return Ok(None);
    };
    let home = home(&app)?;
    let checked = blocking(move || check_folder(&picked, &home, &current)).await;
    let (root, kind) = match checked {
        Ok(Checked::Current) => {
            let root = open_root(&state).await?;
            // Picked after a launch fallback, the open folder becomes the choice.
            if lock(&state.unavailable).take().is_some() {
                remember(&app, &root);
            }
            let name = folder_name(&root);
            return Ok(Some(FolderChoice::Current { name }));
        }
        Ok(Checked::Fits(root, kind)) => (root, kind),
        Err(error) => {
            return Ok(Some(FolderChoice::Refused {
                message: error.message().to_owned(),
            }));
        }
    };
    let name = folder_name(&root);
    *lock(&state.chosen) = Some(root);
    Ok(Some(match kind {
        FolderKind::Vault | FolderKind::Empty => FolderChoice::Ready { name },
        FolderKind::Notes { count, more } => FolderChoice::Confirm {
            name,
            notes: count,
            more,
        },
    }))
}

// Opens the folder `choose_vault_folder` kept.
#[tauri::command]
pub async fn open_chosen_vault(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<VaultInfo> {
    let chosen = lock(&state.chosen).take();
    let root = chosen.ok_or_else(|| CommandError::new("NOT_FOUND", "Choose a folder first."))?;
    switch_to(&app, &state, root).await
}

// Tries again to open the chosen folder that couldn't open at launch.
#[tauri::command]
pub async fn reopen_saved_vault(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<VaultInfo> {
    let data_dir = data_dir(&app)?;
    let saved = vault_place::saved_root(&data_dir)
        .map_err(|error| CommandError::from(VaultError::from(error)))?;
    let root =
        saved.ok_or_else(|| CommandError::new("NOT_FOUND", "No vault folder was chosen."))?;
    if let Some(reason) = vault_place::unusable(&root) {
        let name = folder_name(&root);
        return Err(CommandError::new(
            "NOT_FOUND",
            format!("Still couldn't open “{name}”: {reason}."),
        ));
    }
    switch_to(&app, &state, root).await
}

fn data_dir(app: &AppHandle) -> CommandResult<PathBuf> {
    app.path()
        .app_data_dir()
        .map_err(|error| CommandError::new("INTERNAL", error.to_string()))
}

// Opens the vault at `root`, which was `kind` when checked. A vault this made but couldn't
// finish is removed again, so the folder is as it was.
fn open_checked(root: &Path, kind: &FolderKind) -> CommandResult<Vault> {
    let fresh = *kind != FolderKind::Vault;
    Vault::open(root).map_err(|error| {
        // Its data folder was made, so the failure was reading the notes, not writing.
        let made = fresh && is_vault(root);
        if made && let Err(left) = remove_vault_data(root) {
            eprintln!("Couldn't remove the unfinished vault data: {left}");
        }
        cannot_open(root, error, made)
    })
}

// A vault that wouldn't open, in words for the user; `wrote` if writing in it worked.
fn cannot_open(root: &Path, error: VaultError, wrote: bool) -> CommandError {
    let name = folder_name(root);
    let VaultError::Io(io) = &error else {
        return error.into();
    };
    match io.kind() {
        io::ErrorKind::PermissionDenied if wrote => CommandError::new(
            "NOT_READABLE",
            format!("CortexMD can't read some files in “{name}”. Check their permissions."),
        ),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => CommandError::new(
            "NOT_WRITABLE",
            format!("CortexMD can't write to “{name}”. Choose a folder you can write to."),
        ),
        _ => error.into(),
    }
}

// Opens the vault at `root` in place of the open one; on any failure the open vault stays.
// Commands queued before the swap finish on the old vault and later ones reach the new one,
// as the vault thread runs work in order. The webview saves its edits first (docs/03 §2).
async fn switch_to(app: &AppHandle, state: &AppState, root: PathBuf) -> CommandResult<VaultInfo> {
    let Ok(_switching) = state.switching.try_lock() else {
        return Err(CommandError::new("BUSY", "Already opening a vault."));
    };
    let current = open_root(state).await?;
    let home = home(app)?;
    let opened = blocking(move || match check_folder(&root, &home, &current)? {
        Checked::Current => Ok(None),
        Checked::Fits(root, kind) => open_checked(&root, &kind).map(Some),
    })
    .await?;
    let Some(vault) = opened else {
        let root = open_root(state).await?;
        return Ok(info(state, &root));
    };
    let root = vault.root().to_path_buf();
    // Dropping only signals the watcher's thread; `rescan` skips a vault no longer open.
    drop(lock(&state.watcher).take());
    let old = state
        .vault
        .run(move |open| std::mem::replace(open, vault))
        .await?;
    *lock(&state.unavailable) = None;
    attach(app, &root);
    remember(app, &root);
    // Closing joins the old vault's attachment worker, which may be mid-extraction; that
    // waits on a blocking thread, not on the vault thread or the switch.
    tauri::async_runtime::spawn_blocking(move || drop(old));
    Ok(info(state, &root))
}

// Remembers `root` for the next launch; the default is kept as no choice, so it follows
// the home folder. Failing only costs the choice at the next launch.
fn remember(app: &AppHandle, root: &Path) {
    let remembered = data_dir(app)
        .map_err(|error| error.message().to_owned())
        .and_then(|dir| {
            let default = app
                .path()
                .home_dir()
                .ok()
                .and_then(|home| fs::canonicalize(home.join(VAULT_FOLDER)).ok());
            let saved = if default.as_deref() == Some(root) {
                vault_place::forget_root(&dir)
            } else {
                vault_place::save_root(&dir, root)
            };
            saved.map_err(|error| error.to_string())
        });
    if let Err(error) = remembered {
        eprintln!("Couldn't remember the vault folder for next time: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_folder_is_checked_before_it_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(dir.path()).unwrap();
        let current = home.join("CortexMD");
        fs::create_dir_all(current.join(".cortex")).unwrap();

        assert!(matches!(
            check_folder(&current, &home, &current),
            Ok(Checked::Current)
        ));
        let broad = check_folder(&home, &home, &current).err().unwrap();
        assert_eq!(broad.code(), "TOO_BROAD");
        let inside = check_folder(&current.join(".cortex"), &home, &current)
            .err()
            .unwrap();
        assert_eq!(inside.code(), "IN_APP_FOLDER");

        let notes = home.join("Notes");
        fs::create_dir(&notes).unwrap();
        fs::write(notes.join("a.md"), "").unwrap();
        let fits = check_folder(&notes, &home, &current).ok().unwrap();
        assert!(matches!(
            fits,
            Checked::Fits(
                _,
                FolderKind::Notes {
                    count: 1,
                    more: false
                }
            )
        ));
    }
}
