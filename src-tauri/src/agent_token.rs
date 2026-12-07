// The local MCP endpoint's bearer token (docs/02 §6): 256 random bits, kept in the OS
// credential store, or in memory for the session when there is none.

use std::fmt::Write;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use subtle::ConstantTimeEq;

const TOKEN_BYTES: usize = 32;
const KEYRING_SERVICE: &str = "CortexMD";
const KEYRING_USER: &str = "mcp-token";

// Where the token is kept between launches.
pub trait SecretStore: Send + Sync {
    // None when no token was kept yet.
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, token: &str) -> Result<(), String>;
}

// Windows Credential Manager or the Linux Secret Service, one entry per secret. Calls may
// wait on the OS (an unlock prompt), so they run off the async runtime.
pub struct Keyring {
    user: &'static str,
}

impl Keyring {
    pub const AGENT: Keyring = Keyring { user: KEYRING_USER };
    // The Server side's device token (docs/02 §1, Device Tokens).
    pub const DEVICE: Keyring = Keyring {
        user: "server-device-token",
    };

    fn entry(&self) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, self.user)
    }
}

impl SecretStore for Keyring {
    fn load(&self) -> Result<Option<String>, String> {
        match self.entry().and_then(|entry| entry.get_password()) {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn save(&self, token: &str) -> Result<(), String> {
        self.entry()
            .and_then(|entry| entry.set_password(token))
            .map_err(|error| error.to_string())
    }
}

// The token requests must carry, and whether it outlives this session.
#[derive(Clone, Debug, Default)]
struct Token {
    value: String,
    saved: bool,
}

// The current token, shared by the endpoint's guard and the Settings commands; a new one
// takes effect on the next request.
#[derive(Clone, Default)]
pub struct AgentToken {
    current: Arc<RwLock<Token>>,
}

impl AgentToken {
    // The kept token, or a new one kept if the store allows. Failing that, a new one for this
    // session only; the error is logged and Settings says the token will change.
    pub fn load(&self, store: &dyn SecretStore) {
        let kept = match store.load() {
            Ok(Some(value)) if is_token(&value) => Token { value, saved: true },
            Ok(_) => fresh(store),
            Err(error) => {
                eprintln!(
                    "The credential store is unavailable, so the agent token lasts this session only: {error}"
                );
                Token {
                    value: random_token(),
                    saved: false,
                }
            }
        };
        self.set(kept);
    }

    // Replaces the token; agents holding the old one are refused from now on.
    pub fn renew(&self, store: &dyn SecretStore) {
        self.set(fresh(store));
    }

    pub fn value(&self) -> String {
        self.read().value.clone()
    }

    pub fn saved(&self) -> bool {
        self.read().saved
    }

    // Whether `offered` is the token, compared in constant time. Nothing matches before one
    // is loaded.
    pub fn matches(&self, offered: &str) -> bool {
        let current = self.read();
        !current.value.is_empty() && bool::from(current.value.as_bytes().ct_eq(offered.as_bytes()))
    }

    // A token is replaced whole, so a panic elsewhere never leaves it half-changed.
    fn read(&self) -> RwLockReadGuard<'_, Token> {
        self.current.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, token: Token) {
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = token;
    }
}

// A new token, saved if the store takes it.
fn fresh(store: &dyn SecretStore) -> Token {
    let value = random_token();
    let saved = store
        .save(&value)
        .inspect_err(|error| {
            eprintln!("Couldn't keep the agent token in the credential store, so it lasts this session only: {error}");
        })
        .is_ok();
    Token { value, saved }
}

// 256 random bits as 64 lowercase hex characters.
fn random_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("the OS random source failed");
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

fn is_token(value: &str) -> bool {
    value.len() == TOKEN_BYTES * 2 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use super::*;

    // A credential store in memory; `available: false` acts as a headless Linux session.
    pub(crate) struct MemoryStore {
        pub(crate) kept: Mutex<Option<String>>,
        pub(crate) available: bool,
    }

    impl MemoryStore {
        pub(crate) fn new(available: bool) -> Self {
            Self {
                kept: Mutex::new(None),
                available,
            }
        }
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, String> {
            if !self.available {
                return Err("no Secret Service".to_owned());
            }
            Ok(self.kept.lock().unwrap().clone())
        }

        fn save(&self, token: &str) -> Result<(), String> {
            if !self.available {
                return Err("no Secret Service".to_owned());
            }
            *self.kept.lock().unwrap() = Some(token.to_owned());
            Ok(())
        }
    }

    #[test]
    fn the_first_token_is_kept_and_read_back_on_the_next_launch() {
        let store = MemoryStore::new(true);
        let token = AgentToken::default();
        token.load(&store);
        assert!(token.saved());
        assert!(is_token(&token.value()));
        assert_eq!(store.kept.lock().unwrap().as_deref(), Some(&*token.value()));

        let next_launch = AgentToken::default();
        next_launch.load(&store);
        assert_eq!(next_launch.value(), token.value());
    }

    #[test]
    fn without_a_credential_store_the_token_lasts_the_session() {
        let store = MemoryStore::new(false);
        let token = AgentToken::default();
        token.load(&store);
        assert!(!token.saved());
        assert!(is_token(&token.value()));
        assert!(token.matches(&token.value()));
    }

    #[test]
    fn a_damaged_kept_token_is_replaced() {
        let store = MemoryStore::new(true);
        *store.kept.lock().unwrap() = Some("short".to_owned());
        let token = AgentToken::default();
        token.load(&store);
        assert_ne!(token.value(), "short");
        assert!(is_token(&token.value()));
    }

    #[test]
    fn a_new_token_refuses_the_old_one() {
        let store = MemoryStore::new(true);
        let token = AgentToken::default();
        token.load(&store);
        let old = token.value();
        token.renew(&store);
        assert!(!token.matches(&old));
        assert!(token.matches(&token.value()));
        assert_eq!(store.kept.lock().unwrap().as_deref(), Some(&*token.value()));
    }

    #[test]
    fn nothing_matches_before_a_token_is_loaded() {
        let token = AgentToken::default();
        assert!(!token.matches(""));
    }
}
