// Webhooks and their deliveries: list, add, delete, ping, redeliver (docs/04 §5). Every call
// needs the admin token's admin:repo_hook scope.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::RepoName;
use zeroize::Zeroize;

use super::{Admin, AdminError, AdminResult, HOOK_SCOPE, PAGE_SIZE, SecretText, created_id};
use crate::api::{ApiRequest, Method};
use crate::remote::decode;

// Newest deliveries listed.
const DELIVERY_COUNT: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookContentType {
    Json,
    Form,
}

// - `content_type`: None when GitHub didn't say.
// - `last_status`: the HTTP status of the last delivery, None before any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    pub id: u64,
    pub url: Option<String>,
    pub events: Vec<String>,
    pub active: bool,
    pub content_type: Option<HookContentType>,
    pub last_status: Option<u16>,
}

// A hook to add; `secret` is wiped once sent.
#[derive(Debug)]
pub struct NewHook {
    pub url: String,
    pub content_type: HookContentType,
    pub secret: Option<SecretText>,
    pub events: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: u64,
    pub event: String,
    pub status_code: Option<u16>,
    pub delivered_at: String,
    pub redelivery: bool,
}

#[derive(Deserialize)]
struct RestHook {
    id: u64,
    #[serde(default)]
    config: RestConfig,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    active: bool,
    last_response: Option<LastResponse>,
}

#[derive(Default, Deserialize)]
struct RestConfig {
    url: Option<String>,
    content_type: Option<String>,
}

#[derive(Deserialize)]
struct LastResponse {
    code: Option<u16>,
}

#[derive(Deserialize)]
struct RestDelivery {
    id: u64,
    event: String,
    status_code: Option<u16>,
    delivered_at: String,
    #[serde(default)]
    redelivery: bool,
}

impl Admin<'_> {
    pub fn hooks(&self, repo: &RepoName) -> AdminResult<Vec<Hook>> {
        let path = format!("/repos/{repo}/hooks");
        let listed: Vec<RestHook> = self.list(repo, HOOK_SCOPE, &path, None, PAGE_SIZE)?;
        Ok(listed
            .into_iter()
            .map(|hook| Hook {
                id: hook.id,
                url: hook.config.url,
                events: hook.events,
                active: hook.active,
                content_type: match hook.config.content_type.as_deref() {
                    Some("json") => Some(HookContentType::Json),
                    Some("form") => Some(HookContentType::Form),
                    _ => None,
                },
                last_status: hook.last_response.and_then(|last| last.code),
            })
            .collect())
    }

    pub fn add_hook(&self, repo: &RepoName, hook: NewHook) -> AdminResult<u64> {
        let mut config = json!({
            "url": hook.url,
            "content_type": hook.content_type,
            "insecure_ssl": "0",
        });
        if let Some(secret) = &hook.secret {
            config["secret"] = json!(secret.expose());
        }
        let body =
            json!({ "name": "web", "active": true, "events": hook.events, "config": config });
        let mut request = ApiRequest::with_body(Method::Post, format!("/repos/{repo}/hooks"), body);
        let sent = self.send(Some(repo), HOOK_SCOPE, &request);
        // The request's copy of the secret is wiped too, sent or not.
        if let Some(Value::String(copy)) = request
            .body
            .as_mut()
            .and_then(|body| body.pointer_mut("/config/secret"))
        {
            copy.zeroize();
        }
        drop(hook);
        created_id(sent?)
    }

    pub fn delete_hook(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        let request = ApiRequest::bare(Method::Delete, format!("/repos/{repo}/hooks/{id}"));
        self.send(Some(repo), HOOK_SCOPE, &request)?;
        Ok(())
    }

    pub fn ping_hook(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        let request = ApiRequest::bare(Method::Post, format!("/repos/{repo}/hooks/{id}/pings"));
        self.send(Some(repo), HOOK_SCOPE, &request)?;
        Ok(())
    }

    // The newest deliveries first.
    pub fn deliveries(&self, repo: &RepoName, id: u64) -> AdminResult<Vec<Delivery>> {
        let path = format!("/repos/{repo}/hooks/{id}/deliveries?per_page={DELIVERY_COUNT}");
        let body = self.send(Some(repo), HOOK_SCOPE, &ApiRequest::get(path))?;
        let listed: Vec<RestDelivery> = decode(body).map_err(AdminError::from_decode)?;
        Ok(listed
            .into_iter()
            .map(|delivery| Delivery {
                id: delivery.id,
                event: delivery.event,
                status_code: delivery.status_code,
                delivered_at: delivery.delivered_at,
                redelivery: delivery.redelivery,
            })
            .collect())
    }

    pub fn redeliver(&self, repo: &RepoName, hook_id: u64, delivery_id: u64) -> AdminResult<()> {
        let path = format!("/repos/{repo}/hooks/{hook_id}/deliveries/{delivery_id}/attempts");
        self.send(
            Some(repo),
            HOOK_SCOPE,
            &ApiRequest::bare(Method::Post, path),
        )?;
        Ok(())
    }
}
