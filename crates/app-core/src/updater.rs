// Desktop updates (docs/agent/auto-update-plan.md): a signed `latest.json` names the newest
// release; a newer one is downloaded beside where it goes, checked against the manifest's
// size and SHA-256, and put in place on restart. Only the AppImage and installs made by the
// Windows installer update themselves; everything else is told where to download.

use std::convert::Infallible;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::lock;

// The version this build is, from app/pubspec.yaml (build.rs).
pub const APP_VERSION: &str = env!("CORTEXMD_VERSION");

const MANIFEST_URL: &str =
    "https://github.com/pawtaetoe/CortexMD/releases/latest/download/latest.json";
// Debug builds only: where to read the manifest instead, for trying the updater by hand.
const MANIFEST_URL_OVERRIDE: &str = "CORTEXMD_UPDATE_URL";
// The release key's public half, as SPKI DER in base64; the raw key is its last 32 bytes.
const PUBLIC_KEY: &str = "MCowBQYDK2VwAyEA313OhvFurbci3IR12zxLpnaFikJtxhKWq+AQAcAHzDo=";
const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

const MANIFEST_LIMIT: u64 = 64 * 1024;
const SIGNATURE_LIMIT: u64 = 1024;
const USER_AGENT: &str = "CortexMD";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
// A download may take minutes; it fails only once nothing arrives for this long.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(30);
// Files the updater leaves in a folder start with this, so stale ones can be cleared.
const STAGE_PREFIX: &str = ".CortexMD-update-";

// This build's key in the manifest's `platforms`.
const PLATFORM: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x86_64")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-x86_64")
} else {
    None
};

// How this copy of the app was installed, which says whether it can update itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    // The AppImage at this path, replaced by the new one.
    AppImage(PathBuf),
    // Installed by the Windows installer; the new installer is downloaded to this folder.
    Setup(PathBuf),
    // A zip, tar.gz or debug build: only told a new version is out.
    ByHand,
}

impl Install {
    fn detect() -> Self {
        if cfg!(debug_assertions) {
            return Self::ByHand;
        }
        if cfg!(target_os = "linux")
            && let Some(path) = std::env::var_os("APPIMAGE").map(PathBuf::from)
            && path.is_absolute()
            && path.is_file()
        {
            return Self::AppImage(path);
        }
        if cfg!(windows)
            && let Ok(exe) = std::env::current_exe()
            && exe.with_file_name("unins000.exe").is_file()
        {
            return Self::Setup(std::env::temp_dir().join("CortexMD-update"));
        }
        Self::ByHand
    }

    // Where a download waits, and the extension it keeps.
    fn stage(&self) -> Option<(PathBuf, &'static str)> {
        match self {
            Self::AppImage(target) => target.parent().map(|dir| (dir.to_owned(), ".AppImage")),
            Self::Setup(dir) => Some((dir.clone(), ".exe")),
            Self::ByHand => None,
        }
    }
}

// Where updates come from and what they are checked against; tests give their own.
pub(crate) struct UpdateConfig {
    pub manifest_url: String,
    pub public_key: [u8; 32],
    pub current: Version,
    pub platform: Option<&'static str>,
    pub install: Install,
}

impl UpdateConfig {
    fn this_app() -> Self {
        let overridden = cfg!(debug_assertions)
            .then(|| std::env::var(MANIFEST_URL_OVERRIDE).ok())
            .flatten();
        Self {
            manifest_url: overridden.unwrap_or_else(|| MANIFEST_URL.to_owned()),
            public_key: release_key(),
            current: Version::parse(APP_VERSION).expect("app/pubspec.yaml's version is semver"),
            platform: PLATFORM,
            install: Install::detect(),
        }
    }
}

fn release_key() -> [u8; 32] {
    spki_key(PUBLIC_KEY).expect("the release key is an Ed25519 SPKI in base64")
}

// The raw Ed25519 key in an SPKI DER key in base64, as `openssl pkey -pubout` writes it.
fn spki_key(base64: &str) -> Option<[u8; 32]> {
    let der = STANDARD.decode(base64).ok()?;
    der.strip_prefix(SPKI_PREFIX.as_slice())?.try_into().ok()
}

