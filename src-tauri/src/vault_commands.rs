// Choosing and switching the vault folder (docs/03 §5). The folder is picked and checked
// here, never named by the webview, and the open vault is swapped in place (docs/03 §2).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;
#[cfg(desktop)]
use tokio::sync::oneshot;
use vault_core::{
    ErrorCode, FolderKind, Renames, Vault, VaultError, VaultGone, folder_name, inspect_folder,
    is_vault, on_network_drive, remove_vault_data,
};

use crate::commands::{CommandError, CommandResult};
use crate::{AppState, Unavailable, attach, default_vault, lock, open_renaming, vault_place};

// The open vault: `root` to show and to key what the webview keeps per vault, the chosen
// folder that couldn't open at launch, if any, whether it is in a newer format, so
// read-only (docs/05 §3), whether it is on a network drive, which isn't supported
// (docs/03 §5), and the pages renamed or left out on opening it, told once
// (docs/03 §2).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultInfo {
    root: String,
    name: String,
    unavailable: Option<UnavailableInfo>,
    read_only: bool,
    network: bool,
    #[serde(flatten)]
    renames: Renames,
}

// A folder that couldn't open: `reason` says why and what to do; `missing` if it isn't there,
// so it can't be shown in the file manager.
#[derive(Debug, Serialize)]
pub struct UnavailableInfo {
    root: String,
    name: String,
    reason: String,
    missing: bool,
}

// What launch left open: a vault, or only the folder that couldn't open.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum VaultState {
    Open(VaultInfo),
    Failed(UnavailableInfo),
}

// What the picked folder would be: `Ready` opens at once (a local vault), `Confirm` asks
// first, `network` if it is on a network drive. `Refused` carries the error's `code` and
// `message`.
#[cfg(desktop)]
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum FolderChoice {
    Refused {
        #[serde(flatten)]
        error: CommandError,
    },
    Current {
        name: String,
    },
    Ready {
        name: String,
    },
    Confirm {
        name: String,
        network: bool,
        #[serde(flatten)]
        folder: Picked,
    },
}

// What a folder to confirm holds; `notes` counts its Markdown files, `more` if there are
// more than were counted.
#[cfg(desktop)]
#[derive(Debug, Serialize)]
#[serde(tag = "folder", rename_all = "camelCase")]
pub enum Picked {
    Vault,
    Empty,
    Notes { notes: usize, more: bool },
}

// Whether a checked folder opens at once: only a vault on a local drive does.
#[cfg(desktop)]
fn choice(name: String, kind: FolderKind, network: bool) -> FolderChoice {
    let folder = match kind {
        FolderKind::Vault if !network => return FolderChoice::Ready { name },
        FolderKind::Vault => Picked::Vault,
        FolderKind::Empty => Picked::Empty,
        FolderKind::Notes { count, more } => Picked::Notes { notes: count, more },
    };
    FolderChoice::Confirm {
        name,
        network,
        folder,
    }
}

// A vault folder opened on this device: `open` if it is the open one, `unavailable` why
// it can't open now, in words for the user, if it can't.
#[derive(Debug, Serialize)]
pub struct KnownVault {
    root: String,
    name: String,
    open: bool,
    unavailable: Option<String>,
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

fn unavailable_info(unavailable: &Unavailable) -> UnavailableInfo {
    UnavailableInfo {
        root: shown(&unavailable.root),
        name: folder_name(&unavailable.root),
        reason: unavailable.reason.clone(),
        // Only when truly gone: a folder CortexMD can't read is still there to show.
        missing: fs::metadata(&unavailable.root)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound),
    }
}

fn info(state: &AppState, (root, read_only): &OpenVault, renames: Renames) -> VaultInfo {
    VaultInfo {
        root: shown(root),
        name: folder_name(root),
        unavailable: lock(&state.unavailable).as_ref().map(unavailable_info),
        read_only: *read_only,
        network: on_network_drive(root),
        renames,
    }
}

