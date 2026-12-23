// The web view's shell and assets (docs/02 §1, Public Link Surface; docs/06 §10, Preview).
// The shell is the same content-free page for every link, locked or not: the title and
// Open Graph tags carry the page's title and opening words only with Show preview on, and
// it never reads the session cookie. A link that no longer works gets the plain shell with
// `404`, the same bytes whether it was revoked, expired or never existed. Assets are flat,
// content-hashed files, the only responses a browser may cache.

use std::io;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use vault_core::Envelope;

use super::{SHELL_CSP, Use, open, public_links};
use crate::domain::shares;
use crate::http::AppState;

const SHELL: &str = "webview.html";
// Characters of the page's opening words a preview shows.
const PREVIEW_CHARS: usize = 150;
// Sends requests to other websites without cookies, in browsers that know it. The page's
// workers must carry it too, or the page may not start them.
const EMBEDDER: (&str, &str) = ("cross-origin-embedder-policy", "credentialless");
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

// `GET /s/<link>` and `/s/<link>/`.
pub async fn shell(
    State(state): State<AppState>,
    Path(segment): Path<String>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let Ok(links) = public_links(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(page) = read_shell(&links.webview).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let opened = match open(&state, &segment, (&headers, socket, &uri), Use::Counted).await {
        Ok(opened) => opened,
        Err(answer) if answer.status() == StatusCode::NOT_FOUND => return no_longer_works(page),
        Err(answer) => return answer,
    };
    let link = opened.link;
    // A suspended link resumes here once its page is back; a preview reads the page.
    if link.active && !link.show_preview {
        return html(StatusCode::OK, page);
    }
    let directory = Arc::clone(&state.directory);
    let granting = link.clone();
    let Ok(grant) = tokio::task::spawn_blocking(move || directory.link_grant(&granting)).await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (Ok(grant), Some(hosted)) = (grant, state.vaults.get_or_open(&link.vault_id).await) else {
        return no_longer_works(page);
    };
    let preview = shares::with_view(&state.directory, &hosted, grant, |vault, view| {
        let projection = view.projection();
        let title = projection.project(&view.title);
        let root = vault_core::VaultPath::parse(&view.scope.root()).ok()?;
        let (bytes, _) = vault.read(&root).ok()?;
        let seen = projection.project(&String::from_utf8_lossy(&bytes));
        Some((title, opening_words(Envelope::split(&seen).body)))
    })
    .await;
    match preview {
        Ok(Some(preview)) if link.show_preview => match preview {
            Some((title, words)) => html(StatusCode::OK, with_preview(&page, &title, &words)),
            None => html(StatusCode::OK, page),
        },
        Ok(Some(_)) => html(StatusCode::OK, page),
        Ok(None) | Err(_) => no_longer_works(page),
    }
}

// A built file of the web view, read off the async threads.
async fn read_file(path: PathBuf) -> io::Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || std::fs::read(path))
        .await
        .map_err(io::Error::other)?
}

async fn read_shell(webview: &FsPath) -> Option<String> {
    match read_file(webview.join(SHELL)).await {
        Ok(page) => Some(String::from_utf8_lossy(&page).into_owned()),
        Err(error) => {
            tracing::error!(%error, "Can't read the web view's shell");
            None
        }
    }
}

fn html(status: StatusCode, page: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, SHELL_CSP),
        ],
        [EMBEDDER],
        page,
    )
        .into_response()
}

// The plain shell with `404`, which then shows "This link no longer works".
fn no_longer_works(page: String) -> Response {
    html(StatusCode::NOT_FOUND, page)
}

// The page's first words as plain text: hidden links dropped, visible ones by their alias
// or name, Markdown marks and line breaks gone.
fn opening_words(body: &str) -> String {
    let mut text = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("[[") {
        text.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            rest = after;
            break;
        };
        let inner = &after[..end];
        if !inner.starts_with('?') {
            let shown = match inner.split_once('|') {
                Some((_, alias)) => alias,
                None => inner.rsplit('/').next().unwrap_or(inner),
            };
            text.push_str(shown);
        }
        rest = &after[end + 2..];
    }
    text.push_str(rest);
    let plain: String = text
        .chars()
        .map(|c| match c {
            '#' | '*' | '_' | '`' | '>' | '!' | '[' | ']' | '~' => ' ',
            c => c,
        })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(PREVIEW_CHARS).collect()
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

// The shell with `title` in its `<title>` and `og:title`, and `words` as `og:description`.
fn with_preview(page: &str, title: &str, words: &str) -> String {
    let (title, words) = (escape(title), escape(words));
    let mut page = replace_between(page, "<title>", "</title>", &title);
    let og = r#"<meta property="og:title" content=""#;
    if let Some(start) = page.find(og) {
        let content = start + og.len();
        if let Some(end) = page[content..].find('"') {
            page.replace_range(content..content + end, &title);
            let tag_end = page[content..].find('>').map(|at| content + at + 1);
            if let Some(tag_end) = tag_end {
                let description =
                    format!(r#"<meta property="og:description" content="{words}" />"#);
                page.insert_str(tag_end, &description);
            }
        }
    }
    page
}

fn replace_between(page: &str, open: &str, close: &str, with: &str) -> String {
    let Some(start) = page.find(open).map(|at| at + open.len()) else {
        return page.to_owned();
    };
    let Some(end) = page[start..].find(close).map(|at| start + at) else {
        return page.to_owned();
    };
    format!("{}{with}{}", &page[..start], &page[end..])
}

// `GET /s/_assets/<file>`: a flat built file of the web view, cached for good.
pub async fn asset(State(state): State<AppState>, Path(file): Path<String>) -> Response {
    let safe = !file.is_empty()
        && !file.starts_with('.')
        && file != SHELL
        && file
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let Ok(links) = public_links(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !safe {
        return StatusCode::NOT_FOUND.into_response();
    }
    match read_file(links.webview.join(&file)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, content_type(&file)),
                (header::CACHE_CONTROL, IMMUTABLE),
            ],
            [EMBEDDER],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

fn content_type(file: &str) -> &'static str {
    match file.rsplit_once('.').map(|(_, ext)| ext) {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL_PAGE: &str = "<html><head><title>Shared page · CortexMD</title>\
        <meta property=\"og:title\" content=\"Shared page · CortexMD\" /></head></html>";

    #[test]
    fn opening_words_drop_hidden_links_and_marks() {
        let body = "# Plan\n\nPay is [[?abc123]] and see [[work/acme/notes|the notes]] or \
                    [[work/acme/plan]].\n\n**Bold** `code`";
        assert_eq!(
            opening_words(body),
            "Plan Pay is and see the notes or plan. Bold code"
        );
        assert_eq!(opening_words(&"word ".repeat(100)).chars().count(), 150);
    }

    #[test]
    fn the_codec_module_is_served_as_wasm() {
        // Browsers compile it while it downloads only with this type.
        assert_eq!(content_type("md_codec_bg-Ab12.wasm"), "application/wasm");
        assert_eq!(
            content_type("webview-Ab12.js"),
            "text/javascript; charset=utf-8"
        );
    }

    #[test]
    fn a_preview_fills_the_title_and_open_graph_escaped() {
        let page = with_preview(SHELL_PAGE, "A <b> & \"c\"", "Hello");
        assert!(page.contains("<title>A &lt;b&gt; &amp; &quot;c&quot;</title>"));
        assert!(page.contains(
            "<meta property=\"og:title\" content=\"A &lt;b&gt; &amp; &quot;c&quot;\" />\
             <meta property=\"og:description\" content=\"Hello\" />"
        ));
    }
}