// Why a check, download or install didn't go through, in words for the user.
#[derive(Debug)]
pub enum UpdateError {
    Offline,
    Unreadable,
    Untrusted,
    Damaged,
    NothingReady,
    Disk(io::Error),
    // The new version is in place, but didn't start.
    Restart(io::Error),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => f.write_str(
                "Couldn’t reach GitHub to check for updates. Check your connection, then try \
                 again.",
            ),
            Self::Unreadable => {
                f.write_str("The update information couldn’t be read. Try again later.")
            }
            Self::Untrusted => f.write_str(
                "The update didn’t pass its safety check, so it was ignored. Try again later.",
            ),
            Self::Damaged => f.write_str(
                "The update was damaged on the way, so it wasn’t installed. Try again later.",
            ),
            Self::NothingReady => f.write_str("No update is ready to install."),
            Self::Disk(error) => write!(f, "Couldn’t save the update: {error}"),
            Self::Restart(error) => write!(
                f,
                "CortexMD was updated but couldn’t restart ({error}). Close it and open it again."
            ),
        }
    }
}

impl std::error::Error for UpdateError {}

// A newer version than this one.
// - `release_page`: the release on github.com, for its notes and downloads.
// - `installs_here`: this copy can download and install it itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub release_page: String,
    pub installs_here: bool,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    release_page: String,
    platforms: std::collections::HashMap<String, Asset>,
}

#[derive(Debug, Clone, Deserialize)]
struct Asset {
    url: String,
    sha256: String,
    size: u64,
}

// The release a check found, kept for the download, and the file downloaded for it.
#[derive(Default)]
struct Found {
    version: Option<Version>,
    asset: Option<Asset>,
    staged: Option<(Version, PathBuf)>,
}

pub struct Updater {
    config: UpdateConfig,
    http: reqwest::Client,
    found: Mutex<Found>,
    // One download at a time; held across its awaits.
    downloading: tokio::sync::Mutex<()>,
}

impl Default for Updater {
    fn default() -> Self {
        Self::with(UpdateConfig::this_app())
    }
}

impl Updater {
    pub(crate) fn with(config: UpdateConfig) -> Self {
        cortex_sync_client::install_tls();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .expect("an HTTPS client with no custom roots builds");
        Self {
            config,
            http,
            found: Mutex::new(Found::default()),
            downloading: tokio::sync::Mutex::new(()),
        }
    }

    // Reads the signed manifest; a newer version than this one, or None. A manifest whose
    // signature doesn't verify is refused before anything in it is read.
    pub async fn check(&self) -> Result<Option<Offer>, UpdateError> {
        let manifest_url = &self.config.manifest_url;
        let body = self.fetch(manifest_url, MANIFEST_LIMIT).await?;
        let signature = self
            .fetch(&format!("{manifest_url}.sig"), SIGNATURE_LIMIT)
            .await?;
        let manifest = verified(&body, &signature, &self.config.public_key)?;
        let version = Version::parse(&manifest.version).map_err(|_| UpdateError::Unreadable)?;
        if version <= self.config.current {
            return Ok(None);
        }
        if !manifest.release_page.starts_with("https://github.com/") {
            return Err(UpdateError::Unreadable);
        }
        let asset = self
            .config
            .platform
            .and_then(|platform| manifest.platforms.get(platform).cloned())
            .filter(|asset| is_sha256(&asset.sha256));
        let installs_here = asset.is_some() && self.can_stage().await;
        let mut found = lock(&self.found);
        found.version = Some(version.clone());
        found.asset = asset.filter(|_| installs_here);
        Ok(Some(Offer {
            version: version.to_string(),
            release_page: manifest.release_page,
            installs_here,
        }))
    }

    // Downloads the version the last check found beside where it goes, and keeps it only
    // when its size and SHA-256 match the manifest's.
    pub async fn download(&self) -> Result<(), UpdateError> {
        let _one = self.downloading.lock().await;
        let (version, asset) = {
            let found = lock(&self.found);
            if found
                .staged
                .as_ref()
                .is_some_and(|(staged, _)| Some(staged) == found.version.as_ref())
            {
                return Ok(());
            }
            match (&found.version, &found.asset) {
                (Some(version), Some(asset)) => (version.clone(), asset.clone()),
                _ => return Err(UpdateError::NothingReady),
            }
        };
        let (dir, extension) = self
            .config
            .install
            .stage()
            .ok_or(UpdateError::NothingReady)?;
        clear_stale(&dir).await;
        let ready = dir.join(format!("{STAGE_PREFIX}{version}{extension}"));
        let part = dir.join(format!("{STAGE_PREFIX}{version}{extension}.part"));
        let written = self.download_to(&asset, &part).await;
        if let Err(error) = written {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(error);
        }
        tokio::fs::rename(&part, &ready)
            .await
            .map_err(UpdateError::Disk)?;
        lock(&self.found).staged = Some((version, ready));
        Ok(())
    }

