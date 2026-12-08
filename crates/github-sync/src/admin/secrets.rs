// Actions secrets and variables (repository and environment) and Dependabot secrets: names
// listed, values written sealed and never read back (docs/04 §5).

use serde::{Deserialize, Serialize};
use serde_json::json;
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, PAGE_SIZE, REPO_SCOPE, SecretText, segment};
use crate::api::{ApiRequest, Method};
use crate::error::ApiError;

// GitHub's largest page of variables.
const VARIABLE_PAGE_SIZE: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    Actions,
    Dependabot,
}

// Where secrets live: the repository's, or an environment's (Actions only).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretScope {
    pub kind: SecretKind,
    pub environment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct SecretEntry {
    pub name: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct PublicKey {
    key_id: String,
    key: String,
}

impl Admin<'_> {
    pub fn environments(&self, repo: &RepoName) -> AdminResult<Vec<String>> {
        let path = format!("/repos/{repo}/environments");
        let listed: Vec<Named> =
            self.list(repo, REPO_SCOPE, &path, Some("environments"), PAGE_SIZE)?;
        Ok(listed.into_iter().map(|env| env.name).collect())
    }

    // Names and when each changed; GitHub never returns values.
    pub fn secrets(&self, repo: &RepoName, scope: &SecretScope) -> AdminResult<Vec<SecretEntry>> {
        let path = secrets_path(repo, scope)?;
        self.list(repo, REPO_SCOPE, &path, Some("secrets"), PAGE_SIZE)
    }

    // Creates or replaces `name`, sealed with the scope's public key; `value` is wiped once
    // sealed, or on any failure before.
    pub fn set_secret(
        &self,
        repo: &RepoName,
        scope: &SecretScope,
        name: &str,
        value: SecretText,
    ) -> AdminResult<()> {
        let base = secrets_path(repo, scope)?;
        let name = segment(name)?;
        let key: PublicKey = self.get(repo, REPO_SCOPE, format!("{base}/public-key"))?;
        let encrypted = value.seal(&key.key)?;
        let body = json!({ "encrypted_value": encrypted, "key_id": key.key_id });
        self.act_with(repo, Method::Put, format!("{base}/{name}"), body)?;
        Ok(())
    }

    pub fn delete_secret(
        &self,
        repo: &RepoName,
        scope: &SecretScope,
        name: &str,
    ) -> AdminResult<()> {
        let base = secrets_path(repo, scope)?;
        let name = segment(name)?;
        self.act(repo, Method::Delete, format!("{base}/{name}"))?;
        Ok(())
    }

    pub fn variables(
        &self,
        repo: &RepoName,
        environment: Option<&str>,
    ) -> AdminResult<Vec<Variable>> {
        let path = variables_path(repo, environment)?;
        self.list(
            repo,
            REPO_SCOPE,
            &path,
            Some("variables"),
            VARIABLE_PAGE_SIZE,
        )
    }

    // Updates `name`, or creates it when GitHub has none by that name.
    pub fn set_variable(
        &self,
        repo: &RepoName,
        environment: Option<&str>,
        name: &str,
        value: &str,
    ) -> AdminResult<()> {
        let base = variables_path(repo, environment)?;
        let body = json!({ "name": name, "value": value });
        let update = ApiRequest::with_body(
            Method::Patch,
            format!("{base}/{}", segment(name)?),
            body.clone(),
        );
        match self.remote.call(&update) {
            Ok(_) => Ok(()),
            Err(ApiError::Refused { status: 404, .. }) => {
                self.act_with(repo, Method::Post, base, body)?;
                Ok(())
            }
            Err(error) => Err(AdminError::from_api(
                error,
                self.remote.refusal(),
                Some(repo),
                REPO_SCOPE,
            )),
        }
    }

    pub fn delete_variable(
        &self,
        repo: &RepoName,
        environment: Option<&str>,
        name: &str,
    ) -> AdminResult<()> {
        let base = variables_path(repo, environment)?;
        let name = segment(name)?;
        self.act(repo, Method::Delete, format!("{base}/{name}"))?;
        Ok(())
    }
}

fn secrets_path(repo: &RepoName, scope: &SecretScope) -> AdminResult<String> {
    let environment = named(scope.environment.as_deref());
    match (scope.kind, environment) {
        (SecretKind::Actions, None) => Ok(format!("/repos/{repo}/actions/secrets")),
        (SecretKind::Actions, Some(env)) => Ok(format!(
            "/repos/{repo}/environments/{}/secrets",
            segment(env)?,
        )),
        (SecretKind::Dependabot, None) => Ok(format!("/repos/{repo}/dependabot/secrets")),
        (SecretKind::Dependabot, Some(_)) => Err(AdminError::Refused(
            "Dependabot secrets have no environments.".to_owned(),
        )),
    }
}

fn variables_path(repo: &RepoName, environment: Option<&str>) -> AdminResult<String> {
    match named(environment) {
        None => Ok(format!("/repos/{repo}/actions/variables")),
        Some(env) => Ok(format!(
            "/repos/{repo}/environments/{}/variables",
            segment(env)?,
        )),
    }
}

// A blank environment is the repository's own.
fn named(environment: Option<&str>) -> Option<&str> {
    environment.filter(|env| !env.trim().is_empty())
}
