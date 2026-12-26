// Argon2id password hashing for account passwords and public-link passwords (docs/06 §3,
// §10), and the rules an account password meets. Hashing runs on the blocking pool, at most
// 2 at a time with a short queue, so a flood of sign-ins can't exhaust memory. Passwords are
// never logged.

use std::sync::Arc;

use argon2::{Algorithm, Argon2, Params, Version};
use subtle::ConstantTimeEq;
use thiserror::Error;
use tokio::sync::Semaphore;

use crate::domain::secrets::random_hex;

// Longer passwords are refused, so hashing one stays cheap.
pub const MAX_PASSWORD_CHARS: usize = 256;
// An account password's shortest length.
pub const MIN_ACCOUNT_PASSWORD_CHARS: usize = 8;
// Argon2id with 64 MiB, 3 passes and 1 lane (docs/06 §10, Password).
const ARGON2_MEMORY_KIB: u32 = 64 * 1024;
const ARGON2_PASSES: u32 = 3;
const ARGON2_LANES: u32 = 1;
const ARGON2_SALT_BYTES: usize = 16;
const ARGON2_OUTPUT_BYTES: usize = 32;
// Hashed in place of a missing account's password, so it costs a real check's time.
const ABSENT_SALT: &str = "00000000000000000000000000000000";
// At most 2 checks at once; this many more wait, and the rest are turned away.
const PASSWORD_CHECKS: usize = 2;
const PASSWORD_QUEUE: usize = 8;

// A password hash or check couldn't run now.
#[derive(Debug, PartialEq, Eq)]
pub enum PasswordError {
    // The queue of checks waiting is full.
    Busy,
    Failed(String),
}

// Why an account password can't be used, in words for people.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PasswordRule {
    #[error("Use at least 8 characters for the password.")]
    TooShort,
    #[error("Use at most 256 characters for the password.")]
    TooLong,
    #[error("That password is easy to guess. Try a longer one, such as a few unrelated words.")]
    TooEasy,
}

// Whether `password` may guard an account: 8 to 256 characters and zxcvbn 2 or more, judged
// against `hints` such as the account's name and email.
pub fn check_account_password(password: &str, hints: &[&str]) -> Result<(), PasswordRule> {
    let chars = password.chars().count();
    if chars < MIN_ACCOUNT_PASSWORD_CHARS {
        return Err(PasswordRule::TooShort);
    }
    if chars > MAX_PASSWORD_CHARS {
        return Err(PasswordRule::TooLong);
    }
    if zxcvbn::zxcvbn(password, hints).score() < zxcvbn::Score::Two {
        return Err(PasswordRule::TooEasy);
    }
    Ok(())
}

pub struct Passwords {
    memory_kib: u32,
    passes: u32,
    permits: Arc<Semaphore>,
    // One for each check running or queued.
    places: Arc<Semaphore>,
}

impl Default for Passwords {
    fn default() -> Self {
        Self::with_cost(ARGON2_MEMORY_KIB, ARGON2_PASSES)
    }
}

impl Passwords {
    // Hashing at another cost, for tests; a stored hash names the cost it was made with.
    pub fn with_cost(memory_kib: u32, passes: u32) -> Self {
        Self {
            memory_kib,
            passes,
            permits: Arc::new(Semaphore::new(PASSWORD_CHECKS)),
            places: Arc::new(Semaphore::new(PASSWORD_CHECKS + PASSWORD_QUEUE)),
        }
    }

    // `argon2id$m=<kib>,t=<passes>,p=1$<salt hex>$<hash hex>`.
    pub async fn hash(&self, password: String) -> Result<String, PasswordError> {
        let salt = random_hex(ARGON2_SALT_BYTES)
            .map_err(|error| PasswordError::Failed(error.to_string()))?;
        let (memory, passes) = (self.memory_kib, self.passes);
        let digest = self
            .run(move || argon2id(&password, &salt, memory, passes).map(|digest| (salt, digest)))
            .await?;
        let (salt, digest) = digest;
        Ok(format!(
            "argon2id$m={memory},t={passes},p={ARGON2_LANES}${salt}${digest}"
        ))
    }

    // Whether `password` matches `stored`, compared in constant time.
    pub async fn verify(&self, password: String, stored: String) -> Result<bool, PasswordError> {
        let Some((memory, passes, salt, expected)) = parse_hash(&stored) else {
            return Err(PasswordError::Failed(
                "a stored password hash is damaged".into(),
            ));
        };
        let digest = self
            .run(move || argon2id(&password, &salt, memory, passes))
            .await?;
        Ok(digest.as_bytes().ct_eq(expected.as_bytes()).into())
    }

    // A check against no hash, which never matches; it takes as long as `verify`, so an
    // unknown account answers like a wrong password.
    pub async fn verify_absent(&self, password: String) -> Result<bool, PasswordError> {
        let (memory, passes) = (self.memory_kib, self.passes);
        self.run(move || argon2id(&password, ABSENT_SALT, memory, passes))
            .await?;
        Ok(false)
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, PasswordError> + Send + 'static,
    ) -> Result<T, PasswordError> {
        let place = Arc::clone(&self.places)
            .try_acquire_owned()
            .map_err(|_| PasswordError::Busy)?;
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|error| PasswordError::Failed(error.to_string()))?;
        tokio::task::spawn_blocking(move || {
            // Held by the work, which runs to its end even when nobody waits for it.
            let _held = (place, permit);
            work()
        })
        .await
        .unwrap_or_else(|error| Err(PasswordError::Failed(error.to_string())))
    }
}