    // Puts the downloaded version in place and starts it; returns only when it couldn't.
    // The window saves everything first, as quitting does.
    pub fn install(&self) -> Result<Infallible, UpdateError> {
        match &self.config.install {
            Install::AppImage(target) => {
                self.replace(target)?;
                Err(UpdateError::Restart(restart_as(target)))
            }
            Install::Setup(_) => {
                Command::new(self.staged()?)
                    .args([
                        "/VERYSILENT",
                        "/SUPPRESSMSGBOXES",
                        "/NORESTART",
                        "/RELAUNCH",
                    ])
                    .spawn()
                    .map_err(UpdateError::Disk)?;
                std::process::exit(0)
            }
            Install::ByHand => Err(UpdateError::NothingReady),
        }
    }

    fn staged(&self) -> Result<PathBuf, UpdateError> {
        let staged = lock(&self.found).staged.clone();
        staged
            .map(|(_, path)| path)
            .ok_or(UpdateError::NothingReady)
    }

    // The downloaded AppImage over `target`, in one rename within its folder.
    fn replace(&self, target: &Path) -> Result<(), UpdateError> {
        std::fs::rename(self.staged()?, target).map_err(UpdateError::Disk)?;
        lock(&self.found).staged = None;
        Ok(())
    }

    // The body at `url`, refused when larger than `limit` bytes.
    async fn fetch(&self, url: &str, limit: u64) -> Result<Vec<u8>, UpdateError> {
        let mut response = self
            .http
            .get(url)
            .timeout(MANIFEST_TIMEOUT)
            .send()
            .await
            .map_err(|_| UpdateError::Offline)?;
        if !response.status().is_success() {
            return Err(UpdateError::Unreadable);
        }
        if response
            .content_length()
            .is_some_and(|length| length > limit)
        {
            return Err(UpdateError::Unreadable);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| UpdateError::Offline)? {
            body.extend_from_slice(&chunk);
            if body.len() as u64 > limit {
                return Err(UpdateError::Unreadable);
            }
        }
        Ok(body)
    }

    async fn download_to(&self, asset: &Asset, part: &Path) -> Result<(), UpdateError> {
        let mut response = self
            .http
            .get(&asset.url)
            .send()
            .await
            .map_err(|_| UpdateError::Offline)?;
        if !response.status().is_success() {
            return Err(UpdateError::Offline);
        }
        let mut file = tokio::fs::File::create(part)
            .await
            .map_err(UpdateError::Disk)?;
        let mut hash = Sha256::new();
        let mut size = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|_| UpdateError::Offline)? {
            size += chunk.len() as u64;
            if size > asset.size {
                return Err(UpdateError::Damaged);
            }
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(UpdateError::Disk)?;
        }
        file.sync_all().await.map_err(UpdateError::Disk)?;
        drop(file);
        if size != asset.size || hex(&hash.finalize()) != asset.sha256.to_ascii_lowercase() {
            return Err(UpdateError::Damaged);
        }
        make_runnable(part).await.map_err(UpdateError::Disk)
    }

    // Whether a download can be written where it waits: an AppImage in a folder this user
    // can't write to is updated by hand.
    async fn can_stage(&self) -> bool {
        let Some((dir, _)) = self.config.install.stage() else {
            return false;
        };
        if tokio::fs::create_dir_all(&dir).await.is_err() {
            return false;
        }
        let probe = dir.join(format!("{STAGE_PREFIX}probe"));
        let made = tokio::fs::File::create(&probe).await.is_ok();
        let _ = tokio::fs::remove_file(&probe).await;
        made
    }
}

// The manifest in `body`, once `signature` (base64 Ed25519 over the exact bytes) verifies.
fn verified(body: &[u8], signature: &[u8], key: &[u8; 32]) -> Result<Manifest, UpdateError> {
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| STANDARD.decode(text.trim()).ok())
        .ok_or(UpdateError::Untrusted)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(body, &signature)
        .map_err(|_| UpdateError::Untrusted)?;
    serde_json::from_slice(body).map_err(|_| UpdateError::Unreadable)
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// Earlier downloads and half-finished ones, from a version since replaced.
async fn clear_stale(dir: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGE_PREFIX)
        {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

#[cfg(unix)]
async fn make_runnable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).await
}

#[cfg(not(unix))]
async fn make_runnable(_path: &Path) -> io::Result<()> {
    Ok(())
}

// Becomes the program at `path`; returns only when that failed.
#[cfg(unix)]
fn restart_as(path: &Path) -> io::Error {
    use std::os::unix::process::CommandExt;
    Command::new(path).exec()
}

#[cfg(not(unix))]
fn restart_as(path: &Path) -> io::Error {
    match Command::new(path).spawn() {
        Ok(_) => std::process::exit(0),
        Err(error) => error,
    }
}

#[cfg(test)]
mod tests;
