// Invite-only page sharing (docs/06 §10; docs/agent/phase7-plan.md 7c): the pages shared
// with the user, and the share routes for the user's own Server pages, through the server
// with this device's token. Paths go to and from the webview as it names them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::State;
use vault_core::{ErrorCode, VaultPath};

use crate::AppState;
use crate::account_commands::{failed, segment, session};
use crate::commands::{CommandError, CommandResult};
use crate::invitee::{Invite, SentInvite, person_body};
use crate::presence::PageEditors;
use crate::server_api::{ApiError, ApiResult, ServerApi};
use crate::server_link::{Reach, Session};
use crate::sides::Side;
use crate::spaces::{LEVELS, SharedPage, SharedRoot};

const NOT_SERVER: &str = "Only pages under Server can be shared. Move this page to Server first.";
const IN_SPACE: &str = "Pages in a space are shared through the space’s members.";
const NOT_OWNED: &str = "Only the page’s owner can share it.";
const NOT_THERE: &str = "That page isn’t on the server yet. Wait for it to sync, then try again.";
const NOT_A_LEVEL: &str = "Choose Can view, Can comment or Can edit.";
// `share_impact`'s `to` for a move to the Local side.
const TO_LOCAL: &str = "local";

// A failed share call in words for the user: the server's own, when it says which rule
// refused, else ours.
pub(crate) fn share_failed(error: ApiError) -> CommandError {
    match error {
        ApiError::Code(ErrorCode::PolicyDenied, Some(said)) => {
            CommandError::new(ErrorCode::PolicyDenied, said)
        }
        ApiError::Code(ErrorCode::PolicyDenied, None) => {
            CommandError::new(ErrorCode::PolicyDenied, NOT_OWNED)
        }
        ApiError::Code(ErrorCode::NotFound, _) => CommandError::new(ErrorCode::NotFound, NOT_THERE),
        other => failed(other),
    }
}

// The user's own Server page the webview's `path` names; nothing else is shared page by
// page (docs/06 §10, Decided Defaults 17).
pub(crate) fn own_page(path: &str) -> CommandResult<VaultPath> {
    match Side::of(path) {
        (Side::Server, page) => Ok(VaultPath::parse(page)?),
        (Side::Local, _) => Err(CommandError::new(ErrorCode::PathInvalid, NOT_SERVER)),
        (Side::Space(_), _) => Err(CommandError::new(ErrorCode::PolicyDenied, IN_SPACE)),
        (Side::Shared(_), _) => Err(CommandError::new(ErrorCode::PolicyDenied, NOT_OWNED)),
    }
}

fn checked_level(level: &str) -> CommandResult<&str> {
    LEVELS
        .contains(&level)
        .then_some(level)
        .ok_or_else(|| CommandError::new(ErrorCode::PathInvalid, NOT_A_LEVEL))
}

// Someone a page is shared with directly.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectShare {
    user: String,
    name: String,
    email: String,
    level: String,
    #[serde(default)]
    guest: bool,
}

// The page a share is inherited from.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Via {
    pub(crate) path: String,
    title: String,
}

// Someone with access through a share on a page above.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct InheritedShare {
    user: String,
    name: String,
    level: String,
    via: Via,
}

// Everyone with access to a page; `pageId` null when it was never shared.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageShares {
    page_id: Option<String>,
    direct: Vec<DirectShare>,
    inherited: Vec<InheritedShare>,
}

#[derive(Deserialize)]
struct Shared {
    share: DirectShare,
    invite: Option<SentInvite>,
}

// A share just made or changed; `invite` when the email had no account, which made a guest.
#[derive(Debug, Serialize)]
pub struct SharedWith {
    share: DirectShare,
    invite: Option<Invite>,
}

// Who would lose and gain access, and how many public links would stop working, if a page
// moved.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ShareImpact {
    losing: Vec<String>,
    gaining: Vec<String>,
    links: u32,
}

// The share routes of the user's own vault on the server.
struct OwnShares<'a> {
    api: &'a ServerApi,
    session: Session,
    vault_id: String,
}

