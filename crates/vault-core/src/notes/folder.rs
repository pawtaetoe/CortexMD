// What a folder would be as a vault root: checked before the app opens it.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::error::{Result, VaultError};

// Where a vault keeps its index, history and journal.
pub(crate) const CORTEX_DIR: &str = ".cortex";
// The search and link index inside it.
pub(crate) const INDEX_FILE: &str = "index.db";
// Entries looked at before a folder's note count gives up as "more".
const MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderKind {
    // Already a vault.
    Vault,
    Empty,
    // Has files but no vault yet; `count` Markdown files seen, `more` if the walk stopped short.
    Notes { count: usize, more: bool },
}

// Whether `path` can be a vault root, without changing anything.
// - Errors with NotFound if it is missing, and with InAppFolder, InsideVault or HoldsVault
//   when it is a vault's own data folder, sits in a vault, or holds one.
pub fn inspect_folder(path: &Path) -> Result<FolderKind> {
    let root = match fs::canonicalize(path) {
        Ok(root) if root.is_dir() => root,
        Ok(_) => return Err(VaultError::NotFound(path.display().to_string())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(VaultError::NotFound(path.display().to_string()));
        }
        Err(error) => return Err(error.into()),
    };
    if root.components().any(|part| part.as_os_str() == CORTEX_DIR) {
        return Err(VaultError::InAppFolder);
    }
    if let Some(vault) = root.ancestors().skip(1).find(|dir| is_vault(dir)) {
        return Err(VaultError::InsideVault(folder_name(vault)));
    }
    if is_vault(&root) {
        return Ok(FolderKind::Vault);
    }
    let mut seen = 0;
    let mut count = 0;
    let mut pending = vec![root.clone()];
    // Past the cap counting stops, but every folder is still checked for a vault.
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            seen += 1;
            let path = entry.path();
            let file_type = entry.file_type()?;
            // Hidden folders and links are not notes, as in the indexer.
            if file_type.is_symlink() || entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if file_type.is_dir() {
                if is_vault(&path) {
                    return Err(VaultError::HoldsVault(folder_name(&path)));
                }
                pending.push(path);
            } else if seen <= MAX_ENTRIES && path.extension().is_some_and(|ext| ext == "md") {
                count += 1;
            }
        }
    }
    Ok(if seen == 0 {
        FolderKind::Empty
    } else {
        FolderKind::Notes {
            count,
            more: seen > MAX_ENTRIES,
        }
    })
}

// Whether `dir` is a vault root.
pub fn is_vault(dir: &Path) -> bool {
    dir.join(CORTEX_DIR).is_dir()
}

// Removes the data folder of a vault that never finished opening.
pub fn remove_vault_data(dir: &Path) -> io::Result<()> {
    fs::remove_dir_all(dir.join(CORTEX_DIR))
}

// Whether `path` is inside a hidden folder of the vault at `root`, or is a hidden file:
// what a watcher skips, as the index and history under `.cortex` must not loop back.
pub fn in_hidden_folder(root: &Path, path: &Path) -> bool {
    let inside = path.strip_prefix(root).unwrap_or(path);
    inside.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    })
}

// The folder's own name, or its whole path for a drive root.
pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| PathBuf::from(dir).display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_in(dir: &Path) {
        fs::create_dir_all(dir.join(CORTEX_DIR)).unwrap();
    }

    #[test]
    fn hidden_paths_are_the_apps_own_folders_and_dotfiles() {
        let root = Path::new("/home/me/CortexMD");
        assert!(in_hidden_folder(root, &root.join(".cortex/index.db-wal")));
        assert!(in_hidden_folder(root, &root.join("plan/.plan.md.swp")));
        assert!(!in_hidden_folder(root, &root.join("plan/steps.md")));
        assert!(!in_hidden_folder(root, root));
    }

    #[test]
    fn an_empty_folder_and_a_vault_are_said_so() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(inspect_folder(dir.path()).unwrap(), FolderKind::Empty);
        vault_in(dir.path());
        assert_eq!(inspect_folder(dir.path()).unwrap(), FolderKind::Vault);
    }

    #[test]
    fn notes_are_counted_outside_hidden_folders() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("plans/.git")).unwrap();
        fs::write(dir.path().join("a.md"), "").unwrap();
        fs::write(dir.path().join("plans/b.md"), "").unwrap();
        fs::write(dir.path().join("plans/.git/c.md"), "").unwrap();
        fs::write(dir.path().join("photo.png"), "").unwrap();
        assert_eq!(
            inspect_folder(dir.path()).unwrap(),
            FolderKind::Notes {
                count: 2,
                more: false,
            },
        );
    }

    #[test]
    fn a_huge_folder_is_counted_only_so_far() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..=MAX_ENTRIES {
            fs::write(dir.path().join(format!("{index}.md")), "").unwrap();
        }
        let kind = inspect_folder(dir.path()).unwrap();
        assert!(matches!(kind, FolderKind::Notes { more: true, count } if count == MAX_ENTRIES));
    }

    #[test]
    fn a_vault_past_the_count_is_still_found() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("code")).unwrap();
        for index in 0..=MAX_ENTRIES {
            fs::write(dir.path().join(format!("code/{index}.js")), "").unwrap();
        }
        vault_in(&dir.path().join("deep/Notes"));
        let error = inspect_folder(dir.path()).unwrap_err();
        assert!(matches!(error, VaultError::HoldsVault(name) if name == "Notes"));
    }

    #[test]
    fn a_vaults_data_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        vault_in(dir.path());
        let inner = dir.path().join(CORTEX_DIR);
        assert!(matches!(
            inspect_folder(&inner),
            Err(VaultError::InAppFolder)
        ));
    }

    #[test]
    fn a_folder_inside_a_vault_names_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("Notes");
        vault_in(&vault);
        fs::create_dir_all(vault.join("plans")).unwrap();
        let error = inspect_folder(&vault.join("plans")).unwrap_err();
        assert!(matches!(error, VaultError::InsideVault(name) if name == "Notes"));
    }

    #[test]
    fn a_folder_holding_a_vault_names_it() {
        let dir = tempfile::tempdir().unwrap();
        vault_in(&dir.path().join("Sync/Notes"));
        let error = inspect_folder(dir.path()).unwrap_err();
        assert!(matches!(error, VaultError::HoldsVault(name) if name == "Notes"));
    }

    #[test]
    fn a_missing_folder_is_not_found_and_not_made() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("gone");
        assert!(matches!(
            inspect_folder(&missing),
            Err(VaultError::NotFound(_))
        ));
        assert!(!missing.exists());
    }
}
