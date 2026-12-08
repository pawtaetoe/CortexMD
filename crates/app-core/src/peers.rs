// Peers kept on this device (docs/06 §11), in the app's data folder, never the vault:
// - `device`: the user's Peers while no server is on, uploaded once one is.
// - `cache`: the server's list as last read, so pickers work offline; it belongs to one
//   server and user, and is never shown for another.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Deserializer, Serialize};

use crate::lock;
use crate::vault_place::write_data;

const PEERS_FILE: &str = "peers.json";
const MAX_NAME_LEN: usize = 100;
// The longest address SMTP carries.
const MAX_EMAIL_LEN: usize = 254;
// GitHub's own limit.
const MAX_LOGIN_LEN: usize = 39;

// One peer as the server sends it; `user` is their account there, None on the device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    #[serde(deserialize_with = "id_text")]
    pub id: String,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub github_login: Option<String>,
}

// The server may number its ids; they are only ever sent back.
pub(crate) fn id_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        Text(String),
        Number(i64),
    }
    Ok(match Id::deserialize(deserializer)? {
        Id::Text(text) => text,
        Id::Number(number) => number.to_string(),
    })
}

// A new peer as entered, checked: `POST /api/v1/peers` takes it as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerDraft {
    pub name: String,
    pub email: String,
    pub github_login: Option<String>,
}

// The fields an edit changes, checked; `github_login: Some(None)` clears it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_login: Option<Option<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PeerError {
    // What was entered can't be used, in words for the user.
    Invalid(&'static str),
    // Another peer has that email.
    Duplicate,
    NotFound,
}

impl PeerDraft {
    pub fn checked(name: &str, email: &str, github_login: Option<&str>) -> Result<Self, PeerError> {
        Ok(Self {
            name: checked_name(name)?,
            email: checked_email(email)?,
            github_login: checked_login(github_login)?,
        })
    }
}

impl PeerChange {
    pub fn checked(
        name: Option<&str>,
        email: Option<&str>,
        github_login: Option<Option<&str>>,
    ) -> Result<Self, PeerError> {
        Ok(Self {
            name: name.map(checked_name).transpose()?,
            email: email.map(checked_email).transpose()?,
            github_login: github_login.map(checked_login).transpose()?,
        })
    }

    fn apply(&self, peer: &mut Peer) {
        if let Some(name) = &self.name {
            peer.name.clone_from(name);
        }
        if let Some(email) = &self.email {
            peer.email.clone_from(email);
        }
        if let Some(login) = &self.github_login {
            peer.github_login.clone_from(login);
        }
    }
}

fn checked_name(name: &str) -> Result<String, PeerError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PeerError::Invalid("Enter the person’s name."));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(PeerError::Invalid(
            "That name is too long. Use 100 characters or fewer.",
        ));
    }
    Ok(name.to_owned())
}

pub fn checked_email(email: &str) -> Result<String, PeerError> {
    let email = email.trim();
    let well_formed = email.len() <= MAX_EMAIL_LEN
        && !email.chars().any(char::is_whitespace)
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        });
    if !well_formed {
        return Err(PeerError::Invalid(
            "That isn’t an email address. It looks like name@example.com.",
        ));
    }
    Ok(email.to_owned())
}

// A GitHub username, without a leading @; blank is none.
fn checked_login(login: Option<&str>) -> Result<Option<String>, PeerError> {
    let login = login
        .map(|login| login.trim().trim_start_matches('@'))
        .unwrap_or_default();
    if login.is_empty() {
        return Ok(None);
    }
    let well_formed = login.len() <= MAX_LOGIN_LEN
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !login.starts_with('-')
        && !login.ends_with('-');
    if !well_formed {
        return Err(PeerError::Invalid(
            "That isn’t a GitHub username. It has letters, digits and single dashes.",
        ));
    }
    Ok(Some(login.to_owned()))
}

