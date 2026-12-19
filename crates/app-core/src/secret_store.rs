// Where the app keeps its secrets between launches: the OS credential store on desktop and
// iOS, and on Android, for now, a file in the app's own data folder (docs/03 §5).

use std::borrow::Cow;
use std::io;
use std::path::PathBuf;

use crate::vault_place::write_data;

#[cfg(feature = "keyring")]
const KEYRING_SERVICE: &str = "CortexMD";
// Each public link's full address, by link id (docs/06 §10, Code).
const LINK_ADDRESS_PREFIX: &str = "public-link-";
const LINK_ADDRESS_FOLDER: &str = "public-links";

pub trait SecretStore: Send + Sync {
    // None when no secret was kept yet.
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, secret: &str) -> Result<(), String>;
    // Forgets the secret; nothing kept is no error.
    fn clear(&self) -> Result<(), String>;
}

// Saves `secret` over the kept one. A refused save clears the store instead, so the secret
// being replaced never comes back at the next launch.
// - Ok(true): saved. Ok(false): nothing kept now.
// - Err: the clear failed too, so the store may still hold the replaced secret.
pub fn replace(store: &dyn SecretStore, secret: &str) -> Result<bool, String> {
    let Err(refused) = store.save(secret) else {
        return Ok(true);
    };
    eprintln!(
        "The credential store refused a new secret, so it lasts this session only: {refused}"
    );
    store.clear().map(|()| false)
}

// Windows Credential Manager, the Linux Secret Service or Apple's Keychain, one entry per
// secret. Calls may wait on the OS (an unlock prompt), so they run off the async runtime.
#[cfg(feature = "keyring")]
pub struct Keyring {
    user: Cow<'static, str>,
}

#[cfg(feature = "keyring")]
impl Keyring {
    // The local MCP endpoint's bearer token (docs/02 §6).
    pub const AGENT: Keyring = Keyring {
        user: Cow::Borrowed("mcp-token"),
    };
    // The Server side's device token (docs/02 §1, Device Tokens).
    pub const DEVICE: Keyring = Keyring {
        user: Cow::Borrowed("server-device-token"),
    };
    // The GitHub work token (docs/04 §2).
    pub const GITHUB: Keyring = Keyring {
        user: Cow::Borrowed("github-work-token"),
    };
    // The GitHub admin token, apart from the work token (docs/04 §2).
    pub const GITHUB_ADMIN: Keyring = Keyring {
        user: Cow::Borrowed("github-admin-token"),
    };

    // The full address of the public link `link_id`, which the caller has checked.
    pub fn link_address(link_id: &str) -> Self {
        Self {
            user: Cow::Owned(format!("{LINK_ADDRESS_PREFIX}{link_id}")),
        }
    }

    #[cfg(not(target_os = "ios"))]
    fn entry(&self) -> keyring_core::Result<keyring_core::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, &self.user).map(|entry| entry.inner)
    }

    // The app's own access group, readable after the first unlock so background syncs work,
    // and never restored onto another device, as the device token names this one.
    #[cfg(target_os = "ios")]
    fn entry(&self) -> keyring_core::Result<keyring_core::Entry> {
        use keyring_core::api::CredentialStoreApi;

        let policy = std::collections::HashMap::from([(
            "access-policy",
            "after-first-unlock-this-device-only",
        )]);
        apple_native_keyring_store::protected::Store::new()?.build(
            KEYRING_SERVICE,
            &self.user,
            Some(&policy),
        )
    }
}