impl OwnShares<'_> {
    // `/api/v1/vaults/<own vault><rest>?path=<page><more>`.
    fn route(&self, rest: &str, page: &VaultPath, more: &str) -> String {
        let (vault, page) = (segment(&self.vault_id), segment(page.as_str()));
        format!("/api/v1/vaults/{vault}{rest}?path={page}{more}")
    }

    // With each `via` page as the webview names it.
    async fn list(&self, page: &VaultPath) -> ApiResult<PageShares> {
        let route = self.route("/shares", page, "");
        let mut shares: PageShares = self.api.get(&self.session, &route).await?;
        for share in &mut shares.inherited {
            share.via.path = Side::Server.qualify(&share.via.path);
        }
        Ok(shares)
    }

    async fn share(&self, page: &VaultPath, body: &Map<String, Value>) -> ApiResult<SharedWith> {
        let route = self.route("/shares", page, "");
        let shared: Shared = self.api.put(&self.session, &route, body).await?;
        Ok(SharedWith {
            share: shared.share,
            invite: shared
                .invite
                .map(|invite| invite.with_link(&self.session.url)),
        })
    }

    async fn unshare(&self, page: &VaultPath, user: &str) -> ApiResult<()> {
        let route = self.route("/shares", page, &format!("&user={}", segment(user)));
        self.api.delete(&self.session, &route).await
    }

    // `to` is the page's path after the move, or `local`.
    async fn impact(&self, page: &VaultPath, to: &str) -> ApiResult<ShareImpact> {
        let route = self.route("/shares/impact", page, &format!("&to={}", segment(to)));
        self.api.get(&self.session, &route).await
    }

    // A page the server doesn't have yet has nothing to end.
    async fn end(&self, page: &VaultPath) -> ApiResult<()> {
        let route = self.route("/shares/end", page, "");
        match self.api.post_done(&self.session, &route).await {
            Err(ApiError::Code(ErrorCode::NotFound, _)) => Ok(()),
            done => done,
        }
    }

    // Ends the shares of pages deleted forever, by the ids they held.
    async fn forget(&self, page_ids: &[String]) -> ApiResult<()> {
        let route = format!("/api/v1/vaults/{}/shares/forget", segment(&self.vault_id));
        let body = serde_json::json!({ "pageIds": page_ids });
        self.api.post_done_with(&self.session, &route, &body).await
    }
}

// This device's session and the user's own vault id on the server.
pub(crate) async fn own_vault(state: &AppState) -> CommandResult<(Session, String)> {
    let session = session(&state.server).await?;
    match state.server.sync_target().await {
        Ok(Some(target)) => Ok((session, target.vault_id)),
        Err(Reach::Refused) => Err(failed(ApiError::Refused)),
        Ok(None) | Err(_) => Err(failed(ApiError::Offline)),
    }
}

async fn own_shares(state: &AppState) -> CommandResult<OwnShares<'_>> {
    let (session, vault_id) = own_vault(state).await?;
    Ok(OwnShares {
        api: state.server.api(),
        session,
        vault_id,
    })
}

// The pages shared with the user, as last listed; sync lists them again.
#[tauri::command]
pub fn shared_roots(state: State<'_, AppState>) -> Vec<SharedRoot> {
    state.spaces.shared()
}

// Who else is editing which pages of the shared root `slug`, for the window's first look.
#[tauri::command]
pub fn shared_presence(state: State<'_, AppState>, slug: String) -> Vec<PageEditors> {
    state.presence.of(&Side::Shared(slug))
}

// The user's own pages shared on their own, for their badges, as last listed.
#[tauri::command]
pub fn shared_pages(state: State<'_, AppState>) -> Vec<SharedPage> {
    state.spaces.shared_pages()
}

#[tauri::command]
pub async fn page_shares(state: State<'_, AppState>, path: String) -> CommandResult<PageShares> {
    let page = own_page(&path)?;
    let shares = own_shares(&state).await?;
    shares.list(&page).await.map_err(share_failed)
}

// Shares the page at `path` with a server user by `user`, or anyone by `email` (with a
// `name` for a new guest), at `level`; sharing again changes the level.
#[tauri::command]
pub async fn share_page(
    state: State<'_, AppState>,
    path: String,
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    level: String,
) -> CommandResult<SharedWith> {
    let page = own_page(&path)?;
    let level = checked_level(&level)?;
    let mut body = person_body(user.as_deref(), email.as_deref(), name.as_deref())?;
    body.insert("level".to_owned(), level.into());
    let shares = own_shares(&state).await?;
    let shared = shares.share(&page, &body).await.map_err(share_failed)?;
    state.spaces.refresh_soon();
    Ok(shared)
}

// Ends the page's direct share with `user`; access inherited from a page above stays.
#[tauri::command]
pub async fn unshare_page(
    state: State<'_, AppState>,
    path: String,
    user: String,
) -> CommandResult<()> {
    let page = own_page(&path)?;
    let shares = own_shares(&state).await?;
    shares.unshare(&page, &user).await.map_err(share_failed)?;
    state.spaces.refresh_soon();
    Ok(())
}

// What moving the page at `path` to `to` would do to its access: `to` is its Server path
// after the move, or `local`.
#[tauri::command]
pub async fn share_impact(
    state: State<'_, AppState>,
    path: String,
    to: String,
) -> CommandResult<ShareImpact> {
    let page = own_page(&path)?;
    let to = match to.as_str() {
        TO_LOCAL => TO_LOCAL.to_owned(),
        server => own_page(server)?.as_str().to_owned(),
    };
    let shares = own_shares(&state).await?;
    shares.impact(&page, &to).await.map_err(share_failed)
}

