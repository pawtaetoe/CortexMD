use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;
use serde_json::{Map, Value, json};
use vault_core::{ErrorCode, VaultError};

use crate::host::Side;

// Why a tool call failed; each becomes `{code, message, ...details}` with `isError`.
#[derive(Debug)]
pub(crate) enum ToolError {
    Vault(VaultError),
    // An argument no vault call could take; the message says which.
    Invalid(String),
    Unavailable,
}

impl From<VaultError> for ToolError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

impl ToolError {
    // The error as an agent on `side` reads it: the paths it names carry the side's prefix.
    pub(crate) fn on_side(self, side: Side) -> Self {
        match self {
            Self::Vault(VaultError::StaleRev { path, current }) => {
                Self::Vault(VaultError::StaleRev {
                    path: side.name(&path),
                    current,
                })
            }
            Self::Vault(VaultError::PolicyDenied { path, policy }) => {
                Self::Vault(VaultError::PolicyDenied {
                    path: side.name(&path),
                    policy,
                })
            }
            Self::Vault(VaultError::AmbiguousQuote {
                path,
                quote,
                matches,
            }) => Self::Vault(VaultError::AmbiguousQuote {
                path: side.name(&path),
                quote,
                matches,
            }),
            other => other,
        }
    }
}

pub(crate) type ToolResult<T> = Result<T, ToolError>;

// A result as compact JSON text, which agents read for the fewest tokens.
pub(crate) fn json<T: Serialize>(result: ToolResult<T>) -> CallToolResult {
    let value = result.and_then(|value| {
        serde_json::to_string(&value)
            .map_err(|error| ToolError::Vault(VaultError::Io(error.into())))
    });
    text(value)
}

pub(crate) fn text(result: ToolResult<String>) -> CallToolResult {
    match result {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(error) => {
            CallToolResult::error(vec![ContentBlock::text(error_body(&error).to_string())])
        }
    }
}

// The error contract of docs/02 §1: every code is an `ErrorCode`.
fn error_body(error: &ToolError) -> Value {
    let (code, message, details) = match error {
        ToolError::Vault(error) => {
            let code = error.code();
            let message = match code {
                // The raw error is logged, never shown.
                ErrorCode::Internal => {
                    tracing::error!(%error, "vault storage failure during a tool call");
                    "The vault could not be read or written; the server log has the cause."
                        .to_owned()
                }
                _ => error.to_string(),
            };
            (code, message, details(error))
        }
        ToolError::Invalid(message) => (ErrorCode::PathInvalid, message.clone(), Map::new()),
        ToolError::Unavailable => (
            ErrorCode::NoVault,
            "No vault is open to act on.".to_owned(),
            Map::new(),
        ),
    };
    let mut body = json!({ "code": code, "message": message });
    if let Some(object) = body.as_object_mut() {
        object.extend(details);
    }
    body
}

// What an agent branches on besides the code: the current rev to retry with, who blocked,
// and which review quote to lengthen.
fn details(error: &VaultError) -> Map<String, Value> {
    let mut details = Map::new();
    match error {
        VaultError::StaleRev { path, current } => {
            details.insert("path".to_owned(), json!(path));
            details.insert("current_rev_hash".to_owned(), json!(current.as_str()));
        }
        VaultError::PolicyDenied { path, policy } => {
            details.insert("path".to_owned(), json!(path));
            details.insert("write_policy".to_owned(), json!(policy.as_str()));
        }
        VaultError::AmbiguousQuote { quote, matches, .. } => {
            details.insert("quote".to_owned(), json!(quote));
            details.insert("matches".to_owned(), json!(matches));
        }
        _ => {}
    }
    details
}

#[cfg(test)]
mod tests {
    use vault_core::{RevHash, WritePolicy};

    use super::*;

    fn body(error: ToolError) -> Value {
        error_body(&error)
    }

    #[test]
    fn stale_rev_carries_the_current_rev_and_policy_denied_the_policy() {
        let current = RevHash::of(b"now");
        let stale = body(ToolError::Vault(VaultError::StaleRev {
            path: "a.md".to_owned(),
            current: current.clone(),
        }));
        assert_eq!(stale["code"], "STALE_REV");
        assert_eq!(stale["current_rev_hash"], current.as_str());
        assert_eq!(stale["path"], "a.md");

        let denied = body(ToolError::Vault(VaultError::PolicyDenied {
            path: "a.md".to_owned(),
            policy: WritePolicy::ReviewOnly,
        }));
        assert_eq!(denied["code"], "POLICY_DENIED");
        assert_eq!(denied["write_policy"], "review_only");
    }

    #[test]
    fn storage_failures_hide_the_raw_error() {
        let raw = std::io::Error::other("disk at /secret/path failed");
        let internal = body(ToolError::Vault(VaultError::Io(raw)));
        assert_eq!(internal["code"], "INTERNAL");
        assert!(!internal["message"].as_str().unwrap().contains("/secret"));
        assert_eq!(body(ToolError::Unavailable)["code"], "NO_VAULT");
        assert_eq!(
            body(ToolError::Invalid("bad".to_owned()))["code"],
            "PATH_INVALID"
        );
    }

    #[test]
    fn errors_are_flagged_as_errors() {
        let result = text(Err(ToolError::Unavailable));
        assert_eq!(result.is_error, Some(true));
        assert_eq!(text(Ok("ok".to_owned())).is_error, Some(false));
    }
}
