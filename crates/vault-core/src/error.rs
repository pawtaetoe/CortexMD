use std::io;
use std::path::Path;

use thiserror::Error;

use crate::notes::policy::WritePolicy;
use crate::notes::rewrite::LinkCheck;
use crate::store::atomic_fs::{InUse, ReadOnlyFile};
use crate::store::hash::RevHash;

// One error type for every transport (MCP, sync, the app); see docs/02 §1.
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
    // A review quote that matched no passage, or more than one (docs/02 §3, kb_review_note).
    // Only agents see it, so it names the page's path.
    #[error(
        "the quote “{quote}” matched {matches} places in {path} outside existing review marks and code; quote one passage on one line exactly, with 3–5 words of context if it repeats"
    )]
    AmbiguousQuote {
        path: String,
        quote: String,
        matches: usize,
    },
    // A sync push that could not merge; the server keeps `current` (docs/02 §4).
    #[error("This page changed on the server in a way that can’t be merged with your version.")]
    Conflict { path: String, current: RevHash },
    // A manifest asked for changes older than the server keeps, or from another epoch.
    #[error(
        "the server no longer has every change since this device last synced; sync everything again"
    )]
    ResyncRequired,
    #[error("file is {size} bytes, over the {limit}-byte attachment limit")]
    TooLarge { size: usize, limit: usize },
    // A guest's text of a page (`Projection::check_size`).
    #[error("this page is too large for a guest to save; its owner can")]
    PageTooLarge,
    #[error("this page took too long to check for a guest to save; its owner can")]
    PageTooSlow,
    // The check of a guest's links failed by a fault of its own.
    #[error("the links of a guest's text could not be checked")]
    LinksUncheckable,
    #[error("{0} isn't a PNG, JPEG, GIF, WebP or SVG image, so it can't be a cover")]
    NotAnImage(String),
    #[error(
        "this property can't be changed here because of how the frontmatter is written; edit it in the Markdown file"
    )]
    FrontmatterInvalid,
    #[error("This page wasn’t saved because its details {problem}. Fix them and try again.")]
    FrontmatterRejected { path: String, problem: String },
    #[error("That's CortexMD's own data folder. Choose the notes folder that holds it.")]
    InAppFolder,
    #[error("That folder is inside the notes folder “{0}”. Choose “{0}” to open it.")]
    InsideVault(String),
    #[error("That folder holds the notes folder “{0}”. Choose that folder, or one beside it.")]
    HoldsVault(String),
    #[error(
        "These notes were made by a newer version of CortexMD, so they're open read-only. Update CortexMD to make changes."
    )]
    ReadOnly,
    #[error(
        "CortexMD can't read the format file of these notes, .cortex/vault.json. Restore it from a backup or sync copy, then try again."
    )]
    FormatUnreadable,
    // Retryable: another app (Word, a sync client) held the file through the retries.
    #[error("“{0}” is open in another app. Close it there, then try again.")]
    FileInUse(String),
    // A Windows read-only file, which no retry can replace or delete.
    #[error("“{0}” is read-only. Turn off Read-only in its Properties, then try again.")]
    ReadOnlyFile(String),
    // A Notion export that can't be imported, worded for the user (docs/03 §6).
    #[error("{0}")]
    ImportRefused(String),
    // A guest's text to be checked away from the vault, then stored by the same call again
    // (`Vault::links_passed`). No guest sees it.
    #[error("the links of a guest's text are not checked yet")]
    LinksUnchecked(Box<LinkCheck>),
    #[error("storage error: {0}")]
    Io(io::Error),
    #[error("state database error: {0}")]
    Db(#[from] rusqlite::Error),
}

// Declares `ErrorCode` with its wire strings and `ALL`, from one list.
macro_rules! error_codes {
    ($($variant:ident => $code:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ErrorCode {
            $($variant,)*
        }

        impl ErrorCode {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)*
                }
            }
        }
    };
}

// Every code a transport sends (docs/02 §1); clients key their messages on these.
// The desktop-only codes come last: they have no `VaultError`, as only app-core meets them.
error_codes! {
    NotFound => "NOT_FOUND",
    PathInvalid => "PATH_INVALID",
    AlreadyExists => "ALREADY_EXISTS",
    PolicyDenied => "POLICY_DENIED",
    StaleRev => "STALE_REV",
    AmbiguousQuote => "AMBIGUOUS_QUOTE",
    Conflict => "CONFLICT",
    ResyncRequired => "RESYNC_REQUIRED",
    TooLarge => "TOO_LARGE",
    NotAnImage => "NOT_AN_IMAGE",
    FrontmatterInvalid => "FRONTMATTER_INVALID",
    InAppFolder => "IN_APP_FOLDER",
    InVault => "IN_VAULT",
    HoldsVault => "HOLDS_VAULT",
    ReadOnly => "READ_ONLY",
    FormatUnreadable => "FORMAT_UNREADABLE",
    FileInUse => "FILE_IN_USE",
    NotWritable => "NOT_WRITABLE",
    // An agent's GitHub write outside the endpoint's allowlist (docs/04 §4); no `VaultError`.
    RepoNotAllowed => "REPO_NOT_ALLOWED",
    Internal => "INTERNAL",
    NoVault => "NO_VAULT",
    NotText => "NOT_TEXT",
    TooBroad => "TOO_BROAD",
    Busy => "BUSY",
    NotReadable => "NOT_READABLE",
    ServerOffline => "SERVER_OFFLINE",
    // Asked of a Local page what only the server keeps, such as its activity.
    NotSynced => "NOT_SYNCED",
}

impl serde::Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

