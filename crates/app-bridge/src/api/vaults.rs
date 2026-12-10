// The vault switcher (docs/03 §5; React's VaultPanel): the vault folders opened on this
// device, opening one in place of the open vault, a folder picked in Flutter checked and
// then opened, and a listed one forgotten. After a switch the window starts over.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{coded_words, on_runtime, typed};

// A vault folder opened on this device: `open` if it is the open one; `unavailable` says
// why it can't open now, when it can't.
#[derive(Deserialize)]
pub struct KnownVault {
    pub root: String,
    pub name: String,
    pub open: bool,
    pub unavailable: Option<String>,
}

// What a picked folder turned out to be, by `status`:
// - `refused`: it can't be a vault; `message` says why.
// - `current`: it is the open vault.
// - `ready`: a vault on this computer, opened without asking.
// - `confirm`: asks first; `folder` is `vault`, `empty` or `notes` (`notes` Markdown files,
//   `more` if there are more), `network` if it is on a network drive.
pub struct FolderChoice {
    pub status: String,
    pub name: String,
    pub message: String,
    pub network: bool,
    pub folder: String,
    pub notes: u32,
    pub more: bool,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Choice {
    Refused {
        code: String,
        message: Option<String>,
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
        folder: String,
        #[serde(default)]
        notes: u32,
        #[serde(default)]
        more: bool,
    },
}

impl From<Choice> for FolderChoice {
    fn from(choice: Choice) -> Self {
        let plain = |status: &str, name: String, message: String| FolderChoice {
            status: status.to_owned(),
            name,
            message,
            network: false,
            folder: String::new(),
            notes: 0,
            more: false,
        };
        match choice {
            Choice::Refused { code, message } => {
                let message = message.unwrap_or_else(|| coded_words(&code).to_owned());
                plain("refused", String::new(), message)
            }
            Choice::Current { name } => plain("current", name, String::new()),
            Choice::Ready { name } => plain("ready", name, String::new()),
            Choice::Confirm {
                name,
                network,
                folder,
                notes,
                more,
            } => FolderChoice {
                status: "confirm".to_owned(),
                name,
                message: String::new(),
                network,
                folder,
                notes,
                more,
            },
        }
    }
}

// The open vault as its notices tell it (React's App notices): `root` None when none
// opened; `fallback` the chosen folder that couldn't open at launch, so this one opened;
// `network` on a network drive; and the pages renamed or left out on opening it, told
// once: a second read has none.
pub struct VaultFacts {
    pub root: Option<String>,
    pub read_only: bool,
    pub network: bool,
    pub fallback: Option<FallbackVault>,
    pub renamed: Vec<RenamedPage>,
    pub too_long: Vec<String>,
    pub kept: Vec<KeptName>,
}

// The folder that couldn't open; `reason` says why and what to do.
#[derive(Deserialize)]
pub struct FallbackVault {
    pub name: String,
    pub reason: String,
}

// A page renamed so every system can hold it; paths from the vault root.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamedPage {
    pub from: String,
    pub to: String,
    pub links_updated: bool,
}

