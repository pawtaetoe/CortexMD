// Each user's Peers (docs/06 §11): only their owner sees or changes them.

use crate::db::peers::{self, NewPeer, PeerRow};
use crate::domain::directory::{
    Directory, DirectoryError, DirectoryResult, label, normalize_email,
};
use crate::domain::secrets::random_hex;

// Random bytes in a peer id: 16 hex characters.
const PEER_ID_BYTES: usize = 8;
// Device-kept peers uploaded at once, at most.
pub const MAX_IMPORT: usize = 1000;
// GitHub's limit on usernames.
const MAX_GITHUB_LOGIN_CHARS: usize = 39;

// A peer as given: a name, an email and maybe a GitHub username.
#[derive(Clone, Debug)]
pub struct PeerFields {
    pub name: String,
    pub email: String,
    pub github_login: Option<String>,
}

// The fields an edit changes; `github_login: Some(None)` clears it.
#[derive(Clone, Debug, Default)]
pub struct PeerEdit {
    pub name: Option<String>,
    pub email: Option<String>,
    pub github_login: Option<Option<String>>,
}

// A peer's fields as stored, checked.
struct Checked {
    name: String,
    email: String,
    github_login: Option<String>,
}

impl Checked {
    fn of(name: &str, email: &str, github_login: Option<&str>) -> DirectoryResult<Self> {
        let name = label(name);
        if name.is_empty() {
            return Err(DirectoryError::EmptyName);
        }
        Ok(Self {
            name,
            email: normalize_email(email)?,
            github_login: normalize_github_login(github_login)?,
        })
    }
}

impl Directory {
    pub fn peers(&self, owner: i64) -> DirectoryResult<Vec<PeerRow>> {
        Ok(peers::of_owner(self.db().conn(), owner)?)
    }

    pub fn add_peer(&self, owner: i64, fields: &PeerFields) -> DirectoryResult<PeerRow> {
        let checked = Checked::of(&fields.name, &fields.email, fields.github_login.as_deref())?;
        let id = random_hex(PEER_ID_BYTES)?;
        self.db().in_transaction(|tx| {
            if peers::by_email(tx, owner, &checked.email)?.is_some() {
                return Err(DirectoryError::PeerEmailTaken);
            }
            peers::insert(
                tx,
                &NewPeer {
                    id: &id,
                    owner,
                    name: &checked.name,
                    email: &checked.email,
                    github_login: checked.github_login.as_deref(),
                },
            )?;
            stored_peer(tx, owner, &id)
        })
    }

    pub fn edit_peer(&self, owner: i64, id: &str, edit: &PeerEdit) -> DirectoryResult<PeerRow> {
        self.db().in_transaction(|tx| {
            let current = peers::get(tx, owner, id)?
                .ok_or_else(|| DirectoryError::UnknownPeer(id.to_owned()))?;
            let checked = Checked::of(
                edit.name.as_deref().unwrap_or(&current.name),
                edit.email.as_deref().unwrap_or(&current.email),
                match &edit.github_login {
                    Some(login) => login.as_deref(),
                    None => current.github_login.as_deref(),
                },
            )?;
            let clash = peers::by_email(tx, owner, &checked.email)?;
            if clash.is_some_and(|other| other.id != id) {
                return Err(DirectoryError::PeerEmailTaken);
            }
            peers::update(
                tx,
                owner,
                id,
                &checked.name,
                &checked.email,
                checked.github_login.as_deref(),
            )?;
            stored_peer(tx, owner, id)
        })
    }

    pub fn remove_peer(&self, owner: i64, id: &str) -> DirectoryResult<()> {
        if peers::delete(self.db().conn(), owner, id)? {
            Ok(())
        } else {
            Err(DirectoryError::UnknownPeer(id.to_owned()))
        }
    }

    // Merges device-kept peers by email: a new email is added, a known one only fills its
    // empty GitHub username. All or nothing; the owner's whole list after.
    pub fn import_peers(&self, owner: i64, given: &[PeerFields]) -> DirectoryResult<Vec<PeerRow>> {
        if given.len() > MAX_IMPORT {
            return Err(DirectoryError::TooManyPeers(MAX_IMPORT));
        }
        let checked = given
            .iter()
            .map(|peer| Checked::of(&peer.name, &peer.email, peer.github_login.as_deref()))
            .collect::<DirectoryResult<Vec<_>>>()?;
        let ids = (0..checked.len())
            .map(|_| random_hex(PEER_ID_BYTES))
            .collect::<Result<Vec<_>, _>>()?;
        self.db().in_transaction(|tx| {
            for (peer, id) in checked.iter().zip(&ids) {
                match peers::by_email(tx, owner, &peer.email)? {
                    Some(known) => {
                        if known.github_login.is_none() && peer.github_login.is_some() {
                            peers::update(
                                tx,
                                owner,
                                &known.id,
                                &known.name,
                                &known.email,
                                peer.github_login.as_deref(),
                            )?;
                        }
                    }
                    None => peers::insert(
                        tx,
                        &NewPeer {
                            id,
                            owner,
                            name: &peer.name,
                            email: &peer.email,
                            github_login: peer.github_login.as_deref(),
                        },
                    )?,
                }
            }
            Ok(peers::of_owner(tx, owner)?)
        })
    }
}

fn stored_peer(tx: &rusqlite::Transaction, owner: i64, id: &str) -> DirectoryResult<PeerRow> {
    peers::get(tx, owner, id)?.ok_or_else(|| DirectoryError::UnknownPeer(id.to_owned()))
}

// A GitHub username as kept: trimmed, without a leading `@`; blank means none.
fn normalize_github_login(login: Option<&str>) -> DirectoryResult<Option<String>> {
    let Some(login) = login.map(|login| login.trim().trim_start_matches('@')) else {
        return Ok(None);
    };
    if login.is_empty() {
        return Ok(None);
    }
    let valid = login.len() <= MAX_GITHUB_LOGIN_CHARS
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !login.starts_with('-')
        && !login.ends_with('-');
    if valid {
        Ok(Some(login.to_owned()))
    } else {
        Err(DirectoryError::InvalidGitHubLogin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_logins_are_trimmed_and_checked() {
        assert_eq!(
            normalize_github_login(Some(" @octo-cat ")).unwrap(),
            Some("octo-cat".to_owned()),
        );
        assert_eq!(normalize_github_login(Some("  ")).unwrap(), None);
        assert_eq!(normalize_github_login(None).unwrap(), None);
        assert_eq!(
            normalize_github_login(Some(&"a".repeat(39))).unwrap(),
            Some("a".repeat(39)),
        );
        for bad in ["-octo", "octo-", "oc to", "octo/cat", &"a".repeat(40)] {
            assert!(
                matches!(
                    normalize_github_login(Some(bad)),
                    Err(DirectoryError::InvalidGitHubLogin)
                ),
                "{bad}"
            );
        }
    }
}
