// The owner's public links on their own Server pages (docs/06 §10, Public Links; docs/02 §1).
// The server sends an address only once, so this device keeps it for Copy. Addresses are
// secrets: never logged. No Tauri types here; the commands are in `link_commands`.

use serde::{Deserialize, Deserializer, Serialize};
use vault_core::{ErrorCode, VaultPath};

use crate::account_commands::segment;
use crate::secret_store::SecretStore;
use crate::server_api::{ApiError, ServerApi};
use crate::server_link::Session;
use crate::share_commands::Via;
use crate::sides::Side;

const LEVELS: [&str; 3] = ["read", "comment", "write"];
const SCOPES: [&str; 2] = ["anyone", "invited"];
const MAX_PASSWORD_CHARS: usize = 256;
// A code is the last 10 characters of an address (docs/06 §10, Readable Links).
const CODE_LEN: usize = 10;
// Link ids are hex from the server.
const MAX_ID_CHARS: usize = 64;

pub(crate) const NOT_A_LEVEL: &str = "Choose Can read, Can comment or Can edit for the link.";
pub(crate) const NOT_A_SCOPE: &str = "Choose Anyone with the link or Invited people only.";
pub(crate) const BAD_PASSWORD: &str = "A link password is 1 to 256 characters.";
pub(crate) const NOT_A_LINK: &str = "That isn’t one of this page’s links.";

// Why a link call failed.
#[derive(Debug, PartialEq)]
pub enum LinkError {
    // The server refused or couldn't be reached.
    Api(ApiError),
    // An input the server would refuse, in words for the user.
    Invalid(&'static str),
    // This device didn't make the link or give it its code, so it has no address to copy.
    NoAddress,
    // The credential store failed; its own words, which hold no secret.
    Store(String),
}

impl From<ApiError> for LinkError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

pub type LinkResult<T> = Result<T, LinkError>;

// Where each link's full address is kept, by link id.
pub trait LinkAddresses: Send + Sync {
    // The entry for link `id`, which is checked to be a link id.
    fn of(&self, id: &str) -> Box<dyn SecretStore>;
}

// The OS credential store, one entry per link.
#[cfg(desktop)]
pub struct KeyringAddresses;

#[cfg(desktop)]
impl LinkAddresses for KeyringAddresses {
    fn of(&self, id: &str) -> Box<dyn SecretStore> {
        Box::new(crate::secret_store::Keyring::link_address(id))
    }
}

// Files in the app's private data folder, as the device token on mobile.
#[cfg(any(mobile, test))]
pub struct FileAddresses {
    pub data_dir: std::path::PathBuf,
}

#[cfg(any(mobile, test))]
impl LinkAddresses for FileAddresses {
    fn of(&self, id: &str) -> Box<dyn SecretStore> {
        Box::new(crate::secret_store::SecretFile::link_address(
            &self.data_dir,
            id,
        ))
    }
}

// A field that may be sent as `null` to clear it: absent is `None`, `null` is `Some(None)`.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

// One public link on a page, or on a page above it (`via`).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkEntry {
    pub(crate) id: String,
    level: String,
    slug: String,
    name: Option<String>,
    scope: String,
    show_preview: bool,
    // Whether a password guards it.
    password: bool,
    expires_at: Option<i64>,
    created_at: i64,
    active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    via: Option<Via>,
    // Whether this device keeps its address, so Copy works; else the row offers New code.
    #[serde(default)]
    copyable: bool,
}

// A page's links; `available` false when the server serves no public links.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct PageLinks {
    available: bool,
    links: Vec<LinkEntry>,
}

// The server's answer to a change: the link, and its address when it got a new code.
#[derive(Deserialize)]
struct Issued {
    link: LinkEntry,
    url: Option<String>,
}

// A link with its full address, shown once. No `Debug`, so it is never logged by accident.
#[derive(Serialize)]
pub struct IssuedLink {
    pub(crate) link: LinkEntry,
    pub(crate) url: String,
}

// A new link's settings; the server reads a missing level as read and scope as anyone.
#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewLinkSettings {
    pub level: String,
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_preview: Option<bool>,
}

// What to change on a link: absent fields stay, `null` clears expiry, name or password.
#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_at: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_preview: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub password: Option<Option<String>>,
}

