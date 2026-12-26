// How an admin call failed, worded for the person managing the repository (docs/04 §5, Scope
// Errors).

use serde_json::Value;
use vault_core::RepoName;

use crate::api::ApiResponse;
use crate::error::ApiError;

// Scopes a classic token's scope also grants, as GitHub documents them.
const IMPLIED: &[(&str, &[&str])] = &[
    (
        "repo",
        &[
            "repo:status",
            "repo_deployment",
            "public_repo",
            "repo:invite",
            "security_events",
        ],
    ),
    ("admin:repo_hook", &["write:repo_hook", "read:repo_hook"]),
    ("write:repo_hook", &["read:repo_hook"]),
    ("admin:org", &["write:org", "read:org"]),
    ("write:org", &["read:org"]),
];

// 403 messages that mean the token may not act on the repository at all.
const NO_ACCESS_HINTS: &[&str] = &[
    "admin rights",
    "not accessible",
    "permission",
    "forbidden",
    "not found",
];

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdminError {
    // Offline, or GitHub failed (5xx).
    #[error("GitHub can't be reached. Nothing was changed.")]
    Unreachable,
    // Unix seconds when requests may start again.
    #[error("GitHub's rate limit was reached. Try again in a few minutes.")]
    RateLimited { until: i64 },
    #[error("GitHub refused the admin token. Replace it in Settings → GitHub.")]
    BadToken,
    // A missing scope or no admin access (403/404), worded plainly.
    #[error("{0}")]
    Denied(String),
    // Input GitHub (422 and other 4xx) or the caller refused, worded plainly.
    #[error("{0}")]
    Refused(String),
    #[error("GitHub's answer wasn't understood: {0}")]
    Invalid(String),
}

impl AdminError {
    // - `refusal`: the answer behind an `ApiError::Refused`.
    // - `repo`: named when access is missing.
    // - `scope`: named when GitHub says a scope is missing.
    pub(crate) fn from_api(
        error: ApiError,
        refusal: Option<ApiResponse>,
        repo: Option<&RepoName>,
        scope: &str,
    ) -> Self {
        match error {
            ApiError::Network(_) | ApiError::Server { .. } | ApiError::Unfinished => {
                Self::Unreachable
            }
            ApiError::RateLimited { until } => Self::RateLimited { until },
            ApiError::Unauthorized => Self::BadToken,
            ApiError::Invalid(why) => Self::Invalid(why),
            ApiError::Refused { status, message } => {
                let answer = refusal.unwrap_or_default();
                refused(status, &message, &answer, repo, scope)
            }
        }
    }

    pub(crate) fn from_decode(error: ApiError) -> Self {
        Self::Invalid(error.to_string())
    }
}

fn refused(
    status: u16,
    message: &str,
    answer: &ApiResponse,
    repo: Option<&RepoName>,
    scope: &str,
) -> AdminError {
    let lower = message.to_ascii_lowercase();
    let no_access = status == 404
        || (status == 403
            && (lower.is_empty() || NO_ACCESS_HINTS.iter().any(|hint| lower.contains(hint))));
    if !no_access {
        return AdminError::Refused(plain(status, message, &answer.body));
    }
    let missing = missing_scope(
        answer.accepted_scopes.as_deref(),
        answer.oauth_scopes.as_deref(),
        scope,
    );
    AdminError::Denied(match (missing, repo) {
        (Some(scope), _) => format!("This needs the admin token's {scope} scope."),
        (None, Some(repo)) => format!("The admin token has no admin access to {repo}."),
        (None, None) => "The admin token has no access to that.".to_owned(),
    })
}

// The scope to name when the token holds none GitHub accepts: `preferred` if it is one of
// them. None when GitHub didn't say, as for fine-grained tokens.
fn missing_scope(accepted: Option<&str>, granted: Option<&str>, preferred: &str) -> Option<String> {
    let accepted = scope_list(accepted?);
    let granted = granted?;
    if accepted.is_empty() {
        return None;
    }
    let mut held = scope_list(granted);
    for (scope, implied) in IMPLIED {
        if held.contains(scope) {
            held.extend(implied.iter().copied());
        }
    }
    if accepted.iter().any(|scope| held.contains(scope)) {
        return None;
    }
    let named = accepted
        .iter()
        .find(|scope| **scope == preferred)
        .unwrap_or(&accepted[0]);
    Some((*named).to_owned())
}

fn scope_list(header: &str) -> Vec<&str> {
    header
        .split(',')
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .collect()
}

// GitHub's refusal as sentences: each validation error's own message, else its field and
// code in words, else the top message.
pub(crate) fn plain(status: u16, message: &str, body: &Value) -> String {
    let details: Vec<String> = body["errors"]
        .as_array()
        .map(|errors| errors.iter().filter_map(detail).collect())
        .unwrap_or_default();
    if !details.is_empty() {
        let sentences: Vec<String> = details.iter().map(|text| sentence(text)).collect();
        return sentences.join(" ");
    }
    if !message.trim().is_empty() {
        return sentence(message);
    }
    sentence(&format!("GitHub refused the request ({status})"))
}

fn detail(error: &Value) -> Option<String> {
    if let Some(text) = error.as_str() {
        return Some(text.to_owned());
    }
    if let Some(text) = error["message"].as_str().filter(|text| !text.is_empty()) {
        return Some(text.to_owned());
    }
    let field = error["field"].as_str().unwrap_or("value");
    let code = error["code"].as_str()?;
    let words = match code {
        "already_exists" => "already exists",
        "missing" | "missing_field" => "is missing",
        "invalid" => "isn't valid",
        "unprocessable" => "can't be used",
        other => other,
    };
    Some(format!("{field} {words}"))
}

// Capitalised, ending in a full stop.
fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    let rest = chars.as_str().trim_end_matches('.');
    format!("{}{rest}.", first.unwrap_or_default())
}
