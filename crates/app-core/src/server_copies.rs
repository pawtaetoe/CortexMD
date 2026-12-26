// The folders of the synced copies on this device, all in `<app data>/server-vaults/`: each
// user's own vault in `u-<hash>` (docs/02 §4), and spaces and share roots (`spaces`). Up to
// 0.5.0 a user's copy was named by the server's address alone; `move_old_copies` gives each
// of those to the user it belongs to, or moves it aside until they sign in (`take_back`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use vault_core::{Manifest, RevHash, is_copy_of};

use crate::server_link::{SETTINGS_FILE, ServerSettings};
use crate::space_record::RECORD_FILE;

const SERVER_VAULTS_FOLDER: &str = "server-vaults";
const USER_FOLDER_PREFIX: &str = "u-";
// Between the name of a folder moved aside and when that was, in Unix seconds.
const ASIDE_MARK: &str = ".old-";
// Hex chars of the hash naming a user's copy.
const HASH_LEN: usize = 16;
// Waits between tries while another app, such as a virus scanner, holds a folder on Windows.
const IN_USE_PAUSES: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(900),
];

// The folder named `folder` among the copies.
pub fn root_folder(data_dir: &Path, folder: &str) -> PathBuf {
    data_dir.join(SERVER_VAULTS_FOLDER).join(folder)
}

// Where `user`'s copy of the server at `url` is kept, so a copy is never synced with another
// server or user.
pub fn user_folder(data_dir: &Path, url: &str, user: &str) -> PathBuf {
    // Neither holds a line break, so no two pairs give the same text.
    let hash = short_hash(&format!("{url}\n{user}"));
    root_folder(data_dir, &format!("{USER_FOLDER_PREFIX}{hash}"))
}

// Whether the copy open at `root` is the one in `folder`. By name, as an open copy's root is
// the canonical path.
pub fn same_copy(root: &Path, folder: &Path) -> bool {
    root.file_name() == folder.file_name()
}

fn short_hash(text: &str) -> String {
    RevHash::of(text.as_bytes()).as_str()[..HASH_LEN].to_owned()
}

// Moves a folder whose owner this device can't tell out of the way, kept as it is.
pub fn move_aside(folder: &Path) -> io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut aside = folder.as_os_str().to_owned();
    aside.push(format!("{ASIDE_MARK}{now}"));
    eprintln!(
        "Moved an unknown copy aside to {}",
        Path::new(&aside).display()
    );
    rename(folder, Path::new(&aside))
}

// Moves each copy named by its address alone to its owner's folder, or aside when the app's
// records don't tell whose it is. Run while no copy is open, and before a sign-in changes
// those records. Each move is one rename, so an interrupted run is finished by the next. An
// error leaves the rest where they are: open no copy then, so none is downloaded afresh.
pub fn move_old_copies(data_dir: &Path) -> io::Result<()> {
    let old = old_copies(data_dir)?;
    if old.is_empty() {
        return Ok(());
    }
    let records = Records::read(data_dir)?;
    for name in old {
        let from = root_folder(data_dir, &name);
        match records.owner_folder(data_dir, &name) {
            // One already there may hold unsynced edits too, so neither replaces the other.
            Some(to) if !to.try_exists()? => rename(&from, &to)?,
            _ => move_aside(&from)?,
        }
    }
    Ok(())
}

// The copies of the server at `url` that `move_old_copies` moved aside, newest first.
pub fn copies_aside(data_dir: &Path, url: &str) -> io::Result<Vec<PathBuf>> {
    let old_name = short_hash(url) + ASIDE_MARK;
    let mut aside: Vec<(u64, PathBuf)> = folder_names(data_dir)?
        .into_iter()
        .filter_map(|name| {
            let moved_at = name.strip_prefix(&old_name)?.parse().ok()?;
            Some((moved_at, root_folder(data_dir, &name)))
        })
        .collect();
    aside.sort_unstable_by(|a, b| b.cmp(a));
    Ok(aside.into_iter().map(|(_, folder)| folder).collect())
}

