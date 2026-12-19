// The GitHub Admin tier in the app (docs/04 §2, §5): the admin token, kept apart from the work
// token, and admin calls made straight against GitHub with it. Nothing is queued or kept in
// github.db; on mobile every call waits for the unlock gate.

use std::sync::{Arc, Mutex};

use github_sync::{Admin, AdminError, AdminResult};
use serde::Serialize;
use tokio::runtime::Handle;

use crate::github::{
    ApiFactory, NOT_A_TOKEN, TokenState, looks_like_token, now, replace_kept, same_token,
};
use crate::github_admin_gate::UnlockGate;
use crate::lock;
use crate::secret_store::SecretStore;

const REFUSED_TOKEN: &str =
    "GitHub refused that token. Copy it again from GitHub’s Developer settings.";

// What Settings and the admin tab show; never the token itself.
// - `login`: once GitHub confirmed the token.
// - `locked`: admin calls wait for an unlock; always false on desktop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminInfo {
    pub token: TokenState,
    pub login: Option<String>,
    pub locked: bool,
}

// Why an admin call didn't reach GitHub, or how GitHub answered.
#[derive(Debug, PartialEq, Eq)]
pub enum AdminFailure {
    NoToken,
    Locked,
    Api(AdminError),
    // The client couldn't be made, or the call's thread failed.
    Failed(String),
}

// The token in memory only; no `Debug`, so it can't be printed by accident.
#[derive(Default)]
struct AdminToken {
    value: Option<String>,
    saved: bool,
    login: Option<String>,
}

pub struct GitHubAdmin {
    store: Arc<dyn SecretStore>,
    connect: ApiFactory,
    runtime: Handle,
    gate: UnlockGate,
    token: Mutex<AdminToken>,
}

