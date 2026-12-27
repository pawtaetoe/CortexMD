// Which folder the desktop vault lives in (docs/03 §5): the user's choice, kept in the app's
// data folder, or `<home>/CortexMD`; and the vault folders opened on this device.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use vault_core::VaultError;

const VAULT_ROOT_FILE: &str = "vault-root";
const KNOWN_VAULTS_FILE: &str = "vaults";

// The folder chosen last, if one was; None for the default.
pub fn saved_root(data_dir: &Path) -> io::Result<Option<PathBuf>> {
    match fs::read_to_string(data_dir.join(VAULT_ROOT_FILE)) {
        Ok(text) if !text.trim().is_empty() => Ok(Some(PathBuf::from(text.trim_end_matches('\n')))),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

// Remembers `root` for the next launch.
pub fn save_root(data_dir: &Path, root: &Path) -> io::Result<()> {
    write_data(data_dir, VAULT_ROOT_FILE, &format!("{}\n", plain(root)?))
}

// The vault folders opened on this device, most recent first, one per line.
pub fn known_vaults(data_dir: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_to_string(data_dir.join(KNOWN_VAULTS_FILE)) {
        Ok(text) => Ok(text
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

// Puts `root` first in the list of opened vaults, once.
pub fn add_known_vault(data_dir: &Path, root: &Path) -> io::Result<()> {
    if plain(root)?.contains('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "folder name holds a line break",
        ));
    }
    let mut roots = known_vaults(data_dir)?;
    roots.retain(|known| known != root);
    roots.insert(0, root.to_path_buf());
    save_known_vaults(data_dir, &roots)
}

// Takes `root` off the list of opened vaults, and off the next launch if it was the choice,
// so launch never retries a removed vault; its folder is left as it is.
pub fn forget_known_vault(data_dir: &Path, root: &Path) -> io::Result<()> {
    if saved_root(data_dir)?.as_deref() == Some(root) {
        forget_root(data_dir)?;
    }
    let mut roots = known_vaults(data_dir)?;
    roots.retain(|known| known != root);
    save_known_vaults(data_dir, &roots)
}

fn save_known_vaults(data_dir: &Path, roots: &[PathBuf]) -> io::Result<()> {
    let text = roots
        .iter()
        .map(|root| plain(root).map(|text| format!("{text}\n")))
        .collect::<io::Result<String>>()?;
    write_data(data_dir, KNOWN_VAULTS_FILE, &text)
}

fn plain(root: &Path) -> io::Result<&str> {
    root.to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "folder name isn't plain text"))
}

// Writes `name` in the app's data folder; a half-written file never replaces the last one.
pub(crate) fn write_data(data_dir: &Path, name: &str, text: &str) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let temporary = data_dir.join(format!("{name}.tmp"));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, data_dir.join(name))
}