// Moves the first of `aside` that is `user`'s, going by `manifest`, to `own`, their folder,
// which mustn't exist yet. The others stay aside.
pub fn take_back(aside: &[PathBuf], own: &Path, user: &str, manifest: &Manifest) -> io::Result<()> {
    for copy in aside {
        match is_copy_of(copy, user, manifest) {
            Ok(true) => return rename(copy, own),
            Ok(false) => {}
            Err(error) => eprintln!("Couldn't tell whose {} is: {error}", copy.display()),
        }
    }
    Ok(())
}

// The names of the folders named by an address alone.
fn old_copies(data_dir: &Path) -> io::Result<Vec<String>> {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    let mut old = folder_names(data_dir)?;
    old.retain(|name| name.len() == HASH_LEN && name.bytes().all(hex));
    Ok(old)
}

// The name of every folder among the copies.
fn folder_names(data_dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(data_dir.join(SERVER_VAULTS_FOLDER)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    entries
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

// Who the list of spaces was last read for, at which server; it outlives a sign-out.
#[derive(Deserialize)]
struct SpacesOwner {
    url: String,
    user: String,
}

// What the app's data folder tells of who signed in where.
struct Records {
    settings: ServerSettings,
    spaces: Option<SpacesOwner>,
}

impl Records {
    fn read(data_dir: &Path) -> io::Result<Self> {
        Ok(Self {
            settings: read_record(data_dir, SETTINGS_FILE)?.unwrap_or_default(),
            spaces: read_record(data_dir, RECORD_FILE)?,
        })
    }

    // The folder of the user the copy named `old` belongs to, if known.
    fn owner_folder(&self, data_dir: &Path, old: &str) -> Option<PathBuf> {
        let named = |url: &&str| short_hash(url) == old;
        let signed_in = self.settings.url.as_deref().filter(named);
        let listed = self.spaces.as_ref().filter(|kept| named(&&*kept.url));
        let url = signed_in.or(listed.map(|kept| kept.url.as_str()))?;
        let user = self
            .settings
            .user
            .as_deref()
            .filter(|_| signed_in.is_some());
        let owner = match (user, listed.map(|kept| kept.user.as_str())) {
            (Some(user), Some(before)) if user != before => {
                // The vault's id is kept once sync starts. Without one the copy is still the
                // earlier user's; with one it may hold both users' pages.
                self.settings.vault_id.is_none().then_some(before)?
            }
            (user, before) => user.or(before)?,
        };
        Some(user_folder(data_dir, url, owner))
    }
}

// The app's record `name`; None if there is none or it is damaged. Any other failure is an
// error, as it may pass and the record still name an owner.
fn read_record<T: DeserializeOwned>(data_dir: &Path, name: &str) -> io::Result<Option<T>> {
    match fs::read(data_dir.join(name)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)
            .inspect_err(|error| eprintln!("{name} is damaged, so it names no owner: {error}"))
            .ok()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    for pause in IN_USE_PAUSES {
        match fs::rename(from, to) {
            Err(error) if cfg!(windows) && error.kind() != io::ErrorKind::NotFound => {
                thread::sleep(pause);
            }
            done => return done,
        }
    }
    fs::rename(from, to)
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    const URL: &str = "https://a.example.com";
    const OTHER_URL: &str = "https://b.example.com";
    const PAGE: &str = "typed offline\n";

    // Where 0.5.0 kept the copy of the server at `url`.
    pub(crate) fn old_folder(data_dir: &Path, url: &str) -> PathBuf {
        root_folder(data_dir, &short_hash(url))
    }

    fn name_of(url: &str, user: &str) -> String {
        let folder = user_folder(Path::new("/data"), url, user);
        folder.file_name().unwrap().to_str().unwrap().to_owned()
    }

    // An app data folder as 0.5.0 left it.
    struct Data(tempfile::TempDir);

    impl Data {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn path(&self) -> &Path {
            self.0.path()
        }

        fn with_copy(self, url: &str) -> Self {
            let folder = old_folder(self.path(), url);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("a.md"), PAGE).unwrap();
            self
        }

        fn signed_in(self, url: &str, user: Option<&str>, vault_id: Option<&str>) -> Self {
            let device = user.map(|user| format!("{user}-laptop"));
            let settings = json!({
                "enabled": true, "url": url, "user": user, "deviceId": device,
                "vaultId": vault_id,
            });
            fs::write(self.path().join("server.json"), settings.to_string()).unwrap();
            self
        }

        fn spaces_listed(self, url: &str, user: &str) -> Self {
            let record = json!({ "url": url, "user": user, "spaces": [] });
            fs::write(self.path().join("spaces.json"), record.to_string()).unwrap();
            self
        }

        fn upgrade(&self) {
            move_old_copies(self.path()).unwrap();
        }

        // Every folder among the copies, with its page.
        fn copies(&self) -> Vec<(String, String)> {
            let entries = fs::read_dir(root_folder(self.path(), "")).unwrap();
            let mut copies: Vec<_> = entries
                .map(|entry| {
                    let entry = entry.unwrap();
                    let page = fs::read_to_string(entry.path().join("a.md")).unwrap();
                    (entry.file_name().into_string().unwrap(), page)
                })
                .collect();
            copies.sort();
            copies
        }

        fn assert_owned_by(&self, url: &str, user: &str) {
            assert_eq!(self.copies(), [(name_of(url, user), PAGE.to_owned())]);
        }

        fn assert_aside(&self, url: &str) {
            let copies = self.copies();
            let [(name, page)] = copies.as_slice() else {
                panic!("{copies:?}");
            };
            assert!(name.starts_with(&format!("{}.old-", short_hash(url))));
            assert_eq!(page, PAGE);
        }
    }

    // A name worked out anew would leave the copies already on devices behind.
    #[test]
    fn the_names_of_copies_never_change() {
        let dir = Path::new("/data");
        let old = Path::new("/data/server-vaults/93d446a9d8ca42b5");
        assert_eq!(old_folder(dir, URL), old);
        let alices = Path::new("/data/server-vaults/u-8e225c45cbe74b4e");
        assert_eq!(user_folder(dir, URL, "alice"), alices);
    }

    #[test]
    fn each_server_and_user_has_a_copy_of_their_own() {
        let dir = Path::new("/data");
        let alices = user_folder(dir, URL, "alice");
        for others in [
            user_folder(dir, URL, "bob"),
            user_folder(dir, OTHER_URL, "alice"),
            old_folder(dir, URL),
        ] {
            assert!(!same_copy(&alices, &others), "{}", others.display());
        }
        assert!(same_copy(Path::new("/real/u-8e225c45cbe74b4e"), &alices));
    }

    #[test]
    fn the_signed_in_users_copy_becomes_theirs() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("alice"), Some("v1"))
            .spaces_listed(URL, "alice");
        data.upgrade();
        data.assert_owned_by(URL, "alice");
    }

    #[test]
    fn without_a_list_of_spaces_the_signed_in_user_owns_the_copy() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("alice"), None);
        data.upgrade();
        data.assert_owned_by(URL, "alice");
    }

    #[test]
    fn after_signing_out_the_copy_stays_the_last_users() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, None, None)
            .spaces_listed(URL, "alice");
        data.upgrade();
        data.assert_owned_by(URL, "alice");
    }

    #[test]
    fn a_copy_the_next_user_never_synced_stays_the_earlier_users() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("bob"), None)
            .spaces_listed(URL, "alice");
        data.upgrade();
        data.assert_owned_by(URL, "alice");
    }

    #[test]
    fn a_copy_two_users_may_have_synced_is_kept_aside() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("bob"), Some("v2"))
            .spaces_listed(URL, "alice");
        data.upgrade();
        data.assert_aside(URL);
    }

    #[test]
    fn a_copy_of_a_server_no_record_names_is_kept_aside() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(OTHER_URL, Some("bob"), Some("v2"))
            .spaces_listed(OTHER_URL, "bob");
        data.upgrade();
        data.assert_aside(URL);
    }

    #[test]
    fn a_copy_with_only_damaged_records_is_kept_aside() {
        let data = Data::new().with_copy(URL);
        fs::write(data.path().join("server.json"), "{").unwrap();
        fs::write(data.path().join("spaces.json"), "").unwrap();
        data.upgrade();
        data.assert_aside(URL);
    }

    #[test]
    fn copies_of_two_servers_each_go_to_their_own_user() {
        let data = Data::new()
            .with_copy(URL)
            .with_copy(OTHER_URL)
            .signed_in(OTHER_URL, Some("bob"), None)
            .spaces_listed(URL, "alice");
        data.upgrade();
        let mut expected = [name_of(URL, "alice"), name_of(OTHER_URL, "bob")];
        expected.sort();
        let names: Vec<_> = data.copies().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn upgrading_twice_changes_nothing_more() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("alice"), Some("v1"));
        data.upgrade();
        // Another user signing in since doesn't take it over.
        let data = data.signed_in(URL, Some("bob"), Some("v2"));
        data.upgrade();
        data.assert_owned_by(URL, "alice");

        let unknown = Data::new().with_copy(URL);
        unknown.upgrade();
        let aside = unknown.copies();
        let unknown = unknown.signed_in(URL, Some("bob"), None);
        unknown.upgrade();
        assert_eq!(unknown.copies(), aside);
    }

    #[test]
    fn an_old_copy_never_replaces_the_one_its_owner_has() {
        let data = Data::new()
            .with_copy(URL)
            .signed_in(URL, Some("alice"), Some("v1"));
        let kept = user_folder(data.path(), URL, "alice");
        fs::create_dir_all(&kept).unwrap();
        fs::write(kept.join("a.md"), "newer\n").unwrap();
        data.upgrade();
        let copies = data.copies();
        assert_eq!(copies.len(), 2);
        let pages: Vec<_> = copies.iter().map(|(_, page)| page.as_str()).collect();
        assert!(pages.contains(&PAGE) && pages.contains(&"newer\n"));
        assert_eq!(fs::read_to_string(kept.join("a.md")).unwrap(), "newer\n");
    }

    #[test]
    fn records_that_cant_be_read_now_leave_the_copy_for_the_next_try() {
        let data = Data::new().with_copy(URL).spaces_listed(URL, "alice");
        // A folder in the file's place can't be read as one.
        let settings = data.path().join("server.json");
        fs::create_dir(&settings).unwrap();
        assert!(move_old_copies(data.path()).is_err());
        assert!(old_folder(data.path(), URL).join("a.md").is_file());

        fs::remove_dir(&settings).unwrap();
        data.upgrade();
        data.assert_owned_by(URL, "alice");
    }

    #[test]
    fn spaces_and_folders_already_aside_are_left_alone() {
        let data = Data::new().signed_in(URL, Some("alice"), None);
        let aside = format!("{}.old-1", short_hash(URL));
        let names = [
            aside.as_str(),
            "p-0123456789ab",
            "s-0123456789abcd",
            "s-team",
        ];
        for name in names {
            let folder = root_folder(data.path(), name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("a.md"), PAGE).unwrap();
        }
        data.upgrade();
        let left: Vec<_> = data.copies().into_iter().map(|(name, _)| name).collect();
        let mut expected = names.map(str::to_owned);
        expected.sort();
        assert_eq!(left, expected);
    }

    #[test]
    fn a_servers_copies_aside_are_found_newest_first() {
        let data = Data::new().with_copy(URL);
        let [old, other] = [URL, OTHER_URL].map(short_hash);
        let folder = |name: String| root_folder(data.path(), &name);
        let [older, newer] = [9, 10].map(|secs| folder(format!("{old}.old-{secs}")));
        let others = folder(format!("{other}.old-11"));
        for copy in [&older, &newer, &others] {
            fs::create_dir(copy).unwrap();
        }
        assert_eq!(copies_aside(data.path(), URL).unwrap(), [newer, older]);
    }

    #[test]
    fn a_device_with_no_copies_has_nothing_to_move() {
        move_old_copies(Data::new().path()).unwrap();
        assert!(copies_aside(Data::new().path(), URL).unwrap().is_empty());
    }
}
