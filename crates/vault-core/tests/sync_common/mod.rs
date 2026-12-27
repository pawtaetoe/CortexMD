// One server vault and client vaults in temp folders, synced in process (docs/05 §5).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use vault_core::{
    Actor, ActorKind, DirectTransport, RevHash, SyncDevice, SyncReport, SyncTransport,
    TextExtractor, Vault, VaultError, VaultPath, sync_once,
};

pub const USER: &str = "alice";
// Full sync cycles (every device once) allowed before a test calls it divergence.
const MAX_CYCLES: usize = 12;

pub struct Device {
    pub id: String,
    pub vault: Vault,
    _dir: tempfile::TempDir,
}

pub struct Cluster {
    pub server: Mutex<Vault>,
    pub devices: Vec<Device>,
    // Whether any round took the server for one that went back.
    pub went_back: bool,
    _server_dir: tempfile::TempDir,
}

pub fn open(root: &Path) -> Vault {
    let mut cache = root.as_os_str().to_owned();
    cache.push("-index");
    Vault::open_with(root, TextExtractor::Disabled, Path::new(&cache)).unwrap()
}

pub fn path(text: &str) -> VaultPath {
    VaultPath::parse(text).unwrap()
}

pub fn human() -> Actor {
    Actor::new(USER, ActorKind::Human)
}

impl Cluster {
    pub fn new(devices: usize) -> Self {
        let server_dir = tempfile::tempdir().unwrap();
        let mut server = open(server_dir.path());
        server.serve_sync().unwrap();
        let devices = (0..devices)
            .map(|n| {
                let dir = tempfile::tempdir().unwrap();
                Device {
                    id: format!("{USER}-d{n}"),
                    vault: open(dir.path()),
                    _dir: dir,
                }
            })
            .collect();
        Self {
            server: Mutex::new(server),
            devices,
            went_back: false,
            _server_dir: server_dir,
        }
    }

    pub fn sync(&mut self, device: usize) -> SyncReport {
        let transport = DirectTransport::new(&self.server, USER);
        let report = sync_over(&mut self.devices[device], &transport);
        self.went_back |= report.went_back;
        report
    }

    // Syncs every device in turn until a whole cycle changes nothing.
    pub fn settle(&mut self) {
        for _ in 0..MAX_CYCLES {
            // Every device syncs each cycle, quiet or not.
            let mut quiet = true;
            for n in 0..self.devices.len() {
                quiet &= self.sync(n).is_quiet();
            }
            if quiet {
                return;
            }
        }
        panic!("devices did not settle in {MAX_CYCLES} cycles");
    }

    pub fn server_files(&self) -> BTreeMap<String, Vec<u8>> {
        files(&self.server.lock().unwrap())
    }

    // Every device holds exactly the server's files.
    pub fn assert_converged(&self) {
        let server = self.server_files();
        for device in &self.devices {
            assert_eq!(
                files(&device.vault),
                server,
                "{} differs from the server",
                device.id
            );
        }
    }

    pub fn device(&mut self, n: usize) -> &mut Vault {
        &mut self.devices[n].vault
    }
}

pub fn sync_over(device: &mut Device, transport: &dyn SyncTransport) -> SyncReport {
    let who = SyncDevice {
        device_id: &device.id,
        user: USER,
    };
    sync_once(&mut device.vault, transport, who).unwrap()
}

// Every note and attachment's bytes, by path.
pub fn files(vault: &Vault) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let root = vault.root();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                if name != ".cortex" {
                    pending.push(entry.path());
                }
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if VaultPath::parse(&relative).is_ok() {
                found.insert(relative, std::fs::read(entry.path()).unwrap());
            }
        }
    }
    found
}

pub fn text(vault: &Vault, at: &str) -> Option<String> {
    match vault.read(&path(at)) {
        Ok((bytes, _)) => Some(String::from_utf8(bytes).unwrap()),
        Err(VaultError::NotFound(_)) => None,
        Err(error) => panic!("{error}"),
    }
}

pub fn rev(vault: &Vault, at: &str) -> RevHash {
    vault.read(&path(at)).unwrap().1
}

// Writes `body` as the whole of `at`, creating it if needed.
pub fn put(vault: &mut Vault, at: &str, body: &str) -> RevHash {
    let current = vault.read(&path(at)).ok().map(|(_, rev)| rev);
    vault
        .save(&path(at), body.as_bytes(), current.as_ref(), &human())
        .unwrap()
}