fn checked_settings(
    level: Option<&str>,
    scope: Option<&str>,
    password: Option<&str>,
) -> LinkResult<()> {
    if level.is_some_and(|level| !LEVELS.contains(&level)) {
        return Err(LinkError::Invalid(NOT_A_LEVEL));
    }
    if scope.is_some_and(|scope| !SCOPES.contains(&scope)) {
        return Err(LinkError::Invalid(NOT_A_SCOPE));
    }
    if password.is_some_and(|password| {
        password.is_empty() || password.chars().count() > MAX_PASSWORD_CHARS
    }) {
        return Err(LinkError::Invalid(BAD_PASSWORD));
    }
    Ok(())
}

// A link id as the server makes them, so it is safe as a credential or file name.
fn checked_id(id: &str) -> LinkResult<&str> {
    let shaped = !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    shaped.then_some(id).ok_or(LinkError::Invalid(NOT_A_LINK))
}

// `url` with its slug replaced by `slug`, the code being its last 10 characters.
fn with_slug(url: &str, slug: &str) -> Option<String> {
    let (base, segment) = url.rsplit_once("/s/")?;
    let code = segment.get(segment.len().checked_sub(CODE_LEN)?..)?;
    Some(match slug.is_empty() {
        true => format!("{base}/s/{code}"),
        false => format!("{base}/s/{slug}-{code}"),
    })
}

// Runs a credential store call off the async runtime, as it may wait on an unlock prompt.
async fn off_runtime<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

// The link routes of the user's own vault on the server, and the addresses this device keeps.
pub struct OwnLinks<'a> {
    pub api: &'a ServerApi,
    pub session: Session,
    pub vault_id: String,
    pub addresses: &'a dyn LinkAddresses,
}

