// Where each personal vault is pushed for off-site backup.

use crate::db::{backup_remotes, users};
use crate::domain::directory::{Directory, DirectoryError, DirectoryResult};

impl Directory {
    // Sets where `vault_id` is pushed after each commit (docs/02 §5, Off-Site Backup).
    pub fn set_backup_remote(&self, vault_id: &str, url: &str) -> DirectoryResult<()> {
        let url = url.trim();
        if !is_ssh_remote(url) {
            return Err(DirectoryError::InvalidRemote);
        }
        let db = self.db();
        if users::by_vault(db.conn(), vault_id)?.is_none() {
            return Err(DirectoryError::UnknownVault(vault_id.to_owned()));
        }
        backup_remotes::set(db.conn(), vault_id, url)?;
        Ok(())
    }

    pub fn backup_remote(&self, vault_id: &str) -> DirectoryResult<Option<String>> {
        Ok(backup_remotes::get(self.db().conn(), vault_id)?)
    }
}

// `ssh://host/path` or scp-like `user@host:path`. Never starting with `-`, so Git can't read
// it as an option.
fn is_ssh_remote(url: &str) -> bool {
    if url.starts_with('-')
        || url
            .chars()
            .any(|char| char.is_whitespace() || char.is_control())
    {
        return false;
    }
    if let Some(rest) = url.strip_prefix("ssh://") {
        return rest
            .split_once('/')
            .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty());
    }
    match url.split_once(':') {
        Some((user_host, path)) => {
            user_host
                .split_once('@')
                .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
                && !path.is_empty()
                && !path.starts_with("//")
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_remotes_must_be_ssh_urls() {
        for good in [
            "git@github.com:me/notes.git",
            "ssh://git@example.com/me/notes.git",
            "ssh://example.com:2222/notes.git",
        ] {
            assert!(is_ssh_remote(good), "{good}");
        }
        for bad in [
            "",
            "https://github.com/me/notes.git",
            "/srv/notes.git",
            "file:///srv/notes.git",
            "-oProxyCommand=evil",
            "git@github.com:",
            "@github.com:me/notes.git",
            "ssh://",
            "ssh://host",
            "git@host:me/notes.git extra",
        ] {
            assert!(!is_ssh_remote(bad), "{bad}");
        }
    }
}
