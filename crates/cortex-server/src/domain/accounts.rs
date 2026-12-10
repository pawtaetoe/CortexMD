// Password sign-in (docs/06 §3): the first admin set up from the app, signing in with email
// and password, and joining or resetting a password with an invite or reset code. Each ends
// with a new device token. Passwords are hashed off the async threads and before any
// transaction, and never logged.

use std::sync::Arc;

use thiserror::Error;
use vault_core::VaultError;

use crate::domain::directory::{Directory, DirectoryError, NewAdmin, Paired};
use crate::domain::passwords::{
    MAX_PASSWORD_CHARS, PasswordError, PasswordRule, Passwords, check_account_password,
};

#[derive(Debug, Error)]
pub enum AccountError {
    #[error(transparent)]
    Weak(#[from] PasswordRule),
    // Too many password checks are waiting.
    #[error("too many password checks at once")]
    Busy,
    #[error("couldn't finish signing in: {0}")]
    Failed(String),
    #[error(transparent)]
    Directory(#[from] DirectoryError),
}

impl From<PasswordError> for AccountError {
    fn from(error: PasswordError) -> Self {
        match error {
            PasswordError::Busy => Self::Busy,
            PasswordError::Failed(error) => Self::Failed(error),
        }
    }
}

pub type AccountResult<T> = Result<T, AccountError>;

// What the app sends to set up the first admin.
pub struct AdminSignUp {
    pub name: String,
    pub email: String,
    pub password: String,
    pub device_name: String,
}

// Makes the first admin with their password and this device, while the server has no users.
pub async fn set_up(
    directory: Arc<Directory>,
    passwords: &Passwords,
    admin: AdminSignUp,
    create_vault: impl FnOnce(&str) -> Result<(), VaultError> + Send + 'static,
) -> AccountResult<Paired> {
    // Asked first so a set-up server spends no hash; the transaction checks again.
    let ask = Arc::clone(&directory);
    if !blocking(move || Ok(ask.needs_admin()?)).await? {
        return Err(DirectoryError::AlreadyInitialized.into());
    }
    let AdminSignUp {
        name,
        email,
        password,
        device_name,
    } = admin;
    let password_hash = new_password_hash(passwords, password, &[&name, &email]).await?;
    blocking(move || {
        let new = NewAdmin {
            name: &name,
            email: &email,
            password_hash: &password_hash,
            device_name: &device_name,
        };
        Ok(directory.set_up_admin(&new, create_vault)?)
    })
    .await
}

// A device token for the account at `email` when `password` is theirs. An unknown address,
// a wrong password and an account without one all fail alike, in about the same time.
pub async fn log_in(
    directory: Arc<Directory>,
    passwords: &Passwords,
    email: String,
    password: String,
    device_name: String,
) -> AccountResult<Paired> {
    // No account password is this long, so it isn't worth hashing.
    if password.chars().count() > MAX_PASSWORD_CHARS {
        return Err(DirectoryError::WrongPassword.into());
    }
    let lookup = Arc::clone(&directory);
    let found = blocking(move || Ok(lookup.password_of(&email)?)).await?;
    let Some((user_id, stored)) = found else {
        passwords.verify_absent(password).await?;
        return Err(DirectoryError::WrongPassword.into());
    };
    if !passwords.verify(password, stored.clone()).await? {
        return Err(DirectoryError::WrongPassword.into());
    }
    blocking(move || Ok(directory.add_device(user_id, &stored, &device_name)?)).await
}

// Uses up an invite or reset `code`, setting the account's password and adding this device.
pub async fn join(
    directory: Arc<Directory>,
    passwords: &Passwords,
    code: String,
    password: String,
    device_name: String,
) -> AccountResult<Paired> {
    let password_hash = new_password_hash(passwords, password, &[]).await?;
    blocking(move || Ok(directory.join(&code, &password_hash, &device_name)?)).await
}

// Sets or resets `user`'s password, as the admin does from the CLI.
pub async fn set_password(
    directory: Arc<Directory>,
    passwords: &Passwords,
    user: String,
    password: String,
) -> AccountResult<()> {
    let account = Arc::clone(&directory);
    let name = user.clone();
    let found = blocking(move || Ok(account.user(&name)?)).await?;
    let hints = [
        found.name.as_str(),
        found.display_name.as_str(),
        found.email.as_str(),
    ];
    let password_hash = new_password_hash(passwords, password, &hints).await?;
    blocking(move || Ok(directory.set_password(&user, &password_hash)?)).await?;
    Ok(())
}

// The hash of a password someone chose, once it meets the rules; `hints` are the account's
// own details, which make a password easy to guess.
pub async fn new_password_hash(
    passwords: &Passwords,
    password: String,
    hints: &[&str],
) -> AccountResult<String> {
    check_account_password(&password, hints)?;
    Ok(passwords.hash(password).await?)
}

// Runs blocking directory `work` off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AccountResult<T> + Send + 'static,
) -> AccountResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| AccountError::Failed(error.to_string()))?
}