// The open vault's folder and whether it is read-only.
type OpenVault = (PathBuf, bool);

async fn open_vault(state: &AppState) -> CommandResult<Option<OpenVault>> {
    Ok(state
        .sides
        .local
        .with_slot(|open| {
            open.as_ref()
                .map(|vault| (vault.root().to_path_buf(), vault.is_read_only()))
        })
        .await?)
}

async fn open_root(state: &AppState) -> CommandResult<Option<PathBuf>> {
    Ok(open_vault(state).await?.map(|(root, _)| root))
}

fn home(app: &AppHandle) -> CommandResult<PathBuf> {
    let home = app.path().home_dir().map_err(CommandError::internal)?;
    Ok(fs::canonicalize(&home).unwrap_or(home))
}

// Whether `picked` may be the vault: plain-text name, not a whole drive or home folder,
// not inside or around another vault. Reads the folder, so it runs off the async workers.
fn check_folder(picked: &Path, home: &Path, current: Option<&Path>) -> CommandResult<Checked> {
    let root = fs::canonicalize(picked).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => CommandError::new(
            ErrorCode::NotFound,
            "That folder isn’t there anymore. Choose another one.",
        ),
        _ => unreadable(picked, error.into()),
    })?;
    if root.to_str().is_none() {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "Folder names must be plain text. Choose or rename another folder.",
        ));
    }
    if Some(root.as_path()) == current {
        return Ok(Checked::Current);
    }
    if vault_place::too_broad(&root, home) {
        return Err(CommandError::coded(ErrorCode::TooBroad));
    }
    let kind = inspect_folder(&root).map_err(|error| unreadable(&root, error))?;
    Ok(Checked::Fits(root, kind))
}

// A picked folder that couldn't be read, in words for the user if it was for permissions.
fn unreadable(root: &Path, error: VaultError) -> CommandError {
    match &error {
        VaultError::Io(io) if io.kind() == io::ErrorKind::PermissionDenied => not_readable(root),
        _ => error.into(),
    }
}

fn not_readable(root: &Path) -> CommandError {
    let name = folder_name(root);
    CommandError::new(
        ErrorCode::NotReadable,
        format!("CortexMD can't read some files in “{name}”. Check their permissions."),
    )
}