fn argon2id(password: &str, salt: &str, memory: u32, passes: u32) -> Result<String, PasswordError> {
    let failed = |error: argon2::Error| PasswordError::Failed(error.to_string());
    let params =
        Params::new(memory, passes, ARGON2_LANES, Some(ARGON2_OUTPUT_BYTES)).map_err(failed)?;
    let mut out = [0_u8; ARGON2_OUTPUT_BYTES];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt.as_bytes(), &mut out)
        .map_err(failed)?;
    Ok(out.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn parse_hash(stored: &str) -> Option<(u32, u32, String, String)> {
    let mut parts = stored.split('$');
    if parts.next()? != "argon2id" {
        return None;
    }
    let mut memory = None;
    let mut passes = None;
    for setting in parts.next()?.split(',') {
        match setting.split_once('=')? {
            ("m", value) => memory = value.parse().ok(),
            ("t", value) => passes = value.parse().ok(),
            _ => {}
        }
    }
    let salt = parts.next()?.to_owned();
    let digest = parts.next()?.to_owned();
    Some((memory?, passes?, salt, digest))
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, mpsc};

    use futures_util::FutureExt;
    use futures_util::future::join_all;

    use super::*;

    #[tokio::test]
    async fn a_password_matches_only_its_own_hash() {
        let passwords = Passwords::with_cost(8, 1);
        let stored = passwords.hash("open sesame".to_owned()).await.unwrap();
        assert!(stored.starts_with("argon2id$m=8,t=1,p=1$"), "{stored}");
        assert!(!stored.contains("open sesame"));
        assert_eq!(
            passwords
                .verify("open sesame".to_owned(), stored.clone())
                .await,
            Ok(true)
        );
        assert_eq!(
            passwords.verify("open sesame!".to_owned(), stored).await,
            Ok(false)
        );
        assert_eq!(
            passwords.verify_absent("open sesame".to_owned()).await,
            Ok(false)
        );
    }

    #[tokio::test]
    async fn a_damaged_hash_is_an_error_not_a_match() {
        let passwords = Passwords::with_cost(8, 1);
        let damaged = passwords
            .verify("open sesame".to_owned(), "bcrypt$x".to_owned())
            .await;
        assert!(matches!(damaged, Err(PasswordError::Failed(_))));
    }

    #[tokio::test]
    async fn an_abandoned_check_counts_until_its_work_ends() {
        let passwords = Passwords::with_cost(8, 1);
        let quick = || passwords.verify_absent(String::new()).boxed();
        let (finish, finished) = mpsc::channel::<()>();
        let finished = Arc::new(Mutex::new(finished));
        for _ in 0..PASSWORD_CHECKS {
            let finished = Arc::clone(&finished);
            let work = move || {
                // Ends once `finish` is dropped.
                finished.lock().unwrap().recv().ok();
                Ok(())
            };
            assert_eq!(passwords.run(work).now_or_never(), None);
        }
        let mut queued: Vec<_> = (0..PASSWORD_QUEUE).map(|_| quick()).collect();
        for check in &mut queued {
            assert_eq!(check.now_or_never(), None);
        }
        assert_eq!(quick().await, Err(PasswordError::Busy));
        drop(finish);
        for answer in join_all(queued).await {
            assert_eq!(answer, Ok(false));
        }
        let full = (0..PASSWORD_CHECKS + PASSWORD_QUEUE).map(|_| quick());
        for answer in join_all(full).await {
            assert_eq!(answer, Ok(false));
        }
    }

    #[test]
    fn the_default_cost_is_the_documented_one() {
        let passwords = Passwords::default();
        assert_eq!((passwords.memory_kib, passwords.passes), (65_536, 3));
    }

    #[test]
    fn account_passwords_are_8_to_256_characters_and_not_easy_to_guess() {
        let strong = "violet kettle orbit";
        assert_eq!(check_account_password(strong, &[]), Ok(()));
        // 7 and 8 characters, each side of the shortest.
        assert_eq!(
            check_account_password("Xq7#mZ2", &[]),
            Err(PasswordRule::TooShort)
        );
        assert_eq!(check_account_password("Xq7#mZ2!", &[]), Ok(()));
        // 256 and 257 characters, each side of the longest.
        let long = "Xq7#mZ2!".repeat(32);
        assert_eq!(check_account_password(&long, &[]), Ok(()));
        assert_eq!(
            check_account_password(&format!("{long}a"), &[]),
            Err(PasswordRule::TooLong)
        );
        assert_eq!(
            check_account_password("password", &[]),
            Err(PasswordRule::TooEasy)
        );
        // Counted in characters, not bytes.
        assert_eq!(
            check_account_password("éééé", &[]),
            Err(PasswordRule::TooShort)
        );
    }

    #[test]
    fn a_password_made_of_the_accounts_own_details_is_easy_to_guess() {
        let password = "alicesmith1990";
        assert_eq!(check_account_password(password, &[]), Ok(()));
        assert_eq!(
            check_account_password(password, &["alicesmith1990@example.com", "alicesmith1990"]),
            Err(PasswordRule::TooEasy)
        );
    }
}