impl GitHubAdmin {
    pub fn new(
        store: Arc<dyn SecretStore>,
        connect: ApiFactory,
        gate: UnlockGate,
        runtime: Handle,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            connect,
            runtime,
            gate,
            token: Mutex::new(AdminToken::default()),
        })
    }

    // At launch: the token from the credential store, then GitHub's word on whose it is.
    pub fn launch(self: &Arc<Self>) {
        let admin = Arc::clone(self);
        self.runtime.spawn(async move {
            let store = Arc::clone(&admin.store);
            match admin.runtime.spawn_blocking(move || store.load()).await {
                Ok(Ok(Some(value))) => {
                    *lock(&admin.token) = AdminToken {
                        value: Some(value),
                        saved: true,
                        login: None,
                    };
                    // Offline or refused, `login` stays unknown until the token is set again.
                    if let Err(failure) = admin.confirm().await {
                        eprintln!("GitHub didn't confirm the admin token: {failure:?}");
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => eprintln!("Couldn't read the GitHub admin token: {error}"),
                Err(error) => eprintln!("Couldn't read the GitHub admin token: {error}"),
            }
        });
    }

    pub fn info(&self) -> AdminInfo {
        let token = lock(&self.token);
        AdminInfo {
            token: match (&token.value, token.saved) {
                (None, _) => TokenState::None,
                (Some(_), true) => TokenState::Saved,
                (Some(_), false) => TokenState::Session,
            },
            login: token.login.clone(),
            locked: self.gate.locked(),
        }
    }

    // Whether `token` is the admin token, so it is never also kept as the work token.
    pub fn holds_token(&self, token: &str) -> bool {
        same_token(lock(&self.token).value.as_deref(), token)
    }

    // Keeps `token` in the credential store (this session only if it refuses), then asks
    // GitHub whose it is; one GitHub refuses is forgotten. `Err` never names the token; a
    // saved token the store can neither replace nor forget stays in use.
    pub async fn set_token(&self, token: &str) -> Result<AdminInfo, String> {
        let token = token.trim().to_owned();
        if !looks_like_token(&token) {
            return Err(NOT_A_TOKEN.to_owned());
        }
        let had_saved = lock(&self.token).saved;
        let saved = replace_kept(
            &self.runtime,
            &self.store,
            &token,
            had_saved,
            "GitHub admin",
        )
        .await?;
        *lock(&self.token) = AdminToken {
            value: Some(token),
            saved,
            login: None,
        };
        let confirmed = self.confirm().await;
        if matches!(confirmed, Err(AdminFailure::Api(AdminError::BadToken))) {
            self.remove_token().await?;
            return Err(REFUSED_TOKEN.to_owned());
        }
        Ok(self.info())
    }

    // Forgets the token here and in the credential store.
    pub async fn remove_token(&self) -> Result<AdminInfo, String> {
        let store = Arc::clone(&self.store);
        self.runtime
            .spawn_blocking(move || store.clear())
            .await
            .map_err(|error| error.to_string())
            .and_then(|cleared| cleared)?;
        *lock(&self.token) = AdminToken::default();
        Ok(self.info())
    }

    // Records an unlock that just succeeded; when it lapses, in unix seconds.
    pub fn unlock(&self) -> i64 {
        self.gate.unlock()
    }

    // Runs `work` against GitHub with the admin token, off the async runtime.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Admin) -> AdminResult<T> + Send + 'static,
    ) -> Result<T, AdminFailure> {
        if self.gate.locked() {
            return Err(AdminFailure::Locked);
        }
        self.call(work).await
    }

    // The same as `run`, past the gate: confirming the token is no admin change.
    async fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Admin) -> AdminResult<T> + Send + 'static,
    ) -> Result<T, AdminFailure> {
        let token = lock(&self.token)
            .value
            .clone()
            .ok_or(AdminFailure::NoToken)?;
        let connect = Arc::clone(&self.connect);
        self.runtime
            .spawn_blocking(move || {
                let api = connect(&token).map_err(AdminFailure::Failed)?;
                work(&Admin::new(api.as_ref(), now())).map_err(AdminFailure::Api)
            })
            .await
            .map_err(|error| AdminFailure::Failed(error.to_string()))?
    }

    // Asks GitHub whose the token is and keeps the answer; offline, `login` stays unknown.
    async fn confirm(&self) -> Result<(), AdminFailure> {
        let login = self.call(|admin| admin.login()).await?;
        lock(&self.token).login = Some(login);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use github_sync::FixtureApi;
    use serde_json::json;

    use super::*;
    use crate::agent_token::tests::MemoryStore;

    const TOKEN: &str = "ghp_ADMIN0123456789abcdefghijklmnopqrstuv";
    const OTHER_TOKEN: &str = "ghp_ADMINzyxwvutsrqponmlkjihgfedcba987654";
    const START: i64 = 1_765_000_000;

    struct Setup {
        store: Arc<MemoryStore>,
        api: FixtureApi,
        now: Arc<AtomicI64>,
        admin: Arc<GitHubAdmin>,
    }

    // `phone`: the unlock gate applies, as on Android and iOS.
    fn setup(phone: bool) -> Setup {
        let store = Arc::new(MemoryStore::new(true));
        let api = FixtureApi::new();
        let given = api.clone();
        let connect: ApiFactory = Arc::new(move |_| Ok(Box::new(given.clone()) as Box<_>));
        let now = Arc::new(AtomicI64::new(START));
        let clock = Arc::clone(&now);
        let gate = UnlockGate::new(phone, Arc::new(move || clock.load(Ordering::SeqCst)));
        let admin = GitHubAdmin::new(
            Arc::clone(&store) as Arc<dyn SecretStore>,
            connect,
            gate,
            Handle::current(),
        );
        Setup {
            store,
            api,
            now,
            admin,
        }
    }

    fn answer_user(api: &FixtureApi, status: u16, body: serde_json::Value) {
        let exchange = json!([{ "method": "GET", "path": "/user", "response": { "status": status, "body": body } }]);
        api.push_json(&exchange.to_string()).unwrap();
    }

    fn answer_environments(api: &FixtureApi) {
        let exchange = json!([{
            "method": "GET",
            "path": "/repos/o/r/environments?per_page=100&page=1",
            "response": { "status": 200, "body": { "environments": [{ "name": "prod" }] } },
        }]);
        api.push_json(&exchange.to_string()).unwrap();
    }

    fn environments(admin: &Admin) -> AdminResult<Vec<String>> {
        admin.environments(&github_sync::RepoName::parse("o/r").unwrap())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_token_admin_calls_say_so_and_reach_nothing() {
        let setup = setup(false);
        assert_eq!(setup.admin.info().token, TokenState::None);
        let failed = setup.admin.run(environments).await;
        assert_eq!(failed, Err(AdminFailure::NoToken));
        assert!(setup.api.requests().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_token_is_kept_only_in_the_store_and_github_names_its_user() {
        let setup = setup(false);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        let info = setup.admin.set_token(&format!(" {TOKEN}\n")).await.unwrap();
        assert_eq!(
            info,
            AdminInfo {
                token: TokenState::Saved,
                login: Some("ana".to_owned()),
                locked: false,
            }
        );
        assert_eq!(setup.store.kept.lock().unwrap().as_deref(), Some(TOKEN));
        assert!(!serde_json::to_string(&info).unwrap().contains(TOKEN));
        assert!(!format!("{info:?}").contains(TOKEN));
        assert!(setup.admin.holds_token(TOKEN));
        assert!(!setup.admin.holds_token("ghp_other"));

        let info = setup.admin.remove_token().await.unwrap();
        assert_eq!(info.token, TokenState::None);
        assert_eq!(info.login, None);
        assert_eq!(*setup.store.kept.lock().unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_token_github_refuses_is_forgotten_and_the_error_never_names_it() {
        let setup = setup(false);
        answer_user(&setup.api, 401, json!({ "message": "Bad credentials" }));
        let refused = setup.admin.set_token(TOKEN).await.unwrap_err();
        assert_eq!(refused, REFUSED_TOKEN);
        assert_eq!(setup.admin.info().token, TokenState::None);
        assert_eq!(*setup.store.kept.lock().unwrap(), None);

        let junk = setup.admin.set_token("two words").await.unwrap_err();
        assert_eq!(junk, NOT_A_TOKEN);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_replacing_token_the_store_refuses_forgets_the_saved_one() {
        let setup = setup(false);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        setup.admin.set_token(TOKEN).await.unwrap();
        setup.store.refuse_saves.store(true, Ordering::SeqCst);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        let info = setup.admin.set_token(OTHER_TOKEN).await.unwrap();
        assert_eq!(info.token, TokenState::Session);
        assert!(setup.admin.holds_token(OTHER_TOKEN));
        assert_eq!(*setup.store.kept.lock().unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_saved_token_the_store_can_neither_replace_nor_forget_stays_in_use() {
        let setup = setup(false);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        setup.admin.set_token(TOKEN).await.unwrap();
        setup.store.available.store(false, Ordering::SeqCst);
        assert!(setup.admin.set_token(OTHER_TOKEN).await.is_err());
        assert!(setup.admin.holds_token(TOKEN));
        assert_eq!(setup.admin.info().token, TokenState::Saved);
        assert_eq!(setup.store.kept.lock().unwrap().as_deref(), Some(TOKEN));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn offline_the_token_is_kept_and_its_user_stays_unknown() {
        let setup = setup(false);
        let dropped = json!([{ "method": "GET", "path": "/user", "network_error": "timed out" }]);
        setup.api.push_json(&dropped.to_string()).unwrap();
        let info = setup.admin.set_token(TOKEN).await.unwrap();
        assert_eq!(info.token, TokenState::Saved);
        assert_eq!(info.login, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_a_phone_admin_calls_wait_for_an_unlock_that_lasts_five_minutes() {
        let setup = setup(true);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        let info = setup.admin.set_token(TOKEN).await.unwrap();
        assert!(info.locked);
        let sent = setup.api.requests().len();

        assert_eq!(
            setup.admin.run(environments).await,
            Err(AdminFailure::Locked)
        );
        assert_eq!(setup.api.requests().len(), sent);

        assert_eq!(setup.admin.unlock(), START + 300);
        assert!(!setup.admin.info().locked);
        answer_environments(&setup.api);
        let listed = setup.admin.run(environments).await.unwrap();
        assert_eq!(listed, vec!["prod".to_owned()]);

        setup.now.store(START + 300, Ordering::SeqCst);
        assert!(setup.admin.info().locked);
        assert_eq!(
            setup.admin.run(environments).await,
            Err(AdminFailure::Locked)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn desktop_admin_calls_need_no_unlock() {
        let setup = setup(false);
        answer_user(&setup.api, 200, json!({ "login": "ana" }));
        setup.admin.set_token(TOKEN).await.unwrap();
        answer_environments(&setup.api);
        assert!(setup.admin.run(environments).await.is_ok());
    }
}
