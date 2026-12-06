// Which folder the desktop vault lives in (docs/03 §5): the user's choice, kept in the app's
// data folder, or `<home>/CortexMD`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use vault_core::is_vault;

const VAULT_ROOT_FILE: &str = "vault-root";

// The folder chosen last, if one was; None for the default.
pub fn saved_root(data_dir: &Path) -> io::Result<Option<PathBuf>> {
    match fs::read_to_string(data_dir.join(VAULT_ROOT_FILE)) {
        Ok(text) if !text.trim().is_empty() => Ok(Some(PathBuf::from(text.trim_end_matches('\n')))),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

// Remembers `root` for the next launch; a half-written file never replaces the last one.
pub fn save_root(data_dir: &Path, root: &Path) -> io::Result<()> {
    let text = root.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "folder name isn't plain text")
    })?;
    fs::create_dir_all(data_dir)?;
    let temporary = data_dir.join(format!("{VAULT_ROOT_FILE}.tmp"));
    fs::write(&temporary, format!("{text}\n"))?;
    fs::rename(&temporary, data_dir.join(VAULT_ROOT_FILE))
}

// Goes back to the default, which then follows the home folder.
pub fn forget_root(data_dir: &Path) -> io::Result<()> {
    match fs::remove_file(data_dir.join(VAULT_ROOT_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

// Why a saved folder can't open at launch, or None if it can. It must already be a vault:
// an empty mount point left by an unplugged drive is never made into one.
pub fn unusable(root: &Path) -> Option<&'static str> {
    if !root.is_dir() {
        Some("the folder is missing")
    } else if !is_vault(root) {
        Some("it no longer has CortexMD's data folder")
    } else {
        None
    }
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
    fn a_blank_file_means_the_default() {
        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join(VAULT_ROOT_FILE), "\n").unwrap();
        assert_eq!(saved_root(data.path()).unwrap(), None);
    }

    #[test]
    fn a_saved_folder_must_still_be_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            unusable(&dir.path().join("gone")),
            Some("the folder is missing")
        );
        // An empty mount point: there, but not a vault.
        assert!(unusable(dir.path()).is_some());
        fs::create_dir(dir.path().join(".cortex")).unwrap();
        assert_eq!(unusable(dir.path()), None);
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
