// Files a space or share root can no longer hold (docs/06 §7, §10): unsynced edits in a root
// this device lost, and a viewer's edits made outside the app. They go to the user's
// personal vault under `orphaned/<slug>/` (`orphaned/shared/<root-slug>/` for a share root),
// or for a guest, who has none, to the same folder under `<app data>/`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use vault_core::{VIEWS_SUFFIX, VaultError, VaultPath, VaultQueue};

use crate::commands::human;

pub const ORPHANED_FOLDER: &str = "orphaned";
// Numbered names tried for a file before giving up on a free one.
const MAX_NUMBERED: usize = 50;

pub struct Orphans {
    personal: VaultQueue,
    data_dir: PathBuf,
    // Whether the user has a personal vault on the server; a guest has none.
    has_personal: AtomicBool,
}

impl Orphans {
    pub fn new(personal: VaultQueue, data_dir: PathBuf) -> Self {
        Self {
            personal,
            data_dir,
            has_personal: AtomicBool::new(true),
        }
    }

    pub fn personal(&self) -> &VaultQueue {
        &self.personal
    }

    pub fn set_has_personal(&self, has: bool) {
        self.has_personal.store(has, Ordering::Relaxed);
    }

    // Keeps `bytes`, once `path` in a root, under `orphaned/<slug>/`; an error only when it
    // could be kept nowhere. The same bytes kept before aren't kept twice.
    pub async fn keep(&self, slug: &str, path: &VaultPath, bytes: Vec<u8>) -> io::Result<()> {
        if self.has_personal.load(Ordering::Relaxed) {
            match self.keep_in_vault(slug, path, bytes.clone()).await {
                Ok(()) => return Ok(()),
                Err(why) => eprintln!(
                    "Kept {} from {slug} in the app's data folder, as the personal vault didn't take it: {why}",
                    path.as_str()
                ),
            }
        }
        let folder = self.data_dir.join(ORPHANED_FOLDER).join(slug);
        let path = path.clone();
        tokio::task::spawn_blocking(move || keep_on_disk(&folder, &path, &bytes))
            .await
            .map_err(io::Error::other)?
    }

    async fn keep_in_vault(
        &self,
        slug: &str,
        path: &VaultPath,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        let wanted = format!("{ORPHANED_FOLDER}/{slug}/{}", path.as_str());
        let candidates = numbered(&wanted);
        let kept = self
            .personal
            .run(move |vault| {
                for candidate in candidates {
                    let Ok(at) = VaultPath::parse(&candidate) else {
                        return Err(VaultError::PathInvalid {
                            path: candidate,
                            reason: "not a vault path",
                        });
                    };
                    match vault.read(&at) {
                        Ok((held, _)) if held == bytes => return Ok(()),
                        Ok(_) => continue,
                        Err(VaultError::NotFound(_)) => {
                            return vault.save(&at, &bytes, None, &human()).map(drop);
                        }
                        Err(error) => return Err(error),
                    }
                }
                Err(VaultError::AlreadyExists(wanted))
            })
            .await
            .map_err(|_| "the personal vault isn't open".to_owned())?;
        kept.map_err(|error| error.to_string())
    }
}

// `path`, then `-2`, `-3`, … before its extension.
fn numbered(path: &str) -> Vec<String> {
    let (stem, extension) = match (path.strip_suffix(VIEWS_SUFFIX), path.rsplit_once('.')) {
        (Some(stem), _) => (stem, VIEWS_SUFFIX.to_owned()),
        (None, Some((stem, extension))) if !stem.ends_with('/') && !extension.contains('/') => {
            (stem, format!(".{extension}"))
        }
        _ => (path, String::new()),
    };
    let mut names = vec![path.to_owned()];
    names.extend((2..=MAX_NUMBERED).map(|n| format!("{stem}-{n}{extension}")));
    names
}

// Writes `bytes` at `path` inside `folder`, numbered past files holding other bytes.
fn keep_on_disk(folder: &Path, path: &VaultPath, bytes: &[u8]) -> io::Result<()> {
    for candidate in numbered(path.as_str()) {
        let file = folder.join(&candidate);
        match fs::read(&file) {
            Ok(held) if held == bytes => return Ok(()),
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if let Some(parent) = file.parent() {
                    fs::create_dir_all(parent)?;
                }
                return fs::write(&file, bytes);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("no free name for {}", path.as_str()),
    ))
}

#[cfg(test)]
mod tests {
    use vault_core::{Vault, VaultService};

    use super::*;

    fn path(text: &str) -> VaultPath {
        VaultPath::parse(text).unwrap()
    }

    async fn text(service: &VaultService, at: &str) -> Option<String> {
        let at = path(at);
        let read = service.run(move |vault| vault.read(&at)).await.unwrap();
        read.ok()
            .map(|(bytes, _)| String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn numbered_names_keep_the_extension() {
        assert_eq!(numbered("a/b.md")[..3], ["a/b.md", "a/b-2.md", "a/b-3.md"]);
        assert_eq!(numbered("a.b/c")[1], "a.b/c-2");
        assert_eq!(numbered(".attachments/x.png")[1], ".attachments/x-2.png");
        assert_eq!(numbered("a/b.views.yaml")[1], "a/b-2.views.yaml");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_goes_to_the_personal_vault_numbered_past_other_text_and_not_twice() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("me")).unwrap();
        let vault = Vault::open(dir.path().join("me"), &dir.path().join("cache")).unwrap();
        let personal = VaultService::start(Some(vault)).unwrap();
        let orphans = Orphans::new(personal.queue(), dir.path().join("data"));

        let plan = path("projects/plan.md");
        orphans
            .keep("team", &plan, b"mine\n".to_vec())
            .await
            .unwrap();
        orphans
            .keep("team", &plan, b"mine\n".to_vec())
            .await
            .unwrap();
        orphans
            .keep("team", &plan, b"other\n".to_vec())
            .await
            .unwrap();
        let kept = text(&personal, "orphaned/team/projects/plan.md").await;
        assert_eq!(kept.as_deref(), Some("mine\n"));
        let numbered = text(&personal, "orphaned/team/projects/plan-2.md").await;
        assert_eq!(numbered.as_deref(), Some("other\n"));
        assert_eq!(
            text(&personal, "orphaned/team/projects/plan-3.md").await,
            None
        );
        assert!(!dir.path().join("data/orphaned").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guests_files_go_to_the_app_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let none = VaultService::start(None).unwrap();
        let orphans = Orphans::new(none.queue(), dir.path().to_path_buf());
        orphans.set_has_personal(false);
        orphans
            .keep("team", &path("a/b.md"), b"mine\n".to_vec())
            .await
            .unwrap();
        let file = dir.path().join("orphaned/team/a/b.md");
        assert_eq!(std::fs::read_to_string(file).unwrap(), "mine\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_the_personal_vault_closed_a_file_still_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let none = VaultService::start(None).unwrap();
        let orphans = Orphans::new(none.queue(), dir.path().to_path_buf());
        orphans
            .keep("team", &path("b.md"), b"mine\n".to_vec())
            .await
            .unwrap();
        let file = dir.path().join("orphaned/team/b.md");
        assert_eq!(std::fs::read_to_string(file).unwrap(), "mine\n");
    }
}