// Ends every share and public link on the page at `path` and the pages below it.
#[tauri::command]
pub async fn end_shares(state: State<'_, AppState>, path: String) -> CommandResult<()> {
    end_page_shares(&state, &own_page(&path)?).await
}

// As `end_shares`, for the Server page `page`.
pub(crate) async fn end_page_shares(state: &AppState, page: &VaultPath) -> CommandResult<()> {
    let shares = own_shares(state).await?;
    shares.end(page).await.map_err(share_failed)?;
    state.spaces.refresh_soon();
    Ok(())
}

// Ends at once the shares of Server pages deleted forever from the Bin (docs/06 §10,
// Decided Defaults 19). Offline, they end when the server's tombstones expire instead.
pub(crate) async fn forget_page_shares(state: &AppState, page_ids: Vec<String>) {
    if page_ids.is_empty() {
        return;
    }
    let forgotten = match own_shares(state).await {
        Ok(shares) => shares.forget(&page_ids).await.map_err(share_failed),
        Err(error) => Err(error),
    };
    match forgotten {
        Ok(()) => state.spaces.refresh_soon(),
        Err(error) => eprintln!("Couldn't end the shares of pages deleted forever: {error:?}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::{Path, RawQuery};
    use axum::http::{Method, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::any;
    use serde_json::json;

    use super::*;
    use crate::lock;
    use crate::server_api::tests::{serve, session};

    // What the stand-in server heard: method, route after the vault, query and body.
    type Heard = Arc<Mutex<Vec<(Method, String, String, Value)>>>;

    // A stand-in server answering the share routes of `u-alice` as 7c's contract says.
    async fn fake() -> (String, Heard) {
        let heard: Heard = Arc::default();
        let into = Arc::clone(&heard);
        let shares = any(
            move |method: Method,
                  Path((vault, rest)): Path<(String, String)>,
                  RawQuery(query): RawQuery,
                  body: String| {
                let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                let query = query.unwrap_or_default();
                lock(&into).push((method.clone(), rest.clone(), query.clone(), body));
                async move {
                    if vault != "u-alice" {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    if query.contains("missing") {
                        let body = json!({ "code": "NOT_FOUND" });
                        return (StatusCode::NOT_FOUND, axum::Json(body)).into_response();
                    }
                    match (method, rest.as_str()) {
                        (Method::GET, "shares") => axum::Json(json!({
                            "pageId": "0123456789ab",
                            "direct": [{ "user": "bea", "name": "Bea",
                                         "email": "bea@example.com", "level": "edit",
                                         "guest": false }],
                            "inherited": [{ "user": "cy", "name": "Cy", "level": "view",
                                            "via": { "path": "work.md", "title": "Work" } }],
                        }))
                        .into_response(),
                        (Method::PUT, "shares") => axum::Json(json!({
                            "share": { "user": "g-1", "name": "Gus", "email": "gus@example.com",
                                       "level": "comment", "guest": true },
                            "invite": { "code": "ABCDE-FGHIJ", "emailed": false },
                        }))
                        .into_response(),
                        (Method::GET, "shares/impact") => axum::Json(json!({
                            "losing": ["Bea", "Cy"], "gaining": [], "links": 1,
                        }))
                        .into_response(),
                        (Method::DELETE, "shares")
                        | (Method::POST, "shares/end" | "shares/forget") => {
                            StatusCode::NO_CONTENT.into_response()
                        }
                        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
                    }
                }
            },
        );
        let app = Router::new().route("/api/v1/vaults/{vault}/{*rest}", shares);
        (serve(app).await.0, heard)
    }

    fn page(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    #[tokio::test]
    async fn the_owner_lists_shares_with_inherited_pages_named_as_the_webview_does() {
        let (url, heard) = fake().await;
        let api = ServerApi::new();
        let own = OwnShares {
            api: &api,
            session: session(&url),
            vault_id: "u-alice".to_owned(),
        };
        let shares = own.list(&page("work/acme.md")).await.unwrap();
        let shape = serde_json::to_value(shares).unwrap();
        assert_eq!(shape["pageId"], "0123456789ab");
        assert_eq!(shape["direct"][0]["user"], "bea");
        assert_eq!(shape["inherited"][0]["via"]["path"], "server:work.md");
        let heard = lock(&heard);
        assert_eq!(heard[0].0, Method::GET);
        assert_eq!(heard[0].2, "path=work%2Facme%2Emd");
    }

    #[tokio::test]
    async fn sharing_with_a_new_email_brings_its_invite_link() {
        let (url, heard) = fake().await;
        let api = ServerApi::new();
        let own = OwnShares {
            api: &api,
            session: session(&url),
            vault_id: "u-alice".to_owned(),
        };
        let mut body = person_body(None, Some("gus@example.com"), Some("Gus")).unwrap();
        body.insert("level".to_owned(), "comment".into());
        let shared = own.share(&page("acme.md"), &body).await.unwrap();
        let shape = serde_json::to_value(shared).unwrap();
        assert_eq!(shape["share"]["guest"], true);
        assert_eq!(shape["invite"]["emailed"], false);
        assert!(
            shape["invite"]["link"]
                .as_str()
                .unwrap()
                .starts_with("cortexmd://join")
        );
        let heard = lock(&heard);
        assert_eq!(heard[0].0, Method::PUT);
        assert_eq!(
            heard[0].3,
            json!({ "email": "gus@example.com", "name": "Gus", "level": "comment" })
        );
    }

    #[tokio::test]
    async fn unsharing_impact_and_ending_name_the_page_and_whom() {
        let (url, heard) = fake().await;
        let api = ServerApi::new();
        let own = OwnShares {
            api: &api,
            session: session(&url),
            vault_id: "u-alice".to_owned(),
        };
        own.unshare(&page("acme.md"), "bea").await.unwrap();
        let impact = own.impact(&page("acme.md"), TO_LOCAL).await.unwrap();
        assert_eq!(
            serde_json::to_value(impact).unwrap(),
            json!({ "losing": ["Bea", "Cy"], "gaining": [], "links": 1 })
        );
        own.end(&page("acme.md")).await.unwrap();
        // A page the server doesn't have has nothing to end.
        own.end(&page("missing.md")).await.unwrap();
        let heard = lock(&heard);
        let calls: Vec<(Method, &str, &str)> = heard
            .iter()
            .map(|(method, rest, query, _)| (method.clone(), rest.as_str(), query.as_str()))
            .collect();
        assert_eq!(
            calls,
            [
                (Method::DELETE, "shares", "path=acme%2Emd&user=bea"),
                (Method::GET, "shares/impact", "path=acme%2Emd&to=local"),
                (Method::POST, "shares/end", "path=acme%2Emd"),
                (Method::POST, "shares/end", "path=missing%2Emd"),
            ]
        );
    }

    #[tokio::test]
    async fn deleting_forever_names_the_page_ids_it_ends() {
        let (url, heard) = fake().await;
        let api = ServerApi::new();
        let own = OwnShares {
            api: &api,
            session: session(&url),
            vault_id: "u-alice".to_owned(),
        };
        let ids = ["0123456789ab".to_owned(), "ba9876543210".to_owned()];
        own.forget(&ids).await.unwrap();
        let heard = lock(&heard);
        assert_eq!(
            (heard[0].0.clone(), heard[0].1.as_str()),
            (Method::POST, "shares/forget")
        );
        assert_eq!(heard[0].3, json!({ "pageIds": ids }));
    }

    #[tokio::test]
    async fn a_page_the_server_doesnt_have_is_named_as_not_synced_yet() {
        let (url, _) = fake().await;
        let api = ServerApi::new();
        let own = OwnShares {
            api: &api,
            session: session(&url),
            vault_id: "u-alice".to_owned(),
        };
        let error = own.list(&page("missing.md")).await.unwrap_err();
        let said = serde_json::to_value(share_failed(error)).unwrap();
        assert_eq!(said, json!({ "code": "NOT_FOUND", "message": NOT_THERE }));
    }

    #[test]
    fn only_the_users_own_server_pages_are_shared() {
        assert_eq!(
            own_page("server:work/acme.md").unwrap().as_str(),
            "work/acme.md"
        );
        let code = |path: &str| serde_json::to_value(own_page(path).unwrap_err()).unwrap();
        assert_eq!(code("acme.md")["message"], NOT_SERVER);
        assert_eq!(code("space:team:acme.md")["message"], IN_SPACE);
        assert_eq!(code("shared:acme:acme.md")["message"], NOT_OWNED);
        assert_eq!(code("server:../x.md")["code"], "PATH_INVALID");
    }

    #[test]
    fn a_share_is_at_one_of_three_levels() {
        for level in ["view", "comment", "edit"] {
            assert_eq!(checked_level(level).unwrap(), level);
        }
        assert!(checked_level("owner").is_err());
        assert!(checked_level("").is_err());
    }

    #[test]
    fn a_refused_share_call_says_why() {
        let said = |error| serde_json::to_value(share_failed(error)).unwrap();
        let words = "Pages in a space are shared through the space's members.";
        let space = ApiError::Code(ErrorCode::PolicyDenied, Some(words.to_owned()));
        assert_eq!(said(space)["message"], words);
        let denied = said(ApiError::Code(ErrorCode::PolicyDenied, None));
        assert_eq!(denied["message"], NOT_OWNED);
        assert_eq!(said(ApiError::Offline)["code"], "SERVER_OFFLINE");
    }
}
