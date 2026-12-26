// What a space's or share root's sync does beyond the Server side's (docs/06 §7, §10):
// - After each clean round with no edits meanwhile, its files' hashes are kept, so a root
//   this device loses can tell its unsynced edits from what the server already has.
// - A read-only member's or guest's edits made outside the app are refused by the server;
//   the edited copy goes to `orphaned/` and the server's copy takes its place.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use cortex_sync_client::HttpTransport;
use vault_core::{
    Actor, ActorKind, ErrorCode, RemoteError, RemoteFile, RevHash, SyncReport, SyncTransport,
    VaultPath, VaultQueue,
};

use crate::ATTACHMENTS_FOLDER;
use crate::orphans::Orphans;
use crate::server_link::SyncTarget;
use crate::sides::Side;
use crate::vault_place::write_data;

// Each root's last synced hashes, one file per root's folder name, in the app's data folder.
const SYNCED_FOLDER: &str = "space-sync";

pub struct SpaceSync {
    pub side: Side,
    pub vault_id: String,
    pub writable: Arc<AtomicBool>,
    // Where this root's last synced hashes are kept.
    pub synced: PathBuf,
    pub orphans: Arc<Orphans>,
    // The folder under `orphaned/` its refused edits go to.
    pub orphaned_as: String,
}

// `folder` is the root's folder name: `s-<slug>` or `p-<page_id>`.
pub fn synced_file(data_dir: &Path, folder: &str) -> PathBuf {
    data_dir.join(SYNCED_FOLDER).join(format!("{folder}.json"))
}

impl SpaceSync {
    pub fn side(&self) -> Side {
        self.side.clone()
    }

    // After a round that reached the server: a read-only member's refused edits are put
    // back, and a clean round with no edits since `edits_at_start` is kept as synced.
    // Returns the paths put back.
    pub async fn after_round(
        &self,
        vault: &VaultQueue,
        root: &Path,
        report: &SyncReport,
        target: &SyncTarget,
        edits: &Arc<AtomicU64>,
        edits_at_start: u64,
    ) -> Vec<String> {
        let mut put_back = Vec::new();
        if !self.writable.load(Ordering::Relaxed) {
            put_back = self.restore_refused(vault, report, target).await;
        }
        if report.skipped.is_empty() && report.failed.is_empty() {
            let edits = Arc::clone(edits);
            let steady = move || edits.load(Ordering::Relaxed) == edits_at_start;
            if let Err(error) = record_synced(vault, root, &self.synced, steady).await {
                eprintln!("Couldn't keep what {} last synced: {error}", self.side);
            }
        }
        put_back
    }

    // Each path the server refused as not allowed: the edited copy kept as an orphan, then
    // the server's copy written back, or the file removed if the server has none. A copy
    // that couldn't be kept stays as it is.
    async fn restore_refused(
        &self,
        vault: &VaultQueue,
        report: &SyncReport,
        target: &SyncTarget,
    ) -> Vec<String> {
        let mut put_back = Vec::new();
        let refused = report
            .failed
            .iter()
            .filter(|(_, code)| *code == ErrorCode::PolicyDenied)
            .filter_map(|(path, _)| VaultPath::parse(path).ok());
        for path in refused {
            let at = path.clone();
            let Ok(Ok(local)) = vault.run(move |vault| local_file(vault, &at)).await else {
                continue;
            };
            if let Some((bytes, _)) = &local
                && let Err(error) = self
                    .orphans
                    .keep(&self.orphaned_as, &path, bytes.clone())
                    .await
            {
                eprintln!(
                    "Left {} as edited, as it couldn't be kept: {error}",
                    path.as_str()
                );
                continue;
            }
            let (from, at) = (target.clone(), path.clone());
            let fetched = tokio::task::spawn_blocking(move || server_file(&from, &at)).await;
            let Ok(Ok(server)) = fetched else {
                continue;
            };
            let actor = Actor::new(&target.user, ActorKind::Sync);
            let expected = local.map(|(_, hash)| hash);
            let at = path.clone();
            let restored = vault
                .run(move |vault| put_back_server_copy(vault, &at, server, expected, &actor))
                .await;
            match restored {
                Ok(Ok(true)) => put_back.push(path.as_str().to_owned()),
                Ok(Ok(false)) => eprintln!(
                    "Left {} as edited, as it changed while the server's copy was fetched.",
                    path.as_str()
                ),
                Ok(Err(error)) => eprintln!("Couldn't put the server's copy back: {error}"),
                Err(_) => break,
            }
        }
        put_back
    }
}

// Writes the server's copy of `path`, or removes the file if the server has none, while
// the file still has hash `expected`. Returns false if it changed meanwhile.
fn put_back_server_copy(
    vault: &mut vault_core::Vault,
    path: &VaultPath,
    server: Option<RemoteFile>,
    expected: Option<RevHash>,
    actor: &Actor,
) -> vault_core::Result<bool> {
    match server {
        Some(file) => match vault.save(path, &file.bytes, expected.as_ref(), actor) {
            Ok(_) => Ok(true),
            Err(vault_core::VaultError::Conflict { .. }) => Ok(false),
            Err(error) => Err(error),
        },
        None => {
            let current = local_file(vault, path)?.map(|(_, hash)| hash);
            if current != expected {
                return Ok(false);
            }
            if current.is_some() {
                fs::remove_file(vault.file_path(path))?;
                vault.rescan()?;
            }
            Ok(true)
        }
    }
}

