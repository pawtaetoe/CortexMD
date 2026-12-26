// One error body for every route, `{code, message?}`, with `vault-core`'s codes mapped to
// HTTP statuses per docs/02 §1 (Versioning & Errors). Auth failures and rate limits carry
// no body, so they say nothing about why.

use std::time::Duration;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use vault_core::{ErrorCode, VaultError};

use crate::domain::accounts::AccountError;
use crate::domain::directory::DirectoryError;
use crate::domain::git::GitError;

#[derive(Debug)]
pub enum ApiError {
    // A code with words for people, or none.
    Code(ErrorCode, Option<String>),
    Vault(VaultError),
    // Missing, unknown, revoked or wrong-kind token, a used invite or reset code, or a
    // wrong sign-in.
    Unauthorized,
    RateLimited(Duration),
    // Logged in full; the client sees only `INTERNAL`.
    Internal(String),
}

impl ApiError {
    pub fn not_found(what: &str) -> Self {
        Self::Code(ErrorCode::NotFound, Some(format!("{what} does not exist")))
    }

    // `POLICY_DENIED` with words for people.
    pub fn denied(message: &str) -> Self {
        Self::Code(ErrorCode::PolicyDenied, Some(message.to_owned()))
    }
}

// The HTTP status for each code. Desktop-only and MCP-only codes never reach the server's
// routes, so they are server faults here.
pub fn status_for(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::PathInvalid => StatusCode::BAD_REQUEST,
        ErrorCode::AlreadyExists
        | ErrorCode::StaleRev
        | ErrorCode::ReadOnly
        | ErrorCode::Conflict => StatusCode::CONFLICT,
        ErrorCode::ResyncRequired => StatusCode::GONE,
        ErrorCode::PolicyDenied => StatusCode::FORBIDDEN,
        ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::NotAnImage => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ErrorCode::FrontmatterInvalid | ErrorCode::AmbiguousQuote => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        ErrorCode::FileInUse => StatusCode::LOCKED,
        ErrorCode::FormatUnreadable
        | ErrorCode::Internal
        | ErrorCode::InAppFolder
        | ErrorCode::InVault
        | ErrorCode::HoldsVault
        | ErrorCode::NotWritable
        | ErrorCode::NoVault
        | ErrorCode::NotText
        | ErrorCode::TooBroad
        | ErrorCode::Busy
        | ErrorCode::NotReadable
        | ErrorCode::ServerOffline
        | ErrorCode::NotSynced
        | ErrorCode::RepoNotAllowed => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[derive(Serialize)]
struct Body {
    code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    // The server's hash on `CONFLICT` and `STALE_REV`.
    #[serde(skip_serializing_if = "Option::is_none")]
    current_hash: Option<String>,
}

fn body(code: ErrorCode, message: Option<String>) -> Response {
    with_hash(code, message, None)
}

fn with_hash(code: ErrorCode, message: Option<String>, current_hash: Option<String>) -> Response {
    let body = Body {
        code,
        message,
        current_hash,
    };
    (status_for(code), Json(body)).into_response()
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Code(code, message) => body(code, message),
            Self::Vault(error) => match (error.code(), &error) {
                (ErrorCode::Internal, _) => Self::Internal(error.to_string()).into_response(),
                (
                    code,
                    VaultError::Conflict { current, .. } | VaultError::StaleRev { current, .. },
                ) => with_hash(
                    code,
                    Some(error.to_string()),
                    Some(current.as_str().to_owned()),
                ),
                (code, _) => body(code, Some(error.to_string())),
            },
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))],
            )
                .into_response(),
            Self::RateLimited(wait) => (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, wait.as_secs().max(1).to_string())],
            )
                .into_response(),
            Self::Internal(error) => {
                tracing::error!(%error, "Request failed");
                body(ErrorCode::Internal, None)
            }
        }
    }
}

impl From<VaultError> for ApiError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

impl From<GitError> for ApiError {
    fn from(error: GitError) -> Self {
        Self::Internal(error.to_string())
    }
}