#[cfg(feature = "keyring")]
impl SecretStore for Keyring {
    fn load(&self) -> Result<Option<String>, String> {
        match self.entry().and_then(|entry| entry.get_password()) {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        self.entry()
            .and_then(|entry| entry.set_password(secret))
            .map_err(|error| error.to_string())
    }

    fn clear(&self) -> Result<(), String> {
        match self.entry().and_then(|entry| entry.delete_credential()) {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

// A secret in a file in the app's private data folder, which Android sandboxes per app.
// Temporary on Android until its Keystore holds it.
pub struct SecretFile {
    dir: PathBuf,
    name: Cow<'static, str>,
}

impl SecretFile {
    // The Server side's device token, as `Keyring::DEVICE` keeps it on desktop.
    pub fn device(data_dir: PathBuf) -> Self {
        Self {
            dir: data_dir,
            name: Cow::Borrowed("server-device-token"),
        }
    }

    // The GitHub work token, as `Keyring::GITHUB` keeps it on desktop.
    pub fn github(data_dir: PathBuf) -> Self {
        Self {
            dir: data_dir,
            name: Cow::Borrowed("github-work-token"),
        }
    }

    // The GitHub admin token, as `Keyring::GITHUB_ADMIN` keeps it on desktop.
    pub fn github_admin(data_dir: PathBuf) -> Self {
        Self {
            dir: data_dir,
            name: Cow::Borrowed("github-admin-token"),
        }
    }

    // The agent endpoint's bearer token, as `Keyring::AGENT` keeps it on desktop.
    pub fn agent(data_dir: PathBuf) -> Self {
        Self {
            dir: data_dir,
            name: Cow::Borrowed("agent-token"),
        }
    }

    // A public link's full address, as `Keyring::link_address` keeps it on desktop; the
    // caller has checked `link_id` is safe as a file name.
    pub fn link_address(data_dir: &std::path::Path, link_id: &str) -> Self {
        Self {
            dir: data_dir.join(LINK_ADDRESS_FOLDER),
            name: Cow::Owned(format!("{LINK_ADDRESS_PREFIX}{link_id}")),
        }
    }
}

impl SecretStore for SecretFile {
    fn load(&self) -> Result<Option<String>, String> {
        match std::fs::read_to_string(self.dir.join(&*self.name)) {
            Ok(secret) if !secret.trim().is_empty() => Ok(Some(secret.trim().to_owned())),
            Ok(_) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    // Replaced whole, so a crash never leaves half a token.
    fn save(&self, secret: &str) -> Result<(), String> {
        write_data(&self.dir, &self.name, secret).map_err(|error| error.to_string())
    }

    fn clear(&self) -> Result<(), String> {
        match std::fs::remove_file(self.dir.join(&*self.name)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_file_keeps_the_token_for_the_next_launch() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretFile::device(dir.path().to_path_buf());
        assert_eq!(store.load().unwrap(), None);
        store.save("cxd_first").unwrap();
        store.save("cxd_second").unwrap();
        let next_launch = SecretFile::device(dir.path().to_path_buf());
        assert_eq!(next_launch.load().unwrap().as_deref(), Some("cxd_second"));
    }

    #[test]
    fn a_cleared_secret_file_holds_no_token_and_clearing_twice_is_fine() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretFile::github(dir.path().to_path_buf());
        store.save("ghp_work").unwrap();
        store.clear().unwrap();
        assert_eq!(store.load().unwrap(), None);
        store.clear().unwrap();
    }

    #[test]
    fn the_admin_token_is_kept_apart_from_the_work_token() {
        let dir = tempfile::tempdir().unwrap();
        let work = SecretFile::github(dir.path().to_path_buf());
        let admin = SecretFile::github_admin(dir.path().to_path_buf());
        work.save("ghp_work").unwrap();
        admin.save("ghp_admin").unwrap();
        admin.clear().unwrap();
        assert_eq!(admin.load().unwrap(), None);
        assert_eq!(work.load().unwrap().as_deref(), Some("ghp_work"));
    }

    #[test]
    fn an_empty_secret_file_holds_no_token() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("server-device-token"), "\n").unwrap();
        let store = SecretFile::device(dir.path().to_path_buf());
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn an_unreadable_secret_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be can't be read as one.
        std::fs::create_dir(dir.path().join("server-device-token")).unwrap();
        let store = SecretFile::device(dir.path().to_path_buf());
        assert!(store.load().is_err());
    }
}
