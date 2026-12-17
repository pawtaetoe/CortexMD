// `cortexmd://join?server=<url>&code=<code>` links (docs/06 §3): invites, and password-reset
// links (`&reset=1`), which set a password and sign this device in, and device links
// (`&device=1`) from another of the user's devices, which sign in without one. Opened from
// another app (a deep link, desktop and Android) or pasted into Settings, a link only fills in
// the Join sheet; nothing changes until the user confirms.

use std::sync::Mutex;

use serde::Serialize;
use url::Url;
use vault_core::ErrorCode;

use crate::commands::{CommandError, CommandResult};
use crate::events::emit;
use crate::server_link::checked_url;
use crate::{App, lock};

const SCHEME: &str = "cortexmd";
const JOIN: &str = "join";
// The event the window hears when a link arrived; it then takes it with `take_join_link`.
const JOIN_LINK: &str = "join-link";
// Codes are 10 Crockford characters with a dash; anything far longer isn't one.
const MAX_CODE_LEN: usize = 64;

const NOT_A_LINK: &str = "That isn’t a CortexMD invite link. It starts with cortexmd://join.";

// A link read and checked: the server's address as `checked_url` keeps it, the host to name
// it by, the code, whether it resets a forgotten password rather than invites, and whether it
// adds a device of a signed-in user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JoinLink {
    server: String,
    host: String,
    code: String,
    reset: bool,
    device: bool,
}

// The link `text` names, or why it can't be used, in words for the user. A server that isn't
// HTTPS is refused unless it is a private tunnel's, as when typed.
pub fn read(text: &str) -> Result<JoinLink, &'static str> {
    let url = Url::parse(text.trim()).map_err(|_| NOT_A_LINK)?;
    if url.scheme() != SCHEME || url.host_str() != Some(JOIN) {
        return Err(NOT_A_LINK);
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.trim().to_owned())
    };
    let (Some(server), Some(code)) = (value("server"), value("code")) else {
        return Err(NOT_A_LINK);
    };
    let plain_code = !code.is_empty()
        && code.len() <= MAX_CODE_LEN
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if !plain_code {
        return Err(NOT_A_LINK);
    }
    let server = checked_url(&server)?;
    let host = Url::parse(&server)
        .ok()
        .and_then(|url| {
            let host = url.host_str()?.to_owned();
            Some(
                url.port()
                    .map_or(host.clone(), |port| format!("{host}:{port}")),
            )
        })
        .unwrap_or_else(|| server.clone());
    let flag = |name: &str| value(name).as_deref() == Some("1");
    Ok(JoinLink {
        server,
        host,
        code,
        reset: flag("reset"),
        device: flag("device"),
    })
}

// The invite link for `code` at the server at `server`.
pub fn build(server: &str, code: &str) -> String {
    base(server, code).into()
}

// The link that adds a device with the device `code` at the server at `server`.
pub fn build_device(server: &str, code: &str) -> String {
    let mut url = base(server, code);
    url.query_pairs_mut().append_pair("device", "1");
    url.into()
}

fn base(server: &str, code: &str) -> Url {
    let mut url = Url::parse(&format!("{SCHEME}://{JOIN}")).expect("the join link's base parses");
    url.query_pairs_mut()
        .append_pair("server", server)
        .append_pair("code", code);
    url
}

// The last link opened from another app, until the webview takes it.
#[derive(Default)]
pub struct PendingJoin(Mutex<Option<Result<JoinLink, &'static str>>>);

// A link pasted into Settings, read as an opened one is.
pub fn read_join_link(link: String) -> CommandResult<JoinLink> {
    read(&link).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
}

impl App {
    // A link opened from another app: kept until the window takes it, then the window hears
    // of it.
    pub fn join_link_arrived(&self, text: &str) {
        let link = read(text);
        if let Err(why) = &link {
            eprintln!("Opened with a link that can't be used: {why}");
        }
        *lock(&self.join.0) = Some(link);
        emit(self.sink.as_ref(), JOIN_LINK, ());
    }

    // The link opened from another app, once: null when none waits; rejects saying why a
    // link that arrived can't be used.
    pub fn take_join_link(&self) -> CommandResult<Option<JoinLink>> {
        match lock(&self.join.0).take() {
            None => Ok(None),
            Some(Ok(link)) => Ok(Some(link)),
            Some(Err(why)) => Err(CommandError::new(ErrorCode::PathInvalid, why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_link::NOT_HTTPS;

    #[test]
    fn a_link_names_its_server_and_code() {
        let link =
            read(" cortexmd://join?server=https%3A%2F%2Fnotes.example.com%2F&code=ABCDE-FGHIJ ")
                .unwrap();
        assert_eq!(
            link,
            JoinLink {
                server: "https://notes.example.com".into(),
                host: "notes.example.com".into(),
                code: "ABCDE-FGHIJ".into(),
                reset: false,
                device: false,
            }
        );
        let tunnel = read("cortexmd://join?code=K&server=http://100.64.0.2:8080").unwrap();
        assert_eq!(tunnel.host, "100.64.0.2:8080");
    }

    #[test]
    fn a_reset_link_says_so() {
        let reset = |text: &str| read(text).unwrap().reset;
        assert!(reset(
            "cortexmd://join?server=https%3A%2F%2Fa.example.com&code=ABCDE-FGHIJ&reset=1"
        ));
        assert!(!reset(
            "cortexmd://join?server=https%3A%2F%2Fa.example.com&code=ABCDE-FGHIJ&reset=0"
        ));
        assert!(!reset(&build("https://a.example.com", "ABCDE-FGHIJ")));
    }

    #[test]
    fn a_device_link_says_so_and_reads_back() {
        let text = build_device("https://notes.example.com", "ABCDE-FGHJK");
        assert_eq!(
            text,
            "cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code=ABCDE-FGHJK&device=1"
        );
        let link = read(&text).unwrap();
        assert!(link.device);
        assert!(!link.reset);
        assert_eq!(link.code, "ABCDE-FGHJK");
        assert!(
            !read(&build("https://notes.example.com", "ABCDE-FGHJK"))
                .unwrap()
                .device
        );
    }

    #[test]
    fn built_links_read_back() {
        let text = build("https://notes.example.com/cortex", "ABCDE-FGHIJ");
        assert!(text.starts_with("cortexmd://join?server=https%3A%2F%2F"));
        let link = read(&text).unwrap();
        assert_eq!(link.server, "https://notes.example.com/cortex");
        assert_eq!(link.code, "ABCDE-FGHIJ");
    }

    #[test]
    fn other_links_are_refused_saying_why() {
        assert_eq!(
            read("cortexmd://join?server=http://notes.example.com&code=ABCDE"),
            Err(NOT_HTTPS)
        );
        for odd in [
            "https://notes.example.com/join?code=ABCDE",
            "cortexmd://pair?server=https://a.example.com&code=ABCDE",
            "cortexmd://join?server=https://a.example.com",
            "cortexmd://join?code=ABCDE",
            "cortexmd://join?server=https://a.example.com&code=",
            "cortexmd://join?server=https://a.example.com&code=AB%20CD",
            "not a link",
        ] {
            assert_eq!(read(odd), Err(NOT_A_LINK), "{odd}");
        }
        let long = format!(
            "cortexmd://join?server=https://a.example.com&code={}",
            "A".repeat(MAX_CODE_LEN + 1)
        );
        assert_eq!(read(&long), Err(NOT_A_LINK));
    }
}
