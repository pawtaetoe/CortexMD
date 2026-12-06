use std::io;

use thiserror::Error;

use crate::atomic_fs::InUse;
use crate::hash::RevHash;
use crate::policy::WritePolicy;

// One error type for every transport (MCP, sync, Tauri); see docs/02 §1.
#[derive(Debug, Error)]
pub enum VaultError {
    #[error("{0} does not exist")]
    NotFound(String),
    #[error("invalid path {path:?}: {reason}")]
    PathInvalid { path: String, reason: &'static str },
    #[error("{0} already exists")]
    AlreadyExists(String),
    #[error("{path} is {policy}, which does not allow this change")]
    PolicyDenied { path: String, policy: WritePolicy },
    #[error("{path} changed since it was read; re-read it and retry")]
    StaleRev { path: String, current: RevHash },
    #[error("file is {size} bytes, over the {limit}-byte attachment limit")]
    TooLarge { size: usize, limit: usize },
    #[error("{0} isn't a PNG, JPEG, GIF, WebP or SVG image, so it can't be a cover")]
    NotAnImage(String),
    #[error(
        "this property can't be changed here because of how the frontmatter is written; edit it in the Markdown file"
    )]
    FrontmatterInvalid,
    #[error("{path} wasn't saved because its frontmatter {problem}. Fix it and try again.")]
    FrontmatterRejected { path: String, problem: String },
    #[error("That's CortexMD's own data folder. Choose the vault folder that holds it.")]
    InAppFolder,
    #[error("That folder is inside the vault “{0}”. Choose “{0}” to open it.")]
    InsideVault(String),
    #[error("That folder holds the vault “{0}”. Choose that folder, or one beside it.")]
    HoldsVault(String),
    #[error(
        "This vault was made by a newer version of CortexMD, so it's open read-only. Update CortexMD to make changes."
    )]
    ReadOnly,
    #[error(
        "CortexMD can't read this vault's format file, .cortex/vault.json. Restore it from a backup or sync copy, then try again."
    )]
    FormatUnreadable,
    // Retryable: another app (Word, a sync client) held the file through the retries.
    #[error("“{0}” is open in another app. Close it there, then try again.")]
    FileInUse(String),
    #[error("storage error: {0}")]
    Io(io::Error),
    #[error("state database error: {0}")]
    Db(#[from] rusqlite::Error),
}

impl VaultError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "NOT_FOUND",
            Self::PathInvalid { .. } => "PATH_INVALID",
            Self::AlreadyExists(_) => "ALREADY_EXISTS",
            Self::PolicyDenied { .. } => "POLICY_DENIED",
            Self::StaleRev { .. } => "STALE_REV",
            Self::TooLarge { .. } => "TOO_LARGE",
            Self::NotAnImage(_) => "NOT_AN_IMAGE",
            Self::FrontmatterInvalid | Self::FrontmatterRejected { .. } => "FRONTMATTER_INVALID",
            Self::InAppFolder => "IN_APP_FOLDER",
            Self::InsideVault(_) => "IN_VAULT",
            Self::HoldsVault(_) => "HOLDS_VAULT",
            Self::ReadOnly => "READ_ONLY",
            Self::FormatUnreadable => "FORMAT_UNREADABLE",
            Self::FileInUse(_) => "FILE_IN_USE",
            Self::Io(_) | Self::Db(_) => "INTERNAL",
        }
    }
}

// A file still held after `atomic_fs` retried becomes `FileInUse`, named for the user.
impl From<io::Error> for VaultError {
    fn from(error: io::Error) -> Self {
        let held = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<InUse>());
        match held {
            Some(InUse(path)) => Self::FileInUse(
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
            ),
            None => Self::Io(error),
        }
    }
}

pub type Result<T> = std::result::Result<T, VaultError>;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_held_file_becomes_file_in_use_named_by_its_file_name() {
        let held = io::Error::new(
            io::ErrorKind::ResourceBusy,
            InUse(PathBuf::from("vault/notes/Plan.md")),
        );
        let error = VaultError::from(held);
        assert!(matches!(&error, VaultError::FileInUse(name) if name == "Plan.md"));
        assert_eq!(error.code(), "FILE_IN_USE");
        assert_eq!(
            error.to_string(),
            "“Plan.md” is open in another app. Close it there, then try again."
        );
    }

    #[test]
    fn other_io_errors_stay_storage_errors() {
        let busy = VaultError::from(io::Error::from(io::ErrorKind::ResourceBusy));
        assert!(matches!(busy, VaultError::Io(_)));
        assert_eq!(busy.code(), "INTERNAL");
    }
}
