// `cortexmd://join?server=<url>&code=<code>` links (docs/06 §3): invites and sign-in links
// that pair this device. Opened from another app (a deep link, desktop and Android) or pasted
// into Settings, a link only fills in the Join sheet; nothing pairs until the user confirms.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;
use url::Url;
use vault_core::ErrorCode;

use crate::commands::{CommandError, CommandResult};
use crate::server_link::checked_url;
use crate::{AppState, lock};

const SCHEME: &str = "cortexmd";
const JOIN: &str = "join";
// The event the webview hears when a link arrived; it then takes it with `take_join_link`.
const JOIN_LINK: &str = "join-link";
// Pairing codes are 10 Crockford characters with a dash; anything far longer isn't one.
const MAX_CODE_LEN: usize = 64;

const NOT_A_LINK: &str = "That isn’t a CortexMD invite link. It starts with cortexmd://join.";

// A link read and checked: the server's address as `checked_url` keeps it, the host to name
// it by, and the code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JoinLink {
    server: String,
    host: String,
    code: String,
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
    Ok(JoinLink { server, host, code })
}

// The link that pairs a device with `code` at the server at `server`.
pub fn build(server: &str, code: &str) -> String {
    let mut url = Url::parse(&format!("{SCHEME}://{JOIN}")).expect("the join link's base parses");
    url.query_pairs_mut()
        .append_pair("server", server)
        .append_pair("code", code);
    url.into()
}

// The last link opened from another app, until the webview takes it.
#[derive(Default)]
pub struct PendingJoin(Mutex<Option<Result<JoinLink, &'static str>>>);

// Listens for links opened from other apps, and takes one the app was started with. Each
// brings the window forward and tells the webview.
pub fn listen(app: &AppHandle) {
    // Installed packages register the scheme; an AppImage or a dev build does it here.
    #[cfg(target_os = "linux")]
    if cfg!(debug_assertions) || app.env().appimage.is_some() {
        register(app);
    }
    #[cfg(windows)]
    if cfg!(debug_assertions) {
        register(app);
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        if let Some(url) = event.urls().last() {
            arrived(&handle, url.as_str());
        }
    });
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            if let Some(url) = urls.last() {
                arrived(app, url.as_str());
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("Couldn't read the link CortexMD was opened with: {error}"),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn register(app: &AppHandle) {
    if let Err(error) = app.deep_link().register_all() {
        eprintln!("cortexmd:// links won't open CortexMD: {error}");
    }
}

fn arrived(app: &AppHandle, text: &str) {
    let link = read(text);
    if let Err(why) = &link {
        eprintln!("Opened with a link that can't be used: {why}");
    }
    *lock(&app.state::<AppState>().join.0) = Some(link);
    show_window(app);
    let _ = app.emit(JOIN_LINK, ());
}

// Brings the main window to the front, as a link or a second launch asks for it.
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

// The link opened from another app, once: null when none waits; rejects saying why a link
// that arrived can't be used.
#[tauri::command]
pub fn take_join_link(state: State<'_, AppState>) -> CommandResult<Option<JoinLink>> {
    match lock(&state.join.0).take() {
        None => Ok(None),
        Some(Ok(link)) => Ok(Some(link)),
        Some(Err(why)) => Err(CommandError::new(ErrorCode::PathInvalid, why)),
    }
}

// A link pasted into Settings, read as an opened one is.
#[tauri::command]
pub fn read_join_link(link: String) -> CommandResult<JoinLink> {
    read(&link).map_err(|why| CommandError::new(ErrorCode::PathInvalid, why))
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
            }
        );
        let tunnel = read("cortexmd://join?code=K&server=http://100.64.0.2:8080").unwrap();
        assert_eq!(tunnel.host, "100.64.0.2:8080");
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
