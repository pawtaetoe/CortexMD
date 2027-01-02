// Invite and password-reset email (docs/06 §3): short plain text with the join link and how
// long it works. Sent over SMTP with TLS; the codes and links in them are never logged.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use thiserror::Error;

use crate::config::SmtpConfig;
use crate::db::users::UserRow;

// SMTP's port for TLS from the first byte; any other port upgrades with STARTTLS.
const IMPLICIT_TLS_PORT: u16 = 465;
// Each SMTP command waits at most this long, so a dead mail server can't hold an invite.
const SMTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Error)]
pub enum MailError {
    // Names no address, so logging it logs none.
    #[error("an address isn't one mail can go to")]
    Address,
    #[error("couldn't send the email: {0}")]
    Send(String),
}

// One plain-text email.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub body: String,
}

// Where email goes out: SMTP when serving, a recorder in tests.
pub trait Mailer: Send + Sync {
    fn send(&self, email: Email) -> BoxFuture<'_, Result<(), MailError>>;
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    pub fn new(config: &SmtpConfig) -> Result<Self, MailError> {
        let from = config.from.parse().map_err(|_| MailError::Address)?;
        let builder = if config.port == IMPLICIT_TLS_PORT {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)
        }
        .map_err(|error| MailError::Send(error.to_string()))?
        .port(config.port)
        .timeout(Some(SMTP_TIMEOUT));
        let builder = match &config.credentials {
            Some((user, password)) => {
                builder.credentials(Credentials::new(user.clone(), password.clone()))
            }
            None => builder,
        };
        Ok(Self {
            transport: builder.build(),
            from,
        })
    }
}

impl Mailer for SmtpMailer {
    fn send(&self, email: Email) -> BoxFuture<'_, Result<(), MailError>> {
        Box::pin(async move {
            let to: Mailbox = email.to.parse().map_err(|_| MailError::Address)?;
            let message = Message::builder()
                .from(self.from.clone())
                .to(to)
                .subject(email.subject)
                .header(ContentType::TEXT_PLAIN)
                .body(email.body)
                .map_err(|error| MailError::Send(error.to_string()))?;
            self.transport
                .send(message)
                .await
                .map(drop)
                .map_err(|error| MailError::Send(error.to_string()))
        })
    }
}

// The server's mail: a mailer and the address emailed links point to.
pub struct Mail {
    mailer: Arc<dyn Mailer>,
    server_url: String,
}

impl Mail {
    pub fn new(mailer: Arc<dyn Mailer>, server_url: String) -> Self {
        Self { mailer, server_url }
    }

    // Emails `user` their invite link for `code`, valid 7 days.
    pub async fn invite(&self, user: &UserRow, code: &str) -> Result<(), MailError> {
        let link = join_link(&self.server_url, code);
        let body = format!(
            "Hi {name},\n\n\
            You're invited to the CortexMD server at {server}. Open this link on a device \
            with CortexMD to join and choose your password:\n\n\
            {link}\n\n\
            If it doesn't open CortexMD, paste it into the address field in Settings → Account.\n\n\
            The link works once, within 7 days.\n",
            name = user.display_name,
            server = self.server_url,
        );
        self.mailer
            .send(Email {
                to: user.email.clone(),
                subject: "Your invite to CortexMD".to_owned(),
                body,
            })
            .await
    }

    // Tells `user`, who already has an account, that `by` added them to `space`.
    pub async fn added_to_space(
        &self,
        user: &UserRow,
        space: &str,
        by: &str,
    ) -> Result<(), MailError> {
        let body = format!(
            "Hi {name},\n\n\
            {by} added you to the space \u{201c}{space}\u{201d} on the CortexMD server at \
            {server}. It appears under Spaces in CortexMD the next time it syncs.\n",
            name = user.display_name,
            server = self.server_url,
        );
        self.mailer
            .send(Email {
                to: user.email.clone(),
                subject: format!("You were added to \u{201c}{space}\u{201d}"),
                body,
            })
            .await
    }

    // Emails `user` a link for `code` that sets a new password, valid 15 minutes.
    pub async fn sign_in(&self, user: &UserRow, code: &str) -> Result<(), MailError> {
        let link = reset_link(&self.server_url, code);
        let body = format!(
            "Hi {name},\n\n\
            To reset your CortexMD password, open this link on a device with CortexMD and \
            choose a new password:\n\n\
            {link}\n\n\
            It works once, within 15 minutes, and signs that device in. Links in earlier \
            reset emails no longer work. If you didn't ask to reset your password, ignore \
            this email; your password stays as it is.\n",
            name = user.display_name,
        );
        self.mailer
            .send(Email {
                to: user.email.clone(),
                subject: "Reset your CortexMD password".to_owned(),
                body,
            })
            .await
    }
}

// `cortexmd://join?server=<url>&code=<code>`, which the app opens to join and choose a
// password (docs/06 §3).
pub fn join_link(server_url: &str, code: &str) -> String {
    format!(
        "cortexmd://join?server={}&code={}",
        query_value(server_url),
        query_value(code),
    )
}

// A join link marked `reset=1`, so the app asks for a new password.
pub fn reset_link(server_url: &str, code: &str) -> String {
    format!("{}&reset=1", join_link(server_url, code))
}

// Percent-encodes everything but RFC 3986 unreserved characters.
fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_links_encode_the_server_address() {
        assert_eq!(
            join_link("https://notes.example.com:8443/x", "ABCDE-FGHJK"),
            "cortexmd://join?server=https%3A%2F%2Fnotes.example.com%3A8443%2Fx&code=ABCDE-FGHJK",
        );
        assert_eq!(
            reset_link("https://notes.example.com", "ABCDE-FGHJK"),
            "cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code=ABCDE-FGHJK&reset=1",
        );
    }

    #[test]
    fn smtp_needs_a_valid_from_address() {
        let config = SmtpConfig {
            host: "smtp.example.com".to_owned(),
            port: 587,
            credentials: None,
            from: "not an address".to_owned(),
        };
        assert!(matches!(SmtpMailer::new(&config), Err(MailError::Address)));
        let named = SmtpConfig {
            from: "CortexMD <notes@example.com>".to_owned(),
            ..config
        };
        assert!(SmtpMailer::new(&named).is_ok());
    }
}
