// The local MCP endpoint's bearer token (docs/02 §6): 256 random bits, kept in the OS
// credential store, or in memory for the session when there is none.

use std::fmt::Write;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use subtle::ConstantTimeEq;

use crate::secret_store::{SecretStore, replace};

const TOKEN_BYTES: usize = 32;

// The token requests must carry, whether it outlives this session, and whether the store
// may still hold an earlier one that a restart would bring back.
#[derive(Clone, Debug, Default)]
struct Token {
    value: String,
    saved: bool,
    old_kept: bool,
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
            Ok(Some(value)) if is_token(&value) => Token {
                value,
                saved: true,
                old_kept: false,
            },
            // Nothing kept, or a damaged token, which never matches.
            Ok(_) => fresh(store).0,
            Err(error) => {
                eprintln!(
                    "The credential store is unavailable, so the agent token lasts this session only: {error}"
                );
                Token {
                    value: random_token(),
                    ..Token::default()
                }
            }
        };
        self.set(kept);
    }

    // Replaces the token; agents holding the old one are refused from now on. `Err` when the
    // store could neither take the new one nor forget the old, which a restart would restore.
    pub fn renew(&self, store: &dyn SecretStore) -> Result<(), String> {
        let old_kept = {
            let current = self.read();
            current.saved || current.old_kept
        };
        let (mut token, replaced) = fresh(store);
        let result = match replaced {
            Err(error) if old_kept => {
                token.old_kept = true;
                Err(error)
            }
            _ => Ok(()),
        };
        self.set(token);
        result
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

// A new token, saved if the store takes it, else with the store cleared. `Err` when the
// clear failed too.
fn fresh(store: &dyn SecretStore) -> (Token, Result<(), String>) {
    let value = random_token();
    let replaced = replace(store, &value);
    let saved = matches!(replaced, Ok(true));
    let token = Token {
        value,
        saved,
        old_kept: false,
    };
    (token, replaced.map(drop))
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
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    // A credential store in memory; `available: false` acts as a headless Linux session, and
    // `refuse_saves` as a store that fails to write but can still delete.
    pub(crate) struct MemoryStore {
        pub(crate) kept: Mutex<Option<String>>,
        pub(crate) available: AtomicBool,
        pub(crate) refuse_saves: AtomicBool,
    }

    impl MemoryStore {
        pub(crate) fn new(available: bool) -> Self {
            Self {
                kept: Mutex::new(None),
                available: AtomicBool::new(available),
                refuse_saves: AtomicBool::new(false),
            }
        }

        fn reachable(&self) -> Result<(), String> {
            if self.available.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err("no Secret Service".to_owned())
            }
        }
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, String> {
            self.reachable()?;
            Ok(self.kept.lock().unwrap().clone())
        }

        fn save(&self, token: &str) -> Result<(), String> {
            self.reachable()?;
            if self.refuse_saves.load(Ordering::SeqCst) {
                return Err("write refused".to_owned());
            }
            *self.kept.lock().unwrap() = Some(token.to_owned());
            Ok(())
        }

        fn clear(&self) -> Result<(), String> {
            self.reachable()?;
            *self.kept.lock().unwrap() = None;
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
        token.renew(&store).unwrap();
        assert!(!token.matches(&old));
        assert!(token.matches(&token.value()));
        assert_eq!(store.kept.lock().unwrap().as_deref(), Some(&*token.value()));
    }

    #[test]
    fn a_new_token_the_store_refuses_still_forgets_the_old_one() {
        let store = MemoryStore::new(true);
        let token = AgentToken::default();
        token.load(&store);
        let old = token.value();
        store.refuse_saves.store(true, Ordering::SeqCst);
        token.renew(&store).unwrap();
        assert!(!token.saved());
        assert!(!token.matches(&old));
        assert_eq!(*store.kept.lock().unwrap(), None);

        let next_launch = AgentToken::default();
        store.refuse_saves.store(false, Ordering::SeqCst);
        next_launch.load(&store);
        assert_ne!(next_launch.value(), old);
        assert_ne!(next_launch.value(), token.value());
    }

    #[test]
    fn a_store_that_keeps_the_old_token_is_reported_until_it_is_replaced() {
        let store = MemoryStore::new(true);
        let token = AgentToken::default();
        token.load(&store);
        let old = token.value();
        store.available.store(false, Ordering::SeqCst);
        assert!(token.renew(&store).is_err());
        assert!(!token.saved());
        assert!(!token.matches(&old));
        assert!(token.renew(&store).is_err());

        store.available.store(true, Ordering::SeqCst);
        token.renew(&store).unwrap();
        assert!(token.saved());
        assert_eq!(store.kept.lock().unwrap().as_deref(), Some(&*token.value()));
    }

    #[test]
    fn a_session_only_token_renews_without_a_store() {
        let store = MemoryStore::new(false);
        let token = AgentToken::default();
        token.load(&store);
        let old = token.value();
        token.renew(&store).unwrap();
        assert!(!token.matches(&old));
    }

    #[test]
    fn nothing_matches_before_a_token_is_loaded() {
        let token = AgentToken::default();
        assert!(!token.matches(""));
    }
}