impl OwnLinks<'_> {
    // `/api/v1/vaults/<own vault>/links?path=<page><more>`.
    fn route(&self, page: &VaultPath, more: &str) -> String {
        let (vault, page) = (segment(&self.vault_id), segment(page.as_str()));
        format!("/api/v1/vaults/{vault}/links?path={page}{more}")
    }

    fn link_route(&self, page: &VaultPath, id: &str) -> String {
        self.route(page, &format!("&id={}", segment(id)))
    }

    // The kept address of link `id`, if any.
    async fn kept(&self, id: &str) -> LinkResult<Option<String>> {
        let store = self.addresses.of(checked_id(id)?);
        off_runtime(move || store.load())
            .await
            .map_err(LinkError::Store)
    }

    // Keeps `url` for link `id`; whether it was kept. A failure only costs Copy later.
    async fn keep(&self, id: &str, url: &str) -> bool {
        let Ok(id) = checked_id(id) else {
            return false;
        };
        let (store, url) = (self.addresses.of(id), url.to_owned());
        match off_runtime(move || store.save(&url)).await {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Couldn't keep a public link's address: {error}");
                false
            }
        }
    }

    // As `kept`, a failure read as nothing kept.
    async fn kept_or_none(&self, id: &str) -> Option<String> {
        match self.kept(id).await {
            Ok(kept) => kept,
            Err(LinkError::Store(error)) => {
                eprintln!("Couldn't read a public link's address: {error}");
                None
            }
            Err(_) => None,
        }
    }

    // With each `via` page as the webview names it.
    pub async fn list(&self, page: &VaultPath) -> LinkResult<PageLinks> {
        let mut links: PageLinks = self.api.get(&self.session, &self.route(page, "")).await?;
        for link in &mut links.links {
            if let Some(via) = &mut link.via {
                via.path = Side::Server.qualify(&via.path);
            }
            link.copyable = self.kept_or_none(&link.id).await.is_some();
        }
        Ok(links)
    }

    pub async fn create(
        &self,
        page: &VaultPath,
        settings: &NewLinkSettings,
    ) -> LinkResult<IssuedLink> {
        checked_settings(
            Some(&settings.level),
            Some(&settings.scope),
            settings.password.as_deref(),
        )?;
        let made: Issued = self
            .api
            .post(&self.session, &self.route(page, ""), settings)
            .await?;
        self.issued(made).await
    }

    // The address of link `id`, as this device kept it.
    pub async fn copy(&self, id: &str) -> LinkResult<String> {
        self.kept(id).await?.ok_or(LinkError::NoAddress)
    }

    // A new slug moves the kept address to it, so Copy gives the current one.
    pub async fn update(
        &self,
        page: &VaultPath,
        id: &str,
        change: &LinkChanges,
    ) -> LinkResult<LinkEntry> {
        checked_settings(
            change.level.as_deref(),
            change.scope.as_deref(),
            change.password.as_ref().and_then(Option::as_deref),
        )?;
        let route = self.link_route(page, checked_id(id)?);
        let changed: Issued = self.api.patch(&self.session, &route, change).await?;
        let mut link = changed.link;
        let kept = self.kept_or_none(&link.id).await;
        if change.slug.is_some()
            && let Some(kept) = kept.as_deref()
            && let Some(moved) = with_slug(kept, &link.slug)
            && moved != kept
        {
            self.keep(&link.id, &moved).await;
        }
        link.copyable = kept.is_some();
        Ok(link)
    }

    // Replaces the code of link `id`, ending its old address and every session on it.
    pub async fn new_code(&self, page: &VaultPath, id: &str) -> LinkResult<IssuedLink> {
        let route = self.link_route(page, checked_id(id)?);
        let body = serde_json::json!({ "newCode": true });
        let renewed: Issued = self.api.patch(&self.session, &route, &body).await?;
        self.issued(renewed).await
    }

    // Ends link `id` and forgets its address; a link already gone is no error.
    pub async fn revoke(&self, page: &VaultPath, id: &str) -> LinkResult<()> {
        let id = checked_id(id)?;
        match self
            .api
            .delete(&self.session, &self.link_route(page, id))
            .await
        {
            Ok(()) | Err(ApiError::Code(ErrorCode::NotFound, _)) => {}
            Err(error) => return Err(error.into()),
        }
        let store = self.addresses.of(id);
        if let Err(error) = off_runtime(move || store.clear()).await {
            eprintln!("Couldn't forget a revoked link's address: {error}");
        }
        Ok(())
    }

    // A link the server just gave an address, which is kept for Copy.
    async fn issued(&self, issued: Issued) -> LinkResult<IssuedLink> {
        let mut link = issued.link;
        let url = issued.url.ok_or_else(|| {
            LinkError::Api(ApiError::Unexpected("no address for a new code".to_owned()))
        })?;
        link.copyable = self.keep(&link.id, &url).await;
        Ok(IssuedLink { link, url })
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
    use serde_json::{Value, json};

    use super::*;
    use crate::lock;
    use crate::server_api::tests::{serve, session};

    const ID: &str = "00112233445566778899aabbccddeeff";
    const URL: &str = "https://notes.example.com/s/acme-k7Hq2mXa9P";
    const FRESH: &str = "https://notes.example.com/s/acme-Zz9Yy8Xx7W";

    // What the stand-in server heard: method, query and body.
    type Heard = Arc<Mutex<Vec<(Method, String, Value)>>>;

    fn entry(slug: &str, via: Option<Value>) -> Value {
        let mut link = json!({
            "id": ID, "level": "read", "slug": slug, "name": null, "scope": "anyone",
            "showPreview": false, "password": false, "expiresAt": null,
            "createdAt": 1_700_000_000, "active": true,
        });
        if let Some(via) = via {
            link["via"] = via;
        }
        link
    }

    // A stand-in server answering the link routes of `u-alice` as the server does.
    async fn fake() -> (String, Heard) {
        let heard: Heard = Arc::default();
        let into = Arc::clone(&heard);
        let links = any(
            move |method: Method,
                  Path(vault): Path<String>,
                  RawQuery(query): RawQuery,
                  body: String| {
                let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                let query = query.unwrap_or_default();
                lock(&into).push((method.clone(), query.clone(), body.clone()));
                async move {
                    if vault != "u-alice" {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    if query.contains("gone") || query.contains(&"f".repeat(32)) {
                        let body = json!({ "code": "NOT_FOUND", "message": "link does not exist" });
                        return (StatusCode::NOT_FOUND, axum::Json(body)).into_response();
                    }
                    let slug = body["slug"].as_str().unwrap_or("acme").to_owned();
                    match method {
                        Method::GET => axum::Json(json!({
                            "available": true,
                            "links": [entry("acme", Some(json!({ "path": "work.md", "title": "Work" })))],
                        }))
                        .into_response(),
                        Method::POST => {
                            axum::Json(json!({ "link": entry("acme", None), "url": URL }))
                                .into_response()
                        }
                        Method::PATCH if body["newCode"] == true => {
                            axum::Json(json!({ "link": entry("acme", None), "url": FRESH }))
                                .into_response()
                        }
                        Method::PATCH => {
                            axum::Json(json!({ "link": entry(&slug, None) })).into_response()
                        }
                        Method::DELETE => StatusCode::NO_CONTENT.into_response(),
                        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
                    }
                }
            },
        );
        let app = Router::new().route("/api/v1/vaults/{vault}/links", links);
        (serve(app).await.0, heard)
    }

    fn page() -> VaultPath {
        VaultPath::parse("work/acme.md").unwrap()
    }

    fn settings(level: &str, scope: &str) -> NewLinkSettings {
        NewLinkSettings {
            level: level.to_owned(),
            scope: scope.to_owned(),
            ..NewLinkSettings::default()
        }
    }

    struct Owner {
        api: ServerApi,
        url: String,
        addresses: FileAddresses,
        heard: Heard,
        _dir: tempfile::TempDir,
    }

    impl Owner {
        async fn new() -> Self {
            let (url, heard) = fake().await;
            let dir = tempfile::tempdir().unwrap();
            Self {
                api: ServerApi::new(),
                url,
                addresses: FileAddresses {
                    data_dir: dir.path().to_path_buf(),
                },
                heard,
                _dir: dir,
            }
        }

        fn links(&self) -> OwnLinks<'_> {
            OwnLinks {
                api: &self.api,
                session: session(&self.url),
                vault_id: "u-alice".to_owned(),
                addresses: &self.addresses,
            }
        }
    }

    #[tokio::test]
    async fn a_new_link_gives_its_address_once_and_keeps_it_for_copy() {
        let owner = Owner::new().await;
        let links = owner.links();
        let mut asked = settings("comment", "anyone");
        asked.password = Some("open sesame".to_owned());
        let made = links.create(&page(), &asked).await.unwrap();
        assert_eq!(made.url, URL);
        assert!(made.link.copyable);
        assert_eq!(links.copy(ID).await.unwrap(), URL);
        let heard = lock(&owner.heard);
        assert_eq!(heard[0].0, Method::POST);
        assert_eq!(heard[0].1, "path=work%2Facme%2Emd");
        assert_eq!(
            heard[0].2,
            json!({ "level": "comment", "scope": "anyone", "password": "open sesame" })
        );
    }

    #[tokio::test]
    async fn listing_names_via_pages_as_the_webview_does_and_marks_what_copies() {
        let owner = Owner::new().await;
        let links = owner.links();
        let listed = serde_json::to_value(links.list(&page()).await.unwrap()).unwrap();
        assert_eq!(listed["available"], true);
        assert_eq!(listed["links"][0]["via"]["path"], "server:work.md");
        assert_eq!(listed["links"][0]["copyable"], false);
        // The list never carries an address.
        assert!(!listed.to_string().contains("k7Hq2mXa9P"));
        links
            .create(&page(), &settings("read", "anyone"))
            .await
            .unwrap();
        let listed = links.list(&page()).await.unwrap();
        assert!(listed.links[0].copyable);
    }

    #[tokio::test]
    async fn a_link_this_device_didnt_make_needs_a_new_code_to_copy() {
        let owner = Owner::new().await;
        let links = owner.links();
        assert_eq!(links.copy(ID).await, Err(LinkError::NoAddress));
        let renewed = links.new_code(&page(), ID).await.unwrap();
        assert_eq!(renewed.url, FRESH);
        assert_eq!(links.copy(ID).await.unwrap(), FRESH);
        let heard = lock(&owner.heard);
        assert_eq!(heard[0].1, format!("path=work%2Facme%2Emd&id={ID}"));
        assert_eq!(heard[0].2, json!({ "newCode": true }));
    }

    #[tokio::test]
    async fn a_new_code_replaces_the_kept_address() {
        let owner = Owner::new().await;
        let links = owner.links();
        links
            .create(&page(), &settings("read", "anyone"))
            .await
            .unwrap();
        links.new_code(&page(), ID).await.unwrap();
        assert_eq!(links.copy(ID).await.unwrap(), FRESH);
    }

    #[tokio::test]
    async fn changing_the_slug_moves_the_kept_address_and_clearing_sends_null() {
        let owner = Owner::new().await;
        let links = owner.links();
        links
            .create(&page(), &settings("read", "anyone"))
            .await
            .unwrap();
        let change: LinkChanges =
            serde_json::from_value(json!({ "slug": "q4-plan", "expiresAt": null })).unwrap();
        let changed = links.update(&page(), ID, &change).await.unwrap();
        assert!(changed.copyable);
        assert_eq!(
            links.copy(ID).await.unwrap(),
            "https://notes.example.com/s/q4-plan-k7Hq2mXa9P"
        );
        let removed: LinkChanges = serde_json::from_value(json!({ "slug": "" })).unwrap();
        links.update(&page(), ID, &removed).await.unwrap();
        assert_eq!(
            links.copy(ID).await.unwrap(),
            "https://notes.example.com/s/k7Hq2mXa9P"
        );
        let heard = lock(&owner.heard);
        assert_eq!(heard[1].0, Method::PATCH);
        assert_eq!(heard[1].2, json!({ "slug": "q4-plan", "expiresAt": null }));
    }

    #[tokio::test]
    async fn revoking_forgets_the_address_even_when_the_link_is_already_gone() {
        let owner = Owner::new().await;
        let links = owner.links();
        links
            .create(&page(), &settings("read", "anyone"))
            .await
            .unwrap();
        links.revoke(&page(), ID).await.unwrap();
        assert_eq!(links.copy(ID).await, Err(LinkError::NoAddress));
        links.revoke(&page(), &"f".repeat(32)).await.unwrap();
        assert_eq!(lock(&owner.heard)[1].0, Method::DELETE);
    }

    #[tokio::test]
    async fn settings_the_server_would_refuse_never_leave_the_device() {
        let owner = Owner::new().await;
        let links = &owner.links();
        let refused = |asked| async move { links.create(&page(), &asked).await.err() };
        assert_eq!(
            refused(settings("owner", "anyone")).await,
            Some(LinkError::Invalid(NOT_A_LEVEL))
        );
        assert_eq!(
            refused(settings("read", "everyone")).await,
            Some(LinkError::Invalid(NOT_A_SCOPE))
        );
        let mut empty = settings("read", "anyone");
        empty.password = Some(String::new());
        assert_eq!(refused(empty).await, Some(LinkError::Invalid(BAD_PASSWORD)));
        let change: LinkChanges =
            serde_json::from_value(json!({ "password": "x".repeat(257) })).unwrap();
        assert_eq!(
            links.update(&page(), ID, &change).await.err(),
            Some(LinkError::Invalid(BAD_PASSWORD))
        );
        assert!(lock(&owner.heard).is_empty());
    }

    #[test]
    fn a_password_of_one_to_256_characters_is_taken() {
        for length in [1, 256] {
            assert_eq!(
                checked_settings(None, None, Some(&"é".repeat(length))),
                Ok(())
            );
        }
        for length in [0, 257] {
            assert!(checked_settings(None, None, Some(&"é".repeat(length))).is_err());
        }
    }

    #[test]
    fn only_a_hex_link_id_names_a_kept_address() {
        assert_eq!(checked_id(ID), Ok(ID));
        assert!(checked_id(&"a".repeat(64)).is_ok());
        for odd in ["", "../device-token", "abc/def", "ABCDEFG", &"a".repeat(65)] {
            assert_eq!(
                checked_id(odd),
                Err(LinkError::Invalid(NOT_A_LINK)),
                "{odd}"
            );
        }
    }

    #[test]
    fn a_new_slug_keeps_the_code_and_the_address_base() {
        assert_eq!(
            with_slug("https://x.example/s/old-k7Hq2mXa9P", "new").as_deref(),
            Some("https://x.example/s/new-k7Hq2mXa9P")
        );
        assert_eq!(
            with_slug("https://x.example/s/k7Hq2mXa9P", "").as_deref(),
            Some("https://x.example/s/k7Hq2mXa9P")
        );
        assert_eq!(with_slug("https://x.example/s/short", "new"), None);
        assert_eq!(with_slug("https://x.example/k7Hq2mXa9P", "new"), None);
    }

    #[test]
    fn link_addresses_are_kept_apart_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let addresses = FileAddresses {
            data_dir: dir.path().to_path_buf(),
        };
        addresses.of("aa").save(URL).unwrap();
        addresses.of("bb").save(FRESH).unwrap();
        addresses.of("aa").clear().unwrap();
        assert_eq!(addresses.of("aa").load().unwrap(), None);
        assert_eq!(addresses.of("bb").load().unwrap().as_deref(), Some(FRESH));
    }
}