// Asks for a folder, starting beside `near`; None if the user cancels.
#[cfg(desktop)]
async fn pick_folder(app: &AppHandle, near: Option<&Path>) -> Option<PathBuf> {
    let (picked, choice) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Choose a folder for your vault");
    if let Some(beside) = near.and_then(Path::parent).filter(|dir| dir.is_dir()) {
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
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn vault_info(state: State<'_, AppState>) -> CommandResult<VaultState> {
    let open = state
        .sides
        .local
        .with_slot(|open| {
            open.as_mut().map(|vault| {
                let open = (vault.root().to_path_buf(), vault.is_read_only());
                (open, vault.take_renamed())
            })
        })
        .await?;
    if let Some((open, renames)) = open {
        return Ok(VaultState::Open(info(&state, &open, renames)));
    }
    let unavailable = lock(&state.unavailable).clone();
    Ok(VaultState::Failed(unavailable_info(
        &unavailable.ok_or(VaultGone)?,
    )))
}

// Shows the folder picker and checks the folder picked, keeping it for `open_chosen_vault`.
// Resolves to null when the user cancels.
#[cfg(desktop)]
#[tauri::command]
pub async fn choose_vault_folder(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<FolderChoice>> {
    let current = open_root(&state).await?;
    let failed = lock(&state.unavailable).clone().map(|failed| failed.root);
    let Some(picked) = pick_folder(&app, current.as_deref().or(failed.as_deref())).await else {
        return Ok(None);
    };
    let home = home(&app)?;
    let checked = blocking(move || check_folder(&picked, &home, current.as_deref())).await;
    let (root, kind) = match checked {
        Ok(Checked::Current) => {
            let root = open_root(&state).await?.ok_or(VaultGone)?;
            // Picked after a launch fallback, the open folder becomes the choice.
            if lock(&state.unavailable).take().is_some() {
                remember(&app, &root);
            }
            let name = folder_name(&root);
            return Ok(Some(FolderChoice::Current { name }));
        }
        Ok(Checked::Fits(root, kind)) => (root, kind),
        Err(error) => return Ok(Some(FolderChoice::Refused { error })),
    };
    let name = folder_name(&root);
    let network = on_network_drive(&root);
    *lock(&state.chosen) = Some(root);
    Ok(Some(choice(name, kind, network)))
}

// Opens the folder `choose_vault_folder` kept.
#[cfg(desktop)]
#[tauri::command]
pub async fn open_chosen_vault(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<VaultInfo> {
    let chosen = lock(&state.chosen).take();
    let root =
        chosen.ok_or_else(|| CommandError::new(ErrorCode::NotFound, "Choose a folder first."))?;
    switch_to(&app, &state, root, false).await
}

// Tries again to open the folder that couldn't open at launch.
#[tauri::command]
pub async fn reopen_vault(app: AppHandle, state: State<'_, AppState>) -> CommandResult<VaultInfo> {
    let unavailable = lock(&state.unavailable).clone();
    let Unavailable { root, default, .. } = unavailable
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, "There's no folder to try again."))?;
    let checked = root.clone();
    blocking(move || ready_to_retry(&checked, default)).await?;
    switch_to(&app, &state, root, false).await
}

// Whether the folder that couldn't open at launch is worth trying again, in words for the
// user if not. The default folder is made again, as at launch.
fn ready_to_retry(root: &Path, default: bool) -> CommandResult<()> {
    let reason = if default {
        let Err(error) = fs::create_dir_all(root) else {
            return Ok(());
        };
        eprintln!("Couldn't make the vault folder {}: {error}", root.display());
        vault_place::open_failure(&VaultError::from(error))
    } else {
        let Some(reason) = vault_place::unusable(root) else {
            return Ok(());
        };
        reason.to_owned()
    };
    Err(wont_open("Still couldn’t open", root, &reason))
}

// Whether a listed vault can open, in words for the user if not. A folder that is no
// longer a vault is never made into one without asking.
fn still_a_vault(root: &Path) -> CommandResult<()> {
    vault_place::unusable_listed(root).map_or(Ok(()), |reason| {
        Err(wont_open("Couldn’t open", root, reason))
    })
}

fn wont_open(lead: &str, root: &Path, reason: &str) -> CommandError {
    let name = folder_name(root);
    CommandError::new(ErrorCode::NotFound, format!("{lead} “{name}”. {reason}"))
}

// The vault folders opened on this device, most recent first. With none open, the one that
// failed at launch is left out unchecked, as it has its own Try again.
#[tauri::command]
pub async fn list_vaults(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Vec<KnownVault>> {
    let dir = data_dir(&app)?;
    let current = open_root(&state).await?;
    let failed = lock(&state.unavailable).clone().map(|failed| failed.root);
    blocking(move || {
        let roots = vault_place::known_vaults(&dir).map_err(CommandError::internal)?;
        Ok(shown_vaults(roots, current.as_deref(), failed.as_deref())
            .iter()
            .map(|root| known_vault(root, current.as_deref()))
            .collect())
    })
    .await
}

// The listed `roots` to show: all, but `failed` while no vault is `current`.
fn shown_vaults(
    roots: Vec<PathBuf>,
    current: Option<&Path>,
    failed: Option<&Path>,
) -> Vec<PathBuf> {
    let failed = failed.filter(|_| current.is_none());
    roots
        .into_iter()
        .filter(|root| Some(root.as_path()) != failed)
        .collect()
}

// Checks the folder, so it runs off the async workers.
fn known_vault(root: &Path, current: Option<&Path>) -> KnownVault {
    let open = Some(root) == current;
    KnownVault {
        root: shown(root),
        name: folder_name(root),
        open,
        unavailable: (!open)
            .then(|| vault_place::unusable_listed(root))
            .flatten()
            .map(str::to_owned),
    }
}

// The listed vault shown as `root`: the webview opens only folders the user picked before.
fn listed(app: &AppHandle, root: &str) -> CommandResult<Option<PathBuf>> {
    let roots = vault_place::known_vaults(&data_dir(app)?).map_err(CommandError::internal)?;
    Ok(roots.into_iter().find(|known| shown(known) == root))
}

// Opens the listed vault shown as `root` in place of the open one.
#[tauri::command]
pub async fn open_known_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
) -> CommandResult<VaultInfo> {
    let root = listed(&app, &root)?.ok_or_else(|| {
        CommandError::new(
            ErrorCode::NotFound,
            "That vault isn’t in the list anymore. Open its folder instead.",
        )
    })?;
    switch_to(&app, &state, root, true).await
}

// Takes the vault shown as `root` off the list; its folder and notes are left as they are.
#[tauri::command]
pub async fn forget_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
) -> CommandResult<()> {
    let _listing = lock(&state.listing);
    let Some(root) = listed(&app, &root)? else {
        return Ok(());
    };
    vault_place::forget_known_vault(&data_dir(&app)?, &root).map_err(CommandError::internal)
}

// Shows the folder that couldn't open at launch in the system's file manager.
#[cfg(desktop)]
#[tauri::command]
pub async fn show_unavailable_folder(state: State<'_, AppState>) -> CommandResult<()> {
    let root = lock(&state.unavailable).clone().map(|failed| failed.root);
    let root =
        root.ok_or_else(|| CommandError::new(ErrorCode::NotFound, "There's no folder to show."))?;
    tauri_plugin_opener::reveal_item_in_dir(&root).map_err(|error| {
        eprintln!(
            "Couldn't show {} in the file manager: {error}",
            root.display()
        );
        CommandError::new(
            ErrorCode::Internal,
            format!(
                "Couldn’t open the file manager. The folder is at {}.",
                shown(&root),
            ),
        )
    })
}

fn data_dir(app: &AppHandle) -> CommandResult<PathBuf> {
    app.path().app_data_dir().map_err(CommandError::internal)
}

// Opens the vault at `root`, which was `kind` when checked. A vault this made but couldn't
// finish is removed again, so the folder is as it was.
fn open_checked(root: &Path, kind: &FolderKind, index_cache: &Path) -> CommandResult<Vault> {
    let fresh = *kind != FolderKind::Vault;
    open_renaming(root, index_cache).map_err(|error| {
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
    let kind = match &error {
        VaultError::Io(io) => Some(io.kind()),
        _ => None,
    };
    match kind {
        Some(io::ErrorKind::PermissionDenied) if wrote => not_readable(root),
        Some(io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => {
            CommandError::new(
                ErrorCode::NotWritable,
                format!("CortexMD can't write to “{name}”. Choose a folder you can write to."),
            )
        }
        _ => {
            eprintln!("Couldn't open the vault at {}: {error}", root.display());
            let reason = vault_place::open_failure(&error);
            CommandError::new(error.code(), format!("Couldn’t open “{name}”. {reason}"))
        }
    }
}

// Opens the vault at `root` in place of the open one; on any failure the open vault stays.
// Commands queued before the swap finish on the old vault and later ones reach the new one,
// as the vault thread runs work in order. The webview saves its edits first (docs/03 §2).
// A `listed` vault must still be one, checked in the same step as the open.
async fn switch_to(
    app: &AppHandle,
    state: &AppState,
    root: PathBuf,
    listed: bool,
) -> CommandResult<VaultInfo> {
    let Ok(_switching) = state.switching.try_lock() else {
        return Err(CommandError::coded(ErrorCode::Busy));
    };
    let current = open_root(state).await?;
    let home = home(app)?;
    let index_cache = state.index_cache.clone();
    let opened = blocking(move || {
        if listed {
            still_a_vault(&root)?;
        }
        match check_folder(&root, &home, current.as_deref())? {
            Checked::Current => Ok(None),
            Checked::Fits(root, kind) => open_checked(&root, &kind, &index_cache).map(Some),
        }
    })
    .await?;
    let Some(mut vault) = opened else {
        let open = open_vault(state).await?.ok_or(VaultGone)?;
        return Ok(info(state, &open, Renames::default()));
    };
    let open = (vault.root().to_path_buf(), vault.is_read_only());
    let renames = vault.take_renamed();
    // Dropping only signals the watcher's thread; `rescan` skips a vault no longer open.
    #[cfg(desktop)]
    drop(lock(&state.watcher).take());
    let old = state
        .sides
        .local
        .with_slot(move |slot| slot.replace(vault))
        .await?;
    *lock(&state.unavailable) = None;
    attach(app, &open.0);
    remember(app, &open.0);
    // Closing joins the old vault's attachment worker, which may be mid-extraction; that
    // waits on a blocking thread, not on the vault thread or the switch.
    tauri::async_runtime::spawn_blocking(move || drop(old));
    Ok(info(state, &open, renames))
}

// Remembers `root` for the next launch, and first in the list of opened vaults; the default
// is kept as no choice, so it follows the home folder. Failing only costs the choice at the
// next launch, or its place in the list.
fn remember(app: &AppHandle, root: &Path) {
    let remembered = data_dir(app)
        .map_err(|_| "no app data folder".to_owned())
        .and_then(|dir| {
            let default = default_vault(app)
                .ok()
                .and_then(|default| fs::canonicalize(default).ok());
            let state = app.state::<AppState>();
            let _listing = lock(&state.listing);
            let saved = if default.as_deref() == Some(root) {
                vault_place::forget_root(&dir)
            } else {
                vault_place::save_root(&dir, root)
            };
            let listed = vault_place::add_known_vault(&dir, root);
            saved.and(listed).map_err(|error| error.to_string())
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

        let open = Some(current.as_path());
        assert!(matches!(
            check_folder(&current, &home, open),
            Ok(Checked::Current)
        ));
        // With no vault open, the same folder is one to open.
        assert!(matches!(
            check_folder(&current, &home, None),
            Ok(Checked::Fits(_, FolderKind::Vault))
        ));
        let broad = check_folder(&home, &home, open).err().unwrap();
        assert_eq!(broad.code(), ErrorCode::TooBroad);
        let inside = check_folder(&current.join(".cortex"), &home, open)
            .err()
            .unwrap();
        assert_eq!(inside.code(), ErrorCode::InAppFolder);
        let gone = check_folder(&home.join("Gone"), &home, open).err().unwrap();
        assert_eq!(gone.code(), ErrorCode::NotFound);
        assert_eq!(
            gone.message(),
            Some("That folder isn’t there anymore. Choose another one."),
        );

        let notes = home.join("Notes");
        fs::create_dir(&notes).unwrap();
        fs::write(notes.join("a.md"), "").unwrap();
        let fits = check_folder(&notes, &home, open).ok().unwrap();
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

    #[test]
    fn only_a_local_vault_opens_without_asking() {
        let shape = |kind, network| serde_json::to_value(choice("Notes".into(), kind, network));
        assert_eq!(
            shape(FolderKind::Vault, false).unwrap(),
            serde_json::json!({ "status": "ready", "name": "Notes" }),
        );
        assert_eq!(
            shape(FolderKind::Vault, true).unwrap(),
            serde_json::json!({
                "status": "confirm", "name": "Notes", "network": true, "folder": "vault",
            }),
        );
        assert_eq!(
            shape(FolderKind::Empty, false).unwrap(),
            serde_json::json!({
                "status": "confirm", "name": "Notes", "network": false, "folder": "empty",
            }),
        );
        assert_eq!(
            shape(FolderKind::Empty, true).unwrap()["network"],
            serde_json::json!(true),
        );
        let notes = FolderKind::Notes {
            count: 3,
            more: true,
        };
        assert_eq!(
            shape(notes, false).unwrap(),
            serde_json::json!({
                "status": "confirm", "name": "Notes", "network": false, "folder": "notes",
                "notes": 3, "more": true,
            }),
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_picked_folder_with_a_subfolder_it_cant_read_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(dir.path()).unwrap();
        let notes = home.join("Notes");
        let locked = notes.join("lost+found");
        fs::create_dir_all(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads anything, so there is nothing to refuse.
        let enforced = fs::read_dir(&locked).is_err();
        let checked = check_folder(&notes, &home, None);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if enforced {
            let refused = checked.err().unwrap();
            assert_eq!(refused.code(), ErrorCode::NotReadable);
            assert_eq!(
                refused.message(),
                Some("CortexMD can't read some files in “Notes”. Check their permissions."),
            );
        }
    }

    #[test]
    fn listed_vaults_say_why_they_cant_open() {
        let dir = tempfile::tempdir().unwrap();
        let open = dir.path().join("Open");
        let work = dir.path().join("Work");
        fs::create_dir_all(open.join(".cortex")).unwrap();
        fs::create_dir_all(work.join(".cortex")).unwrap();
        let gone = dir.path().join("Unplugged");

        let shown = known_vault(&open, Some(&open));
        assert!(shown.open);
        assert_eq!(shown.name, "Open");
        assert_eq!(shown.unavailable, None);
        let other = known_vault(&work, Some(&open));
        assert!(!other.open);
        assert_eq!(other.unavailable, None);
        let missing = known_vault(&gone, Some(&open)).unavailable.unwrap();
        assert!(missing.starts_with("The folder is missing."));
        // The list has no Try again; opening it again checks again.
        assert!(missing.ends_with("then open this list again."));

        still_a_vault(&work).unwrap();
        let refused = still_a_vault(&gone).err().unwrap();
        assert!(
            refused
                .message()
                .unwrap()
                .starts_with("Couldn’t open “Unplugged”. The folder is missing.")
        );
        // A folder that lost its .cortex is never made into a vault again unasked.
        fs::create_dir(&gone).unwrap();
        assert!(still_a_vault(&gone).is_err());
        assert!(!gone.join(".cortex").exists());
    }

    #[test]
    fn the_failed_vault_is_left_out_only_while_none_is_open() {
        let (a, b) = (PathBuf::from("/v/a"), PathBuf::from("/v/b"));
        let roots = || vec![a.clone(), b.clone()];
        assert_eq!(
            shown_vaults(roots(), None, Some(&b)),
            std::slice::from_ref(&a)
        );
        assert_eq!(shown_vaults(roots(), Some(&a), Some(&b)), roots());
        assert_eq!(shown_vaults(roots(), None, None), roots());
        assert_eq!(
            shown_vaults(roots(), None, Some(Path::new("/v/c"))),
            roots()
        );
        assert!(shown_vaults(Vec::new(), None, Some(&b)).is_empty());
    }

    #[test]
    fn a_retry_says_why_in_plain_words() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the default folder goes.
        let taken = dir.path().join("CortexMD");
        fs::write(&taken, "").unwrap();
        let refused = ready_to_retry(&taken, true).err().unwrap();
        assert_eq!(
            refused.message(),
            Some(
                "Still couldn’t open “CortexMD”. That's a file, not a folder. Choose a folder instead."
            ),
        );
        let gone = ready_to_retry(&dir.path().join("Gone"), false)
            .err()
            .unwrap();
        assert!(gone.message().unwrap().contains("The folder is missing."));
        // The default folder is made again.
        let made = dir.path().join("Made");
        ready_to_retry(&made, true).unwrap();
        assert!(made.is_dir());
    }
}
