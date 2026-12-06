use std::io;

use thiserror::Error;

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
    #[error("storage error: {0}")]
    Io(#[from] io::Error),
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
            Self::Io(_) | Self::Db(_) => "INTERNAL",
        }
    }
}

pub type Result<T> = std::result::Result<T, VaultError>;