// Goes back to the default, which then follows the home folder.
pub fn forget_root(data_dir: &Path) -> io::Result<()> {
    match fs::remove_file(data_dir.join(VAULT_ROOT_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

const MISSING: &str =
    "The folder is missing. If it's on a drive that isn't connected, connect it and try again.";
const NOT_A_FOLDER: &str = "That's a file, not a folder. Choose a folder instead.";
pub const DENIED: &str = "CortexMD isn't allowed to read or write there. Check the folder's permissions, then try again.";

// Why a saved folder can't open at launch, or None if it can. It must already be a vault:
// an empty mount point left by an unplugged drive is never made into one. Metadata errors
// are told apart, so a folder CortexMD can't read is never called missing.
pub fn unusable(root: &Path) -> Option<&'static str> {
    let denied = |error: &io::Error| error.kind() == io::ErrorKind::PermissionDenied;
    match fs::metadata(root) {
        Err(error) if denied(&error) => Some(DENIED),
        Err(_) => Some(MISSING),
        Ok(meta) if !meta.is_dir() => Some(NOT_A_FOLDER),
        Ok(_) => match fs::metadata(root.join(".cortex")) {
            Ok(meta) if meta.is_dir() => None,
            Err(error) if denied(&error) => Some(DENIED),
            _ => Some(
                "It no longer has CortexMD's data folder, .cortex. If the folder moved, choose it in its new place.",
            ),
        },
    }
}

// `unusable` for the list of vaults, which has no Try again but checks each time it opens.
pub fn unusable_listed(root: &Path) -> Option<&'static str> {
    unusable(root).map(|reason| match reason {
        MISSING => {
            "The folder is missing. If it's on a drive that isn't connected, connect it, then open this list again."
        }
        DENIED => {
            "CortexMD isn't allowed to read or write there. Check the folder's permissions, then open this list again."
        }
        other => other,
    })
}

// Why a vault wouldn't open, in words for the user, with what to do about it.
pub fn open_failure(error: &VaultError) -> String {
    let io = match error {
        VaultError::Io(io) => io.kind(),
        VaultError::Db(_) => io::ErrorKind::Other,
        // The rest are written for the user already.
        _ => return error.to_string(),
    };
    match io {
        io::ErrorKind::NotFound => MISSING,
        // Making the folder found a file in its place.
        io::ErrorKind::NotADirectory | io::ErrorKind::AlreadyExists => NOT_A_FOLDER,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => DENIED,
        _ => {
            "CortexMD couldn't set up its data folder, .cortex, inside it. Check that the drive has free space and isn't read-only, then try again."
        }
    }
    .to_owned()
}

// Whether `root` is too broad to be a vault: a drive root, the home folder or one above it.
// Watching it would take in every file below.
pub fn too_broad(root: &Path, home: &Path) -> bool {
    root.parent().is_none() || home.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_folder_reads_back_until_forgotten() {
        let data = tempfile::tempdir().unwrap();
        assert_eq!(saved_root(data.path()).unwrap(), None);
        let root = Path::new("/home/me/Sync/Notes");
        save_root(data.path(), root).unwrap();
        assert_eq!(saved_root(data.path()).unwrap().as_deref(), Some(root));
        forget_root(data.path()).unwrap();
        assert_eq!(saved_root(data.path()).unwrap(), None);
        forget_root(data.path()).unwrap();
    }

    #[test]
    fn opened_vaults_are_listed_most_recent_first_until_forgotten() {
        let data = tempfile::tempdir().unwrap();
        assert!(known_vaults(data.path()).unwrap().is_empty());
        let (home, work) = (Path::new("/home/me/CortexMD"), Path::new("/home/me/Work"));
        add_known_vault(data.path(), home).unwrap();
        add_known_vault(data.path(), work).unwrap();
        assert_eq!(known_vaults(data.path()).unwrap(), [work, home]);
        // Opening one again moves it up, never listing it twice.
        add_known_vault(data.path(), home).unwrap();
        assert_eq!(known_vaults(data.path()).unwrap(), [home, work]);
        forget_known_vault(data.path(), home).unwrap();
        assert_eq!(known_vaults(data.path()).unwrap(), [work]);
        // One not listed changes nothing.
        forget_known_vault(data.path(), home).unwrap();
        assert_eq!(known_vaults(data.path()).unwrap(), [work]);
    }

    #[test]
    fn forgetting_the_launch_choice_goes_back_to_the_default() {
        let data = tempfile::tempdir().unwrap();
        let (stick, work) = (Path::new("/media/me/Stick"), Path::new("/home/me/Work"));
        add_known_vault(data.path(), stick).unwrap();
        add_known_vault(data.path(), work).unwrap();
        save_root(data.path(), stick).unwrap();
        // Another vault leaves the choice alone.
        forget_known_vault(data.path(), work).unwrap();
        assert_eq!(saved_root(data.path()).unwrap().as_deref(), Some(stick));
        forget_known_vault(data.path(), stick).unwrap();
        assert_eq!(saved_root(data.path()).unwrap(), None);
        assert!(known_vaults(data.path()).unwrap().is_empty());
    }

    #[test]
    fn a_folder_name_with_a_line_break_is_not_listed() {
        let data = tempfile::tempdir().unwrap();
        add_known_vault(data.path(), Path::new("/home/me/Work")).unwrap();
        assert!(add_known_vault(data.path(), Path::new("/home/me/a\nb")).is_err());
        assert_eq!(
            known_vaults(data.path()).unwrap(),
            [Path::new("/home/me/Work")],
        );
    }

    #[test]
    fn a_blank_file_means_the_default() {
        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join(VAULT_ROOT_FILE), "\n").unwrap();
        assert_eq!(saved_root(data.path()).unwrap(), None);
    }

    #[test]
    fn a_saved_folder_must_still_be_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unusable(&dir.path().join("gone")), Some(MISSING));
        fs::write(dir.path().join("notes.txt"), "").unwrap();
        assert_eq!(unusable(&dir.path().join("notes.txt")), Some(NOT_A_FOLDER));
        // An empty mount point: there, but not a vault.
        assert!(unusable(dir.path()).unwrap().contains(".cortex"));
        fs::create_dir(dir.path().join(".cortex")).unwrap();
        assert_eq!(unusable(dir.path()), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_it_cant_read_is_not_called_missing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("Locked");
        let vault = locked.join("Notes");
        fs::create_dir_all(vault.join(".cortex")).unwrap();
        let lock = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
        lock(&vault, 0o000).unwrap();
        // Root reads anything, so there is nothing to tell apart.
        let enforced = fs::read_dir(&vault).is_err();
        let own = unusable(&vault);
        lock(&vault, 0o755).unwrap();
        lock(&locked, 0o000).unwrap();
        let parent = unusable(&vault);
        lock(&locked, 0o755).unwrap();
        if enforced {
            assert_eq!(own, Some(DENIED));
            assert_eq!(parent, Some(DENIED));
        }
    }

    #[test]
    fn open_failures_say_what_to_do_without_the_raw_error() {
        let denied = VaultError::Io(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(open_failure(&denied).contains("permissions"));
        let full = VaultError::Io(io::Error::from(io::ErrorKind::StorageFull));
        assert!(open_failure(&full).contains("free space"));
        let gone = VaultError::Io(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(open_failure(&gone), MISSING);
        let damaged = VaultError::FormatUnreadable;
        assert_eq!(open_failure(&damaged), damaged.to_string());
    }

    #[test]
    fn drives_and_the_home_folder_are_too_broad() {
        let home = Path::new("/home/me");
        assert!(too_broad(Path::new("/"), home));
        assert!(too_broad(Path::new("/home"), home));
        assert!(too_broad(home, home));
        assert!(!too_broad(Path::new("/home/me/Notes"), home));
        assert!(!too_broad(Path::new("/mnt/data/Notes"), home));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_name_that_isnt_text_is_not_saved() {
        use std::os::unix::ffi::OsStrExt;
        let data = tempfile::tempdir().unwrap();
        let root = Path::new(std::ffi::OsStr::from_bytes(b"/home/me/\xff"));
        assert!(save_root(data.path(), root).is_err());
    }
}