// The file at `path` and its hash, None if there is none.
fn local_file(
    vault: &vault_core::Vault,
    path: &VaultPath,
) -> vault_core::Result<Option<(Vec<u8>, RevHash)>> {
    match vault.read(path) {
        Ok(file) => Ok(Some(file)),
        Err(vault_core::VaultError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

// The server's copy of `path`, None if it has none.
fn server_file(target: &SyncTarget, path: &VaultPath) -> Result<Option<RemoteFile>, RemoteError> {
    let transport = HttpTransport::new(&target.url, &target.vault_id, &target.token)?;
    match transport.get_file(path) {
        Ok(file) if RevHash::of(&file.bytes) == file.hash => Ok(Some(file)),
        Ok(_) => Err(RemoteError::Unreachable(
            "the file arrived damaged".to_owned(),
        )),
        Err(RemoteError::Refused {
            code: ErrorCode::NotFound,
            ..
        }) => Ok(None),
        Err(error) => Err(error),
    }
}

// Keeps the hashes of the copy at `root` as synced, if it is still the open one and
// `steady` holds when its turn on the vault thread comes.
pub async fn record_synced(
    vault: &VaultQueue,
    root: &Path,
    synced: &Path,
    steady: impl FnOnce() -> bool + Send + 'static,
) -> io::Result<()> {
    let at = root.to_path_buf();
    let hashes = vault
        .run(move |vault| (vault.root() == at && steady()).then(|| hashes(&at)))
        .await
        .map_err(|_| io::Error::other("the space closed"))?;
    let Some(hashes) = hashes else {
        return Ok(());
    };
    let text = serde_json::to_string(&hashes?).map_err(io::Error::other)?;
    let synced = synced.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let (Some(folder), Some(name)) = (synced.parent(), synced.file_name()) else {
            return Err(io::Error::other("no folder for the synced hashes"));
        };
        write_data(folder, &name.to_string_lossy(), &text)
    })
    .await
    .map_err(io::Error::other)?
}

// The files of the copy at `root` not as last synced there: changed since, or never synced.
pub fn unsynced(root: &Path, synced: &Path) -> io::Result<Vec<VaultPath>> {
    let kept: BTreeMap<String, String> = match fs::read_to_string(synced) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
            eprintln!("What a space last synced is damaged, so all its files count as unsynced.");
            BTreeMap::new()
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(error),
    };
    let mut changed = Vec::new();
    for (path, hash) in hashes(root)? {
        if kept.get(&path) != Some(&hash)
            && let Ok(path) = VaultPath::parse(&path)
        {
            changed.push(path);
        }
    }
    Ok(changed)
}

// Every synced file of the copy at `root` with its hash.
fn hashes(root: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    for path in synced_paths(root)? {
        let hash = RevHash::of(&fs::read(root.join(path.as_str()))?);
        found.insert(path.as_str().to_owned(), hash.as_str().to_owned());
    }
    Ok(found)
}

// Copies every synced file of the copy at `root` into the empty folder `to`.
pub fn copy_synced(root: &Path, to: &Path) -> io::Result<()> {
    for path in synced_paths(root)? {
        let target = to.join(path.as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(root.join(path.as_str()), target)?;
    }
    Ok(())
}

// The files of the copy at `root` that sync compares: notes and views files outside hidden
// folders, and files directly inside `.attachments`.
fn synced_paths(root: &Path) -> io::Result<Vec<VaultPath>> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(root.join(&folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let inside = folder.join(&name);
            let kind = entry.file_type()?;
            let synced = if folder.as_os_str() == ATTACHMENTS_FOLDER {
                kind.is_file()
            } else if kind.is_dir() {
                let attachments = folder.as_os_str().is_empty() && name == ATTACHMENTS_FOLDER;
                if attachments || !name.starts_with('.') {
                    folders.push(inside.clone());
                }
                false
            } else {
                // `VaultPath` takes only notes and views files here.
                kind.is_file()
            };
            let path = inside.to_string_lossy().replace('\\', "/");
            if synced && let Ok(path) = VaultPath::parse(&path) {
                found.push(path);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault_core::Vault;

    fn opened(dir: &tempfile::TempDir, text: &str) -> (Vault, VaultPath, RevHash) {
        let root = dir.path().join("team");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("plan.md"), text).unwrap();
        let vault = Vault::open(&root, &dir.path().join("cache")).unwrap();
        let path = VaultPath::parse("plan.md").unwrap();
        (vault, path, RevHash::of(text.as_bytes()))
    }

    fn sync_actor() -> Actor {
        Actor::new("member", ActorKind::Sync)
    }

    #[test]
    fn a_refused_page_edited_meanwhile_is_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, path, refused) = opened(&dir, "refused\n");
        fs::write(vault.file_path(&path), "edited meanwhile\n").unwrap();

        let put_back =
            put_back_server_copy(&mut vault, &path, None, Some(refused), &sync_actor()).unwrap();

        assert!(!put_back);
        let (bytes, _) = vault.read(&path).unwrap();
        assert_eq!(bytes, b"edited meanwhile\n");
    }

    #[test]
    fn a_refused_new_page_unchanged_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, path, refused) = opened(&dir, "refused\n");

        let put_back =
            put_back_server_copy(&mut vault, &path, None, Some(refused), &sync_actor()).unwrap();

        assert!(put_back);
        assert!(!vault.file_path(&path).exists());
        assert!(matches!(
            vault.read(&path),
            Err(vault_core::VaultError::NotFound(_)),
        ));
    }
}