// A page that kept a name some systems don't allow: `reason` is `inUse`, `noPermission`,
// `noFreeName` or `failed`.
#[derive(Deserialize)]
pub struct KeptName {
    pub path: String,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Launched {
    #[serde(rename_all = "camelCase")]
    Open {
        root: String,
        read_only: bool,
        network: bool,
        unavailable: Option<FallbackVault>,
        renamed: Vec<RenamedPage>,
        too_long: Vec<String>,
        kept: Vec<KeptName>,
    },
    Failed {},
}

impl CortexApp {
    // The open vault and what its notices say; reading it takes the renames.
    pub async fn vault_facts(&self) -> Result<VaultFacts, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            Ok(match typed(app.vault_info().await?)? {
                Launched::Open {
                    root,
                    read_only,
                    network,
                    unavailable,
                    renamed,
                    too_long,
                    kept,
                } => VaultFacts {
                    root: Some(root),
                    read_only,
                    network,
                    fallback: unavailable,
                    renamed,
                    too_long,
                    kept,
                },
                Launched::Failed {} => VaultFacts {
                    root: None,
                    read_only: false,
                    network: false,
                    fallback: None,
                    renamed: Vec::new(),
                    too_long: Vec::new(),
                    kept: Vec::new(),
                },
            })
        })
        .await
    }

    // The vault folders opened on this device, most recent first.
    pub async fn list_vaults(&self) -> Result<Vec<KnownVault>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.list_vaults().await?) }).await
    }

    // Checks `folder`, picked in Flutter, keeping it for `open_chosen_vault`.
    pub async fn check_vault_folder(&self, folder: String) -> Result<FolderChoice, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let picked = PathBuf::from(folder);
            let checked = app
                .choose_vault_folder(|_| async move { Some(picked) })
                .await?;
            let choice: Choice = typed(checked)?;
            Ok(choice.into())
        })
        .await
    }

    // Opens the folder `check_vault_folder` kept, in place of the open vault.
    pub async fn open_chosen_vault(&self) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            app.open_chosen_vault().await?;
            Ok(())
        })
        .await
    }

    // Opens the listed vault at `root` in place of the open one.
    pub async fn open_known_vault(&self, root: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            app.open_known_vault(root).await?;
            Ok(())
        })
        .await
    }

    // Tries again to open the folder that couldn't open at launch, in place of the open one.
    pub async fn reopen_vault(&self) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            app.reopen_vault().await?;
            Ok(())
        })
        .await
    }

    // Takes the vault at `root` off the list; its folder and notes stay as they are.
    pub async fn forget_vault(&self, root: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.forget_vault(root).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn a_picked_folder_is_checked_then_opened_and_listed() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let other = dir.path().join("Notes");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("Plan.md"), "Plan\n").unwrap();
        let (choice, listed) = runtime().block_on(async {
            let choice = app
                .check_vault_folder(other.display().to_string())
                .await
                .unwrap();
            app.open_chosen_vault().await.unwrap();
            (choice, app.list_vaults().await.unwrap())
        });
        assert_eq!(choice.status, "confirm");
        assert_eq!(choice.folder, "notes");
        assert_eq!(choice.notes, 1);
        let open: Vec<_> = listed.iter().filter(|vault| vault.open).collect();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].name, "Notes");
        assert!(listed.len() >= 2, "the first vault stays listed");
    }

    #[test]
    fn a_freshly_opened_vault_has_its_root_and_nothing_to_tell() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let facts = runtime().block_on(app.vault_facts()).unwrap();
        assert!(facts.root.is_some());
        assert!(!facts.read_only);
        assert!(facts.fallback.is_none());
        assert!(facts.renamed.is_empty() && facts.too_long.is_empty() && facts.kept.is_empty());
    }

    #[test]
    fn a_saved_folder_missing_at_launch_opens_on_a_retry_once_it_is_back() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let notes = dir.path().join("Notes");
        std::fs::create_dir_all(&data).unwrap();
        let saved = format!("{}\n", notes.display());
        std::fs::write(data.join("vault-root"), saved).unwrap();
        let app = started(dir.path());
        let (fallback, refused) = runtime().block_on(async {
            let facts = app.vault_facts().await.unwrap();
            (facts.fallback, app.reopen_vault().await.err().unwrap())
        });
        assert_eq!(fallback.unwrap().name, "Notes");
        assert_eq!(
            refused.message,
            "Still couldn’t open “Notes”. The folder is missing. If it's on a drive that \
             isn't connected, connect it and try again.",
        );

        std::fs::create_dir_all(notes.join(".cortex")).unwrap();
        let facts = runtime().block_on(async {
            app.reopen_vault().await.unwrap();
            app.vault_facts().await.unwrap()
        });
        assert!(facts.fallback.is_none());
        let root = std::path::PathBuf::from(facts.root.unwrap());
        assert_eq!(root.file_name().unwrap(), "Notes");
    }

    #[test]
    fn a_retry_with_no_failed_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let refused = runtime().block_on(app.reopen_vault()).err().unwrap();
        assert_eq!(refused.message, "There's no folder to try again.");
    }

    #[test]
    fn the_open_folder_picked_again_is_current_and_a_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "x").unwrap();
        let (current, refused) = runtime().block_on(async {
            let root = app.vault_root().await.unwrap().unwrap();
            (
                app.check_vault_folder(root).await.unwrap(),
                app.check_vault_folder(file.display().to_string())
                    .await
                    .unwrap(),
            )
        });
        assert_eq!(current.status, "current");
        assert_eq!(refused.status, "refused");
        assert!(!refused.message.is_empty());
    }
}
