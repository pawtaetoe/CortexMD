// The GitHub Admin tier (docs/04 §5): repository management straight against GitHub with the
// admin token. Online only, never queued, never in github.db.

mod collaborators;
mod deploy_keys;
mod error;
mod hooks;
mod repos;
mod rulesets;
mod runs;
mod secret_text;
mod secrets;
mod settings;
mod workflows;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use vault_core::RepoName;

use crate::api::{ApiRequest, GitHubApi, Method};
use crate::remote::{Login, Remote, decode};

pub use collaborators::{Collaborator, Invitation, Role};
pub use deploy_keys::DeployKey;
pub use error::AdminError;
pub(crate) use error::plain;
pub use hooks::{Delivery, Hook, HookContentType, NewHook};
pub use rulesets::{Enforcement, Ruleset, RulesetDetail};
pub use runs::{Run, RunAction, Runs};
pub(crate) use runs::{fetch_runs, run_action};
pub use secret_text::SecretText;
pub use secrets::{SecretEntry, SecretKind, SecretScope, Variable};
pub use settings::{RepoChanges, RepoSettings, Visibility};
pub use workflows::{InputType, Workflow, WorkflowInput};

pub type AdminResult<T> = std::result::Result<T, AdminError>;

// The scope most admin calls need, and the one webhooks need (docs/04 §2).
const REPO_SCOPE: &str = "repo";
const HOOK_SCOPE: &str = "admin:repo_hook";
// GitHub's largest page.
const PAGE_SIZE: usize = 100;
// Pages read at most for one list.
const MAX_PAGES: usize = 5;

// Path segments the user names (environments, secrets, logins) are encoded whole, so none
// can reach another endpoint.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

// Admin calls over one client, with its rate limits honoured across them.
pub struct Admin<'a> {
    remote: Remote<'a>,
}

impl<'a> Admin<'a> {
    pub fn new(api: &'a dyn GitHubApi, now: i64) -> Self {
        Self {
            remote: Remote::new(api, now, None),
        }
    }

    // The token's user, confirming GitHub takes the token.
    pub fn login(&self) -> AdminResult<String> {
        let answer = self.send(None, REPO_SCOPE, &ApiRequest::get("/user".to_owned()))?;
        let user: Login = decode(answer).map_err(AdminError::from_decode)?;
        Ok(user.login)
    }

    // `repo` names the repository in a no-access message; `scope` is the one to name when
    // GitHub says a scope is missing.
    fn send(
        &self,
        repo: Option<&RepoName>,
        scope: &str,
        request: &ApiRequest,
    ) -> AdminResult<Value> {
        self.remote
            .call(request)
            .map_err(|error| AdminError::from_api(error, self.remote.refusal(), repo, scope))
    }

    fn get<T: DeserializeOwned>(
        &self,
        repo: &RepoName,
        scope: &str,
        path: String,
    ) -> AdminResult<T> {
        let body = self.send(Some(repo), scope, &ApiRequest::get(path))?;
        decode(body).map_err(AdminError::from_decode)
    }

    fn act(&self, repo: &RepoName, method: Method, path: String) -> AdminResult<Value> {
        self.send(Some(repo), REPO_SCOPE, &ApiRequest::bare(method, path))
    }

    fn act_with(
        &self,
        repo: &RepoName,
        method: Method,
        path: String,
        body: Value,
    ) -> AdminResult<Value> {
        self.send(
            Some(repo),
            REPO_SCOPE,
            &ApiRequest::with_body(method, path, body),
        )
    }

    // Every page of a list, up to `MAX_PAGES`; `key` names the array in a wrapped answer.
    fn list<T: DeserializeOwned>(
        &self,
        repo: &RepoName,
        scope: &str,
        path: &str,
        key: Option<&str>,
        page_size: usize,
    ) -> AdminResult<Vec<T>> {
        let mut found = Vec::new();
        let joiner = if path.contains('?') { '&' } else { '?' };
        for page in 1..=MAX_PAGES {
            let paged = format!("{path}{joiner}per_page={page_size}&page={page}");
            let body = self.send(Some(repo), scope, &ApiRequest::get(paged))?;
            let items = match key {
                Some(key) => body.get(key).cloned().unwrap_or(Value::Array(Vec::new())),
                None => body,
            };
            let listed: Vec<T> = decode(items).map_err(AdminError::from_decode)?;
            let full = listed.len() == page_size;
            found.extend(listed);
            if !full {
                break;
            }
        }
        Ok(found)
    }
}

// One path segment the user typed, encoded; empty, `.` and `..` would name another path.
fn segment(text: &str) -> AdminResult<String> {
    if matches!(text.trim(), "" | "." | "..") {
        return Err(AdminError::Refused(format!("“{text}” isn’t a valid name.")));
    }
    Ok(utf8_percent_encode(text, SEGMENT).to_string())
}

// The id in GitHub's answer to creating a hook, key or ruleset.
fn created_id(answer: Value) -> AdminResult<u64> {
    #[derive(Deserialize)]
    struct Created {
        id: u64,
    }
    let created: Created = decode(answer).map_err(AdminError::from_decode)?;
    Ok(created.id)
}