// A sync client reads codes back from error bodies; one it doesn't know is `INTERNAL`.
impl<'de> serde::Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        Ok(Self::ALL
            .iter()
            .copied()
            .find(|known| known.as_str() == code)
            .unwrap_or(Self::Internal))
    }
}

impl VaultError {
    // The error naming `path` wherever it names a file, so a guest never reads the owner's
    // paths (docs/06 §10). Errors naming no file stay as they are.
    pub fn naming(self, path: &str) -> Self {
        let path = path.to_owned();
        match self {
            Self::NotFound(_) => Self::NotFound(path),
            Self::PathInvalid { reason, .. } => Self::PathInvalid { path, reason },
            Self::AlreadyExists(_) => Self::AlreadyExists(path),
            Self::PolicyDenied { policy, .. } => Self::PolicyDenied { path, policy },
            Self::StaleRev { current, .. } => Self::StaleRev { path, current },
            Self::AmbiguousQuote { quote, matches, .. } => Self::AmbiguousQuote {
                path,
                quote,
                matches,
            },
            Self::Conflict { current, .. } => Self::Conflict { path, current },
            Self::NotAnImage(_) => Self::NotAnImage(path),
            Self::FrontmatterRejected { problem, .. } => {
                Self::FrontmatterRejected { path, problem }
            }
            Self::FileInUse(_) => Self::FileInUse(path),
            Self::ReadOnlyFile(_) => Self::ReadOnlyFile(path),
            Self::InsideVault(_) | Self::HoldsVault(_) | Self::ImportRefused(_) => {
                Self::NotFound(path)
            }
            error => error,
        }
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::PathInvalid { .. } | Self::ImportRefused(_) => ErrorCode::PathInvalid,
            Self::AlreadyExists(_) => ErrorCode::AlreadyExists,
            Self::PolicyDenied { .. } => ErrorCode::PolicyDenied,
            Self::StaleRev { .. } => ErrorCode::StaleRev,
            Self::AmbiguousQuote { .. } => ErrorCode::AmbiguousQuote,
            Self::Conflict { .. } => ErrorCode::Conflict,
            Self::ResyncRequired => ErrorCode::ResyncRequired,
            Self::TooLarge { .. } | Self::PageTooLarge | Self::PageTooSlow => ErrorCode::TooLarge,
            Self::NotAnImage(_) => ErrorCode::NotAnImage,
            Self::FrontmatterInvalid | Self::FrontmatterRejected { .. } => {
                ErrorCode::FrontmatterInvalid
            }
            Self::InAppFolder => ErrorCode::InAppFolder,
            Self::InsideVault(_) => ErrorCode::InVault,
            Self::HoldsVault(_) => ErrorCode::HoldsVault,
            Self::ReadOnly => ErrorCode::ReadOnly,
            Self::FormatUnreadable => ErrorCode::FormatUnreadable,
            Self::FileInUse(_) => ErrorCode::FileInUse,
            Self::ReadOnlyFile(_) => ErrorCode::NotWritable,
            Self::LinksUnchecked(_) | Self::LinksUncheckable | Self::Io(_) | Self::Db(_) => {
                ErrorCode::Internal
            }
        }
    }
}

// A file still held after `atomic_fs` retried becomes `FileInUse`, and a read-only one
// `ReadOnlyFile`, each named for the user.
impl From<io::Error> for VaultError {
    fn from(error: io::Error) -> Self {
        let Some(inner) = error.get_ref() else {
            return Self::Io(error);
        };
        if let Some(InUse(path)) = inner.downcast_ref() {
            return Self::FileInUse(file_name(path));
        }
        if let Some(ReadOnlyFile(path)) = inner.downcast_ref() {
            return Self::ReadOnlyFile(file_name(path));
        }
        Self::Io(error)
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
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
        assert_eq!(error.code(), ErrorCode::FileInUse);
        assert_eq!(
            error.to_string(),
            "“Plan.md” is open in another app. Close it there, then try again."
        );
    }

    #[test]
    fn a_read_only_file_is_not_writable_named_by_its_file_name() {
        let read_only = io::Error::new(
            io::ErrorKind::PermissionDenied,
            ReadOnlyFile(PathBuf::from("vault/notes/Plan.md")),
        );
        let error = VaultError::from(read_only);
        assert!(matches!(&error, VaultError::ReadOnlyFile(name) if name == "Plan.md"));
        assert_eq!(error.code(), ErrorCode::NotWritable);
        assert_eq!(
            error.to_string(),
            "“Plan.md” is read-only. Turn off Read-only in its Properties, then try again."
        );
        let denied = VaultError::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(matches!(denied, VaultError::Io(_)));
    }

    // The app shows these as they are, and calls a vault a notes folder.
    #[test]
    fn folder_refusals_never_say_vault() {
        for error in [
            VaultError::InAppFolder,
            VaultError::InsideVault("Work".to_owned()),
            VaultError::HoldsVault("Work".to_owned()),
            VaultError::ReadOnly,
            VaultError::FormatUnreadable,
        ] {
            let words = error.to_string().replace(".cortex/vault.json", "");
            assert!(!words.to_lowercase().contains("vault"), "{words}");
        }
    }

    #[test]
    fn other_io_errors_stay_storage_errors() {
        let busy = VaultError::from(io::Error::from(io::ErrorKind::ResourceBusy));
        assert!(matches!(busy, VaultError::Io(_)));
        assert_eq!(busy.code(), ErrorCode::Internal);
    }

    #[test]
    fn codes_serialize_as_their_wire_strings() {
        let json = serde_json::to_string(&[ErrorCode::InVault, ErrorCode::StaleRev]).unwrap();
        assert_eq!(json, r#"["IN_VAULT","STALE_REV"]"#);
    }
}