fn same_email(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

// The server's list as last read, and whose it is.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Cache {
    server: String,
    user: String,
    peers: Vec<Peer>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PeerFile {
    #[serde(default)]
    device: Vec<Peer>,
    #[serde(default)]
    cache: Option<Cache>,
}

// The file, changed one at a time; each change is written before the next starts.
pub struct PeerBook {
    data_dir: PathBuf,
    file: Mutex<PeerFile>,
}

impl PeerBook {
    // The kept Peers; none if none were kept or the file is unreadable.
    pub fn load(data_dir: &Path) -> Self {
        let file = match std::fs::read_to_string(data_dir.join(PEERS_FILE)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                eprintln!("The kept Peers are damaged, so none show: {error}");
                PeerFile::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => PeerFile::default(),
            Err(error) => {
                eprintln!("Couldn't read the kept Peers: {error}");
                PeerFile::default()
            }
        };
        Self {
            data_dir: data_dir.to_path_buf(),
            file: Mutex::new(file),
        }
    }

    // Changes the file with `change`, keeping it only once written.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut PeerFile) -> Result<T, PeerError>,
    ) -> io::Result<Result<T, PeerError>> {
        let mut file = lock(&self.file);
        let mut next = file.clone();
        let done = match change(&mut next) {
            Ok(done) => done,
            Err(error) => return Ok(Err(error)),
        };
        let text = serde_json::to_string(&next).map_err(io::Error::other)?;
        write_data(&self.data_dir, PEERS_FILE, &text)?;
        *file = next;
        Ok(Ok(done))
    }

    // The Peers kept for use without a server, by name.
    pub fn device(&self) -> Vec<Peer> {
        sorted(lock(&self.file).device.clone())
    }

    pub fn add(&self, draft: PeerDraft) -> io::Result<Result<Peer, PeerError>> {
        self.change(|file| {
            if file
                .device
                .iter()
                .any(|peer| same_email(&peer.email, &draft.email))
            {
                return Err(PeerError::Duplicate);
            }
            let peer = Peer {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: draft.name,
                email: draft.email,
                user: None,
                github_login: draft.github_login,
            };
            file.device.push(peer.clone());
            Ok(peer)
        })
    }

    pub fn edit(&self, id: &str, change: &PeerChange) -> io::Result<Result<Peer, PeerError>> {
        self.change(|file| {
            if let Some(email) = &change.email
                && file
                    .device
                    .iter()
                    .any(|peer| peer.id != id && same_email(&peer.email, email))
            {
                return Err(PeerError::Duplicate);
            }
            let peer = file
                .device
                .iter_mut()
                .find(|peer| peer.id == id)
                .ok_or(PeerError::NotFound)?;
            change.apply(peer);
            Ok(peer.clone())
        })
    }

    pub fn remove(&self, id: &str) -> io::Result<Result<(), PeerError>> {
        self.change(|file| {
            let before = file.device.len();
            file.device.retain(|peer| peer.id != id);
            if file.device.len() == before {
                return Err(PeerError::NotFound);
            }
            Ok(())
        })
    }

    // Drops the device's Peers once the server has them, keeping its list in their place.
    pub fn uploaded(&self, server: &str, user: &str, peers: Vec<Peer>) -> io::Result<()> {
        self.change(|file| {
            file.device.clear();
            file.cache = Some(cache(server, user, peers));
            Ok(())
        })
        .map(drop)
    }

    // The server's list as last read for `user` there, if any.
    pub fn cached(&self, server: &str, user: &str) -> Option<Vec<Peer>> {
        let file = lock(&self.file);
        let cache = file.cache.as_ref()?;
        (cache.server == server && cache.user == user).then(|| sorted(cache.peers.clone()))
    }

    pub fn keep(&self, server: &str, user: &str, peers: Vec<Peer>) -> io::Result<()> {
        self.change(|file| {
            file.cache = Some(cache(server, user, peers));
            Ok(())
        })
        .map(drop)
    }
}

fn cache(server: &str, user: &str, peers: Vec<Peer>) -> Cache {
    Cache {
        server: server.to_owned(),
        user: user.to_owned(),
        peers,
    }
}