// Directory errors a person can act on get their own words; the rest are server faults.
impl From<DirectoryError> for ApiError {
    fn from(error: DirectoryError) -> Self {
        let exists = |message: &str| Self::Code(ErrorCode::AlreadyExists, Some(message.into()));
        match error {
            DirectoryError::InvalidCode
            | DirectoryError::WrongPassword
            | DirectoryError::SignedOut => Self::Unauthorized,
            DirectoryError::AlreadyInitialized => {
                exists("This server already has an admin. Sign in instead.")
            }
            DirectoryError::DeviceNameTaken => exists(&error.to_string()),
            DirectoryError::EmailTaken => {
                exists("Someone on this server already has that email address.")
            }
            DirectoryError::UserNameTaken => exists("Too many people are named like this one."),
            DirectoryError::PeerEmailTaken => exists("A peer already has that email address."),
            DirectoryError::InvalidEmail => Self::denied("That email address doesn't look right."),
            DirectoryError::EmptyName => Self::denied("Enter a name."),
            DirectoryError::InvalidDisplayName => Self::denied(
                "A name is at most 64 characters, without line breaks or control characters.",
            ),
            DirectoryError::InvalidGitHubLogin => Self::denied(
                "A GitHub username is up to 39 letters, digits and dashes, not starting or ending with a dash.",
            ),
            DirectoryError::TooManyPeers(max) => {
                Self::denied(&format!("At most {max} peers can be uploaded at once."))
            }
            DirectoryError::RemovingAdmin => Self::denied("The admin can't be removed."),
            DirectoryError::UnknownUser(_) => Self::not_found("person"),
            DirectoryError::UnknownDevice(_) => Self::not_found("device"),
            DirectoryError::UnknownToken(_) => Self::not_found("agent token"),
            DirectoryError::UnknownPeer(_) => Self::not_found("peer"),
            DirectoryError::UnknownSpace(_) => Self::not_found("space"),
            DirectoryError::UnknownMember(_) => Self::not_found("member"),
            DirectoryError::NotSpaceOwner => Self::denied("Only this space's owner can do that."),
            DirectoryError::GuestCreatingSpace => Self::denied("Guests can't create spaces."),
            DirectoryError::GuestOwner => Self::denied("A guest can't own a space."),
            DirectoryError::ArchivedSpace => {
                Self::denied("This space is archived, so it's read-only.")
            }
            DirectoryError::InvalidRepo => Self::Code(
                ErrorCode::PathInvalid,
                Some("That isn't a repository. Write it as owner/name.".to_owned()),
            ),
            DirectoryError::TooManyRepos(max) => {
                Self::denied(&format!("A space links at most {max} repositories."))
            }
            DirectoryError::SpaceSlugTaken => exists("Too many spaces are named like this one."),
            DirectoryError::AlreadyMember(_) => exists("They're already a member of this space."),
            DirectoryError::OwnerRole => {
                Self::denied("The owner's role changes only by transferring ownership.")
            }
            DirectoryError::InvalidRole => Self::denied("A member's role is editor or viewer."),
            DirectoryError::InvalidAgentAccess => {
                Self::denied("Agent access is read_write, read_only or none.")
            }
            DirectoryError::NoMemberGiven => {
                Self::denied("Choose a person or enter an email address.")
            }
            DirectoryError::InvalidLevel => {
                Self::denied("A share's level is view, comment or edit.")
            }
            DirectoryError::GuestSharing => Self::denied("Guests can't share pages."),
            DirectoryError::SharingWithOwner => Self::denied("This page is already yours."),
            DirectoryError::PageIdTaken => Self::Code(
                ErrorCode::Conflict,
                Some("Another page already uses this page's id.".to_owned()),
            ),
            DirectoryError::UnknownShare(_) => Self::not_found("share"),
            DirectoryError::UnknownLink(_) => Self::not_found("link"),
            DirectoryError::InvalidLinkLevel => {
                Self::denied("A link's level is read, comment or write.")
            }
            DirectoryError::InvalidLinkScope => {
                Self::denied("A link is for anyone or invited people only.")
            }
            DirectoryError::InvalidLinkName => Self::Code(
                ErrorCode::PathInvalid,
                Some("A link name is lowercase letters, digits and inner hyphens.".to_owned()),
            ),
            DirectoryError::NameNeedsSecret => Self::denied(
                "A name alone can be guessed. Set a password or make the link for invited people only.",
            ),
            DirectoryError::WeakLinkPassword => Self::denied(
                "A named link's password needs 10 or more characters and must be hard to guess.",
            ),
            DirectoryError::LinkNameTaken => exists("That link name is taken."),
            DirectoryError::Vault(error) => Self::Vault(error),
            other => Self::Internal(other.to_string()),
        }
    }
}

// A weak password is refused in words; a full queue of checks is a short wait.
impl From<AccountError> for ApiError {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Weak(rule) => Self::denied(&rule.to_string()),
            AccountError::Busy => Self::RateLimited(Duration::from_secs(1)),
            AccountError::Failed(error) => Self::Internal(error),
            AccountError::Directory(error) => error.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_the_documented_statuses() {
        let expected = [
            (ErrorCode::NotFound, 404),
            (ErrorCode::PathInvalid, 400),
            (ErrorCode::AlreadyExists, 409),
            (ErrorCode::PolicyDenied, 403),
            (ErrorCode::StaleRev, 409),
            (ErrorCode::TooLarge, 413),
            (ErrorCode::NotAnImage, 415),
            (ErrorCode::FrontmatterInvalid, 422),
            (ErrorCode::AmbiguousQuote, 422),
            (ErrorCode::ReadOnly, 409),
            (ErrorCode::FormatUnreadable, 500),
            (ErrorCode::FileInUse, 423),
            (ErrorCode::Internal, 500),
            (ErrorCode::Conflict, 409),
            (ErrorCode::ResyncRequired, 410),
        ];
        for (code, status) in expected {
            assert_eq!(status_for(code).as_u16(), status, "{code:?}");
        }
    }

    #[tokio::test]
    async fn internal_errors_never_show_the_raw_error() {
        let error = VaultError::Io(std::io::Error::other("disk at /data/secret failed"));
        let response = ApiError::from(error).into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&bytes[..], br#"{"code":"INTERNAL"}"#);
    }
}