// By name, then email, as people look for them.
pub fn sorted(mut peers: Vec<Peer>) -> Vec<Peer> {
    peers.sort_by_cached_key(|peer| (peer.name.to_lowercase(), peer.email.to_lowercase()));
    peers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, email: &str, login: Option<&str>) -> PeerDraft {
        PeerDraft::checked(name, email, login).unwrap()
    }

    #[test]
    fn entries_are_trimmed_and_checked() {
        assert_eq!(
            draft(" Bea ", " bea@example.com ", Some(" @bea-k ")),
            PeerDraft {
                name: "Bea".into(),
                email: "bea@example.com".into(),
                github_login: Some("bea-k".into()),
            }
        );
        assert_eq!(draft("Bea", "b@x", Some("  ")).github_login, None);
        let invalid = |name: &str, email: &str, login: Option<&str>| {
            matches!(
                PeerDraft::checked(name, email, login),
                Err(PeerError::Invalid(_))
            )
        };
        assert!(invalid(" ", "b@x", None));
        assert!(invalid(&"n".repeat(101), "b@x", None));
        assert!(!invalid(&"n".repeat(100), "b@x", None));
        for email in ["", "bea", "@x", "b@", "b a@x", "b@x@y"] {
            assert!(invalid("Bea", email, None), "{email}");
        }
        for login in ["-bea", "bea-", "be_a", "b a", &"a".repeat(40)] {
            assert!(invalid("Bea", "b@x", Some(login)), "{login}");
        }
        assert!(!invalid("Bea", "b@x", Some(&"a".repeat(39))));
    }

    #[test]
    fn device_peers_are_kept_between_launches_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let book = PeerBook::load(dir.path());
        let zoe = book
            .add(draft("Zoe", "zoe@example.com", None))
            .unwrap()
            .unwrap();
        book.add(draft("adam", "adam@example.com", Some("adam")))
            .unwrap()
            .unwrap();
        let names = |peers: Vec<Peer>| peers.into_iter().map(|peer| peer.name).collect::<Vec<_>>();
        assert_eq!(names(PeerBook::load(dir.path()).device()), ["adam", "Zoe"]);

        let change = PeerChange::checked(None, None, Some(Some("zoe-g"))).unwrap();
        let edited = book.edit(&zoe.id, &change).unwrap().unwrap();
        assert_eq!(edited.github_login.as_deref(), Some("zoe-g"));
        assert_eq!(edited.email, "zoe@example.com");
        book.remove(&zoe.id).unwrap().unwrap();
        assert_eq!(names(PeerBook::load(dir.path()).device()), ["adam"]);
        assert_eq!(book.remove(&zoe.id).unwrap(), Err(PeerError::NotFound));
    }

    #[test]
    fn an_email_is_kept_once_whatever_its_case() {
        let dir = tempfile::tempdir().unwrap();
        let book = PeerBook::load(dir.path());
        book.add(draft("Bea", "bea@example.com", None))
            .unwrap()
            .unwrap();
        let ann = book
            .add(draft("Ann", "ann@example.com", None))
            .unwrap()
            .unwrap();
        assert_eq!(
            book.add(draft("B", "BEA@example.com", None)).unwrap(),
            Err(PeerError::Duplicate)
        );
        let taken = PeerChange::checked(None, Some("Bea@Example.com"), None).unwrap();
        assert_eq!(
            book.edit(&ann.id, &taken).unwrap(),
            Err(PeerError::Duplicate)
        );
        // Its own address, recased, is no clash.
        let own = PeerChange::checked(None, Some("ANN@example.com"), None).unwrap();
        assert_eq!(
            book.edit(&ann.id, &own).unwrap().unwrap().email,
            "ANN@example.com"
        );
    }

    #[test]
    fn the_cache_shows_only_for_its_own_server_and_user() {
        let dir = tempfile::tempdir().unwrap();
        let book = PeerBook::load(dir.path());
        book.add(draft("Bea", "bea@example.com", None))
            .unwrap()
            .unwrap();
        let listed = vec![Peer {
            id: "7".into(),
            name: "Bea".into(),
            email: "bea@example.com".into(),
            user: Some("bea".into()),
            github_login: None,
        }];
        book.uploaded("https://a.example.com", "alice", listed.clone())
            .unwrap();
        assert!(book.device().is_empty());
        let next = PeerBook::load(dir.path());
        assert_eq!(next.cached("https://a.example.com", "alice"), Some(listed));
        assert_eq!(next.cached("https://b.example.com", "alice"), None);
        assert_eq!(next.cached("https://a.example.com", "bob"), None);
    }

    #[test]
    fn numbered_ids_from_the_server_read_as_text() {
        let peer: Peer = serde_json::from_str(
            r#"{"id":12,"name":"Bea","email":"b@x","user":null,"githubLogin":null}"#,
        )
        .unwrap();
        assert_eq!(peer.id, "12");
    }
}
