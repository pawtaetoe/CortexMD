// Public page links (docs/06 §10, Public Links and Web View; docs/02 §1, Public Link
// Surface; docs/05 §5, the `/s/` rows of the access matrix): the owner's routes, and what
// anyone holding a link reaches on the public listener.
mod common;

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header, request};
use common::{
    ADMIN, ASSET, PASSWORD_QUEUE, PUBLIC_URL, SHELL, TestServer, bytes, drop_while_queued,
    hold_all_but_one_check, hold_password_checks, id_line, slow_frontmatter, until_queue_full,
};
use cortex_server::db::ServerDb;
use cortex_server::domain::client_ip::IpKey;
use cortex_server::domain::links::{LinkChange, LinkLevel};
use futures_util::stream::{self, FuturesUnordered, StreamExt};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use vault_core::{Actor, ActorKind, RevHash, VaultPath};

const VAULTS: &str = "/api/v1/vaults";
const ACME: &str = "work/acme.md";
const ACME_TEXT: &str = "# Acme\n\nThe plan is ready.\n\nPay: [[work/hr/salary|see pay]]\n\nNotes: [[work/acme/notes]]\n";
const IP: &str = "203.0.113.9";
const STRONG: &str = "correct horse battery staple";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nsame bytes";
const PNG_BYTES: i64 = 18;
// What may be uploaded through one link: 500 MB.
const UPLOAD_LIMIT: i64 = 500_000_000;

struct Setup {
    server: TestServer,
    alice: String,
    vault: String,
}

// Alice's vault with a client page, a sub-page and a page outside it.
async fn setup() -> Setup {
    let server = TestServer::with_links(&[], None).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let vault = server.admin.vault_id.clone();
    for (path, text) in [
        (ACME, ACME_TEXT),
        ("work/acme/notes.md", "# Notes\n\nBack to [[work/acme]].\n"),
        ("work/hr/salary.md", "# Salary\n\nSecret numbers.\n"),
    ] {
        server.write(path, text.as_bytes(), ActorKind::Human).await;
    }
    Setup {
        server,
        alice,
        vault,
    }
}

async fn owner(s: &Setup, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let response = s.server.call(method, uri, Some(&s.alice), body).await;
    let status = response.status();
    let body = bytes(response).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn links_uri(s: &Setup, path: &str) -> String {
    format!("{VAULTS}/{}/links?path={path}", s.vault)
}

// A new link on ACME made with `settings`: the link and its `<link>` segment.
async fn make_link(s: &Setup, settings: Value) -> (Value, String) {
    let (status, body) = owner(s, Method::POST, &links_uri(s, ACME), Some(settings)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let url = body["url"].as_str().unwrap();
    let segment = url
        .strip_prefix(&format!("{PUBLIC_URL}/s/"))
        .unwrap()
        .to_owned();
    (body["link"].clone(), segment)
}

async fn change_link(s: &Setup, id: &Value, settings: Value) -> (StatusCode, Value) {
    let uri = format!("{}&id={}", links_uri(s, ACME), id.as_str().unwrap());
    owner(s, Method::PATCH, &uri, Some(settings)).await
}

fn request(
    method: Method,
    uri: &str,
    ip: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("cf-connecting-ip", ip);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let body = match body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    request.body(body).unwrap()
}

// A public request's status, headers and body.
async fn public(
    s: &Setup,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    public_from(s, IP, method, uri, cookie, body).await
}

async fn public_from(
    s: &Setup,
    ip: &str,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = s
        .server
        .send_public(request(method, uri, ip, cookie, body))
        .await;
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, bytes(response).await)
}

async fn get_json(s: &Setup, uri: &str, cookie: Option<&str>) -> (StatusCode, Value) {
    let (status, _, body) = public(s, Method::GET, uri, cookie, None).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn send_json(s: &Setup, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, body) = public(s, method, uri, None, Some(body)).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn owner_text(s: &Setup, path: &str) -> String {
    std::fs::read_to_string(s.server.data.vault_root(&s.vault).join(path)).unwrap()
}

#[tokio::test]
async fn the_owner_makes_lists_changes_and_revokes_links() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read" })).await;
    assert!(segment.starts_with("acme-") && segment.len() == "acme-".len() + 10);
    assert_eq!(link["level"], "read");
    assert_eq!(link["password"], false);
    // The full address is never listed again, and a page below shows the link inherited.
    let (_, listed) = owner(&s, Method::GET, &links_uri(&s, ACME), None).await;
    assert_eq!(listed["available"], true);
    assert_eq!(listed["links"][0]["id"], link["id"]);
    assert!(!listed.to_string().contains(&segment[5..]), "{listed}");
    let (_, below) = owner(&s, Method::GET, &links_uri(&s, "work/acme/notes.md"), None).await;
    assert_eq!(below["links"][0]["via"]["path"], ACME);
    // Counts in Shared pages and in a move's impact.
    let (_, pages) = owner(
        &s,
        Method::GET,
        &format!("{VAULTS}/{}/shared-pages", s.vault),
        None,
    )
    .await;
    assert_eq!(pages, json!([{ "path": ACME, "people": 0, "links": 1 }]));
    let impact = format!(
        "{VAULTS}/{}/shares/impact?path=work/acme/notes.md&to=work/hr/salary.md",
        s.vault
    );
    let (_, impact) = owner(&s, Method::GET, &impact, None).await;
    assert_eq!(impact["links"], 1);
    let impact = format!("{VAULTS}/{}/shares/impact?path={ACME}&to=local", s.vault);
    let (_, impact) = owner(&s, Method::GET, &impact, None).await;
    assert_eq!(impact["links"], 1);

    // A custom name needs a strong password (or invited people) and can't look like a code.
    let (status, _) = change_link(&s, &link["id"], json!({ "name": "acme-plan" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = change_link(
        &s,
        &link["id"],
        json!({ "name": "acme-plan", "password": "password1" }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = change_link(
        &s,
        &link["id"],
        json!({ "name": "abcdefghij", "password": STRONG }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, changed) = change_link(
        &s,
        &link["id"],
        json!({ "name": "acme-plan", "password": STRONG }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["link"]["name"], "acme-plan");
    assert!(changed.get("url").is_none());

    // A new code ends the old address.
    let (status, renewed) = change_link(&s, &link["id"], json!({ "newCode": true })).await;
    assert_eq!(status, StatusCode::OK);
    let fresh = renewed["url"].as_str().unwrap();
    assert!(!fresh.ends_with(&segment));
    let (status, _, _) = public(
        &s,
        Method::GET,
        &format!("/s/{segment}/api/tree"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let uri = format!(
        "{}&id={}",
        links_uri(&s, ACME),
        link["id"].as_str().unwrap()
    );
    let (status, _) = owner(&s, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, listed) = owner(&s, Method::GET, &links_uri(&s, ACME), None).await;
    assert_eq!(listed["links"], json!([]));
}

#[tokio::test]
async fn a_badly_formed_request_is_refused_before_its_link_is_looked_up() {
    let s = setup().await;
    let (status, _, body) = public(&s, Method::GET, "/s/nope/api/page", None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("query string"));
    // The address is read before the query.
    let (status, _, body) = public(&s, Method::GET, "/s/%FF/api/page", None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).starts_with("Invalid URL"));
}

#[tokio::test]
async fn links_stay_off_until_the_admin_turns_them_on() {
    let server = TestServer::start(&[], common::idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    server
        .write(ACME, ACME_TEXT.as_bytes(), ActorKind::Human)
        .await;
    let uri = format!("{VAULTS}/{}/links?path={ACME}", server.admin.vault_id);
    let response = server
        .call(
            Method::POST,
            &uri,
            Some(&alice),
            Some(json!({ "level": "read" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let listed = common::json(server.get(&uri, Some(&alice)).await).await;
    assert_eq!(listed, json!({ "available": false, "links": [] }));
}

#[tokio::test]
async fn the_shell_is_content_free_and_carries_the_public_headers() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read" })).await;
    for uri in [format!("/s/{segment}"), format!("/s/{segment}/")] {
        let (status, headers, body) = public(&s, Method::GET, &uri, None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(String::from_utf8(body).unwrap(), SHELL);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers["x-robots-tag"], "noindex, nofollow");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        // WASM may compile; JavaScript may not be evaluated or inlined.
        assert!(
            csp.contains("script-src 'self' 'wasm-unsafe-eval';")
                && !csp.contains("'unsafe-eval'")
                && !csp.contains("script-src 'self' 'unsafe-inline'"),
            "{csp}"
        );
        // No other website, whatever a note holds.
        assert_eq!(
            csp,
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
             style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; \
             frame-ancestors 'none'; form-action 'self'"
        );
        assert_eq!(headers[header::X_DNS_PREFETCH_CONTROL], "off");
        assert!(headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    }
    // Assets are the only cacheable answers; nothing else in the folder is reachable.
    let (status, headers, body) =
        public(&s, Method::GET, &format!("/s/_assets/{ASSET}"), None, None).await;
    assert_eq!(
        (status, body.as_slice()),
        (StatusCode::OK, b"export {};".as_slice())
    );
    assert_eq!(
        headers[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    for uri in [
        format!("/s/_assets/{ASSET}"),
        format!("/s/{segment}/api/tree"),
    ] {
        let (_, headers, _) = public(&s, Method::GET, &uri, None, None).await;
        let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(!csp.contains("img-src"), "{uri}: {csp}");
        assert!(csp.contains("frame-ancestors 'none'"), "{uri}: {csp}");
    }
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );
    for asked in ["webview.html", "..%2Fserver.db", ".hidden", "nope.js"] {
        let (status, _, _) =
            public(&s, Method::GET, &format!("/s/_assets/{asked}"), None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{asked}");
    }
    let (status, _, body) = public(&s, Method::GET, "/robots.txt", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("Disallow: /"));
}

#[tokio::test]
async fn the_public_listener_mounts_no_api_or_mcp() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read" })).await;
    for uri in [
        "/api/v1/vaults".to_owned(),
        "/api/v1/me".to_owned(),
        format!("/s/{segment}/changes?deletions=true"),
        "/mcp".to_owned(),
        "/healthz".to_owned(),
        format!("/s/{segment}/../../api/v1/vaults"),
        format!("/s/{segment}/api/../../api/v1/me"),
    ] {
        let response = s
            .server
            .send_public(
                Request::get(&uri)
                    .header(header::AUTHORIZATION, format!("Bearer {}", s.alice))
                    .header("cf-connecting-ip", IP)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn revoked_expired_and_unknown_links_answer_byte_for_byte_alike() {
    let s = setup().await;
    let (revoked, revoked_segment) = make_link(&s, json!({ "level": "read" })).await;
    let (expired, expired_segment) = make_link(&s, json!({ "level": "read" })).await;
    let uri = format!(
        "{}&id={}",
        links_uri(&s, ACME),
        revoked["id"].as_str().unwrap()
    );
    owner(&s, Method::DELETE, &uri, None).await;
    let (status, _) = change_link(&s, &expired["id"], json!({ "expiresAt": 1 })).await;
    assert_eq!(status, StatusCode::OK);
    let mut answers = Vec::new();
    // From one address each, as ten failed lookups a minute lock an address out.
    for (n, segment) in [
        revoked_segment.as_str(),
        expired_segment.as_str(),
        "acme-AAAAAAAAAA",
        "AAAAAAAAAA",
        "no-such-name",
    ]
    .into_iter()
    .enumerate()
    {
        let ip = format!("192.0.2.{n}");
        for route in ["/api/tree", "/api/page?path=acme.md", ""] {
            let uri = format!("/s/{segment}{route}");
            let (status, headers, body) = public_from(&s, &ip, Method::GET, &uri, None, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{segment}{route}");
            answers.push((route, headers.get(header::CONTENT_TYPE).cloned(), body));
        }
        let (status, _, body) = public_from(
            &s,
            &ip,
            Method::POST,
            &format!("/s/{segment}/unlock"),
            None,
            Some(json!({ "password": STRONG })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        answers.push(("unlock", None, body));
    }
    for route in ["/api/tree", "/api/page?path=acme.md", "", "unlock"] {
        let bodies: Vec<_> = answers.iter().filter(|(r, _, _)| *r == route).collect();
        assert!(
            bodies.windows(2).all(|pair| pair[0].2 == pair[1].2),
            "{route}"
        );
    }
    assert_eq!(answers[0].2, br#"{"code":"NOT_FOUND"}"#);
    // The shell of a link that no longer works is the plain shell, which then says so.
    assert_eq!(answers[2].2, SHELL.as_bytes());
}

#[tokio::test]
async fn a_wrong_slug_redirects_and_a_custom_name_does_not() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read" })).await;
    let code = &segment[segment.len() - 10..];
    for asked in [format!("old-title-{code}"), code.to_owned()] {
        let (status, headers, _) = public(
            &s,
            Method::GET,
            &format!("/s/{asked}/api/tree?x=1"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{asked}");
        assert_eq!(
            headers[header::LOCATION],
            format!("/s/{segment}/api/tree?x=1")
        );
    }
    change_link(
        &s,
        &link["id"],
        json!({ "name": "acme-plan", "password": STRONG }),
    )
    .await;
    let (status, _, _) = public(&s, Method::GET, "/s/acme-plan/api/tree", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = public(&s, Method::GET, "/s/Acme-Plan/api/tree", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// The only document that may reach other websites, for images alone, holds no address of one.
#[tokio::test]
async fn the_picture_frame_allows_https_images_and_nothing_else() {
    let s = setup().await;
    let mut seen = Vec::new();
    for _ in 0..2 {
        let (status, headers, body) =
            public(&s, Method::GET, "/s/_assets/picture", None, None).await;
        assert_eq!(status, StatusCode::OK);
        let body = String::from_utf8(body).unwrap();
        let nonce = body
            .split_once("<script nonce=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .unwrap()
            .0
            .to_owned();
        assert_eq!(nonce.len(), 32);
        assert!(body.contains(&format!("<style nonce=\"{nonce}\">")));
        assert!(!body.contains("{nonce}") && !body.contains("://"), "{body}");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap(),
            format!(
                "default-src 'none'; img-src https:; script-src 'nonce-{nonce}'; \
                 style-src 'nonce-{nonce}'; base-uri 'none'; form-action 'none'; \
                 frame-ancestors 'self'; sandbox allow-scripts"
            )
        );
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers["cross-origin-embedder-policy"], "credentialless");
        assert!(headers.get(header::SET_COOKIE).is_none());
        seen.push(nonce);
    }
    assert_ne!(seen[0], seen[1]);
}

#[tokio::test]
async fn show_preview_puts_only_the_title_and_opening_words_in_the_shell() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read", "showPreview": true })).await;
    let (_, _, body) = public(&s, Method::GET, &format!("/s/{segment}"), None, None).await;
    let page = String::from_utf8(body).unwrap();
    assert!(page.contains("<title>Acme</title>"), "{page}");
    assert!(
        page.contains(r#"content="Acme The plan is ready. Pay: Notes: notes""#),
        "{page}"
    );
    for never in ["salary", "see pay", "Secret", ADMIN, "Back to"] {
        assert!(!page.contains(never), "{never}: {page}");
    }
    // A password turns the preview off.
    let (status, changed) = change_link(&s, &link["id"], json!({ "password": STRONG })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["link"]["showPreview"], false);
    let (_, _, body) = public(&s, Method::GET, &format!("/s/{segment}"), None, None).await;
    assert_eq!(String::from_utf8(body).unwrap(), SHELL);
}

// The session cookie `unlock` sets, as a `Cookie` header value.
async fn unlock(s: &Setup, segment: &str, password: &str) -> (StatusCode, Option<String>) {
    let (status, headers, _) = public(
        s,
        Method::POST,
        &format!("/s/{segment}/unlock"),
        None,
        Some(json!({ "password": password })),
    )
    .await;
    let cookie = headers.get(header::SET_COOKIE).map(|value| {
        let value = value.to_str().unwrap();
        for attribute in [
            "Path=/s/",
            "HttpOnly",
            "Secure",
            "SameSite=Strict",
            "Max-Age=43200",
        ] {
            assert!(value.contains(attribute), "{value}");
        }
        value.split(';').next().unwrap().to_owned()
    });
    (status, cookie)
}

#[tokio::test]
async fn a_password_link_shows_only_the_shell_until_unlocked() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
    let tree = format!("/s/{segment}/api/tree");
    let (status, _, body) = public(&s, Method::GET, &tree, None, None).await;
    assert_eq!((status, body.len()), (StatusCode::UNAUTHORIZED, 0));
    let (status, _, body) = public(&s, Method::GET, &format!("/s/{segment}"), None, None).await;
    assert_eq!(
        (status, String::from_utf8(body).unwrap()),
        (StatusCode::OK, SHELL.to_owned())
    );
    assert_eq!(
        unlock(&s, &segment, "wrong").await,
        (StatusCode::UNAUTHORIZED, None)
    );
    let (status, cookie) = unlock(&s, &segment, STRONG).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cookie = cookie.unwrap();
    let (status, body) = get_json(&s, &tree, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // A cookie for another link opens nothing.
    let (_, other) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
    let (status, _) = get_json(&s, &format!("/s/{other}/api/tree"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // A password change ends every session.
    change_link(
        &s,
        &link["id"],
        json!({ "password": "another long passphrase here" }),
    )
    .await;
    let (status, _) = get_json(&s, &tree, Some(&cookie)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, cookie) = unlock(&s, &segment, "another long passphrase here").await;
    let cookie = cookie.unwrap();
    // Revoking ends it too, and the link answers as gone.
    let uri = format!(
        "{}&id={}",
        links_uri(&s, ACME),
        link["id"].as_str().unwrap()
    );
    owner(&s, Method::DELETE, &uri, None).await;
    let (status, body) = get_json(&s, &tree, Some(&cookie)).await;
    assert_eq!(
        (status, body),
        (StatusCode::NOT_FOUND, json!({ "code": "NOT_FOUND" }))
    );
}

// The password is checked in turn, so the owner can change the link before its session starts.
#[tokio::test]
async fn a_password_opens_a_link_only_while_it_is_the_links_own() {
    let s = setup().await;
    let links = s.server.links.as_ref().unwrap();
    let directory = &s.server.directory;
    let other = "another long passphrase here".to_owned();
    let other = links.passwords.hash(other).await.unwrap();
    for (password, tree_status) in [
        (Some((other, true)), StatusCode::UNAUTHORIZED),
        (None, StatusCode::OK),
    ] {
        let (link, segment) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
        let id = link["id"].as_str().unwrap();
        let change = LinkChange {
            password: Some(password),
            ..LinkChange::default()
        };
        let held = hold_all_but_one_check(&links.passwords).await;
        let changing = async {
            until_queue_full(&links.passwords).await;
            directory.change_link(&s.vault, id, &change).unwrap();
            drop(held);
        };
        let (unlocked, ()) = tokio::join!(unlock(&s, &segment, STRONG), changing);
        assert_eq!(unlocked, (StatusCode::UNAUTHORIZED, None));
        let (status, body) = get_json(&s, &format!("/s/{segment}/api/tree"), None).await;
        assert_eq!(status, tree_status, "{body}");
    }
}

// Runs `change` while another connection sets the link's level to comment, which commits only
// once `change` has had time to start.
fn change_during(s: &Setup, id: &str, change: impl FnOnce() + Send) {
    let mut db = ServerDb::open(&s.server.data.server_db()).unwrap();
    thread::scope(|scope| {
        let changing = db
            .in_transaction(|tx| {
                tx.execute(
                    "UPDATE share_links SET level = 'comment' WHERE link_id = ?1",
                    [id],
                )?;
                let changing = scope.spawn(change);
                thread::sleep(Duration::from_millis(300));
                Ok::<_, rusqlite::Error>(changing)
            })
            .unwrap();
        changing.join().unwrap();
    });
}

// A change that starts only after the pause keeps both as well.
#[tokio::test]
async fn changes_made_to_a_link_together_are_both_kept() {
    let s = setup().await;
    let directory = &s.server.directory;
    let key = &s.server.links.as_ref().unwrap().key;
    let level = || directory.vault_links(&s.vault).unwrap()[0].level.clone();
    let (link, _) = make_link(&s, json!({ "level": "read" })).await;
    let id = link["id"].as_str().unwrap();

    let renamed = LinkChange {
        slug: Some("plan".to_owned()),
        ..LinkChange::default()
    };
    change_during(&s, id, || {
        directory.change_link(&s.vault, id, &renamed).unwrap();
    });
    assert_eq!(level(), "comment");
    assert_eq!(directory.vault_links(&s.vault).unwrap()[0].slug, "plan");

    let read = LinkChange {
        level: Some(LinkLevel::Read),
        ..LinkChange::default()
    };
    directory.change_link(&s.vault, id, &read).unwrap();
    change_during(&s, id, || {
        directory.new_link_code(key, &s.vault, id).unwrap();
    });
    assert_eq!(level(), "comment");
}

#[tokio::test]
async fn wrong_passwords_wait_longer_each_time() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
    for _ in 0..5 {
        assert_eq!(
            unlock(&s, &segment, "wrong").await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    let (status, headers, _) = public(
        &s,
        Method::POST,
        &format!("/s/{segment}/unlock"),
        None,
        Some(json!({ "password": STRONG })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers[header::RETRY_AFTER], "1");
    s.server.clock.advance(Duration::from_secs(1));
    let (status, _) = unlock(&s, &segment, STRONG).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn wrong_passwords_count_when_the_connection_closes_first() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
    let links = s.server.links.as_ref().unwrap();
    let held = hold_password_checks(&links.passwords).await;
    let uri = format!("/s/{segment}/unlock");
    let tries = (0..PASSWORD_QUEUE).map(|_| {
        let body = json!({ "password": "wrong" });
        request(Method::POST, &uri, IP, None, Some(body))
    });
    drop_while_queued(s.server.public.as_ref().unwrap(), &links.passwords, tries).await;
    drop(held);
    let ip = IpKey::of(IP.parse().unwrap());
    let link_id = link["id"].as_str().unwrap();
    let slowed = async {
        while links.guard.may_try_password(ip, link_id).is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), slowed)
        .await
        .expect("the tries were never counted");
    let (status, _) = unlock(&s, &segment, STRONG).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn guessing_codes_locks_an_ip_out_but_never_from_a_link_it_opened() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read" })).await;
    let (_, later) = make_link(&s, json!({ "level": "read" })).await;
    let guess = |n: usize| format!("/s/acme-{n:0>10}/api/tree");
    // One host's addresses in a /64 count as one.
    let office = |n: usize| format!("2001:db8:1:2::{n:x}");
    let (status, _, _) = public_from(
        &s,
        &office(1),
        Method::GET,
        &format!("/s/{segment}/api/tree"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for n in 0..10 {
        let (status, _, _) =
            public_from(&s, &office(n + 2), Method::GET, &guess(n), None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, headers, _) =
        public_from(&s, &office(99), Method::GET, &guess(11), None, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers[header::RETRY_AFTER], "600");
    // The link it had open still works; one it hadn't, and every guess, wait.
    let (status, _, _) = public_from(
        &s,
        &office(3),
        Method::GET,
        &format!("/s/{segment}/api/tree"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = public_from(
        &s,
        &office(3),
        Method::GET,
        &format!("/s/{later}/api/tree"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Another network isn't touched, and the lockout ends.
    let (status, _, _) =
        public_from(&s, "2001:db8:1:3::1", Method::GET, &guess(12), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    s.server.clock.advance(Duration::from_secs(600));
    let (status, _, _) = public_from(
        &s,
        &office(3),
        Method::GET,
        &format!("/s/{later}/api/tree"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn requests_are_limited_per_ip() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read" })).await;
    let tree = format!("/s/{segment}/api/tree");
    for _ in 0..300 {
        let (status, _, _) = public(&s, Method::GET, &tree, None, None).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _, _) = public(&s, Method::GET, &tree, None, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = public_from(&s, "198.51.100.1", Method::GET, &tree, None, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_link_reads_only_its_subtree_on_projected_text() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read" })).await;
    let api = format!("/s/{segment}/api");
    let (status, tree) = get_json(&s, &format!("{api}/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{tree}");
    assert_eq!(
        tree,
        json!({
            "owner": ADMIN,
            "level": "read",
            "rootPath": "acme.md",
            "pages": [
                { "path": "acme.md", "title": "Acme", "icon": null, "parent": null },
                { "path": "acme/notes.md", "title": "Notes", "icon": null, "parent": "acme.md" },
            ],
        })
    );
    let (status, page) = get_json(&s, &format!("{api}/page?path=acme.md"), None).await;
    assert_eq!(status, StatusCode::OK);
    let text = page["text"].as_str().unwrap();
    assert!(
        text.contains("Pay: [[?") && !text.contains("salary") && !text.contains("see pay"),
        "{text}"
    );
    assert!(text.contains("[[acme/notes]]"), "{text}");
    assert_eq!(page["rev"].as_str().unwrap().len(), 64);
    // Hidden and missing pages answer alike.
    let mut answers = Vec::new();
    for asked in [
        "hr/salary.md",
        "../hr/salary.md",
        "acme/nope.md",
        "work/hr/salary.md",
    ] {
        let (status, _, body) = public(
            &s,
            Method::GET,
            &format!("{api}/page?path={asked}"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{asked}");
        answers.push(body);
    }
    assert!(answers.windows(2).all(|pair| pair[0] == pair[1]));
    let (_, hits) = get_json(&s, &format!("{api}/search?q=salary"), None).await;
    assert_eq!(hits, json!([]));
    let (_, hits) = get_json(&s, &format!("{api}/search?q=plan%20is%20ready"), None).await;
    assert_eq!(
        hits,
        json!([{ "path": "acme.md", "title": "Acme", "snippet": "The plan is ready." }])
    );
    let (_, linked) = get_json(&s, &format!("{api}/linked-from?path=acme.md"), None).await;
    assert_eq!(linked[0]["path"], "acme/notes.md");
    assert_eq!(linked.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn read_and_comment_links_cannot_write() {
    let s = setup().await;
    for level in ["read", "comment"] {
        let (_, segment) = make_link(&s, json!({ "level": level })).await;
        let api = format!("/s/{segment}/api");
        let (_, page) = get_json(&s, &format!("{api}/page?path=acme.md"), None).await;
        let save = json!({ "text": "Gone.\n", "rev": page["rev"] });
        for (method, uri, body) in [
            (Method::PUT, format!("{api}/page?path=acme.md"), save),
            (
                Method::POST,
                format!("{api}/page/create"),
                json!({ "parent": "acme.md", "title": "X" }),
            ),
            (
                Method::POST,
                format!("{api}/page/bin"),
                json!({ "path": "acme/notes.md" }),
            ),
            (
                Method::POST,
                format!("{api}/comments?path=acme.md"),
                json!({ "op": "resolve", "thread": "x" }),
            ),
        ] {
            let (status, body) = send_json(&s, method, &uri, body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{level} {uri}: {body}");
            assert_eq!(body["code"], "POLICY_DENIED");
        }
        let start =
            json!({ "op": "start", "anchor": "plan", "text": "?", "authorKey": "ab".repeat(16) });
        let (status, _) = send_json(
            &s,
            Method::POST,
            &format!("{api}/comments?path=acme.md"),
            start,
        )
        .await;
        let expected = match level {
            "read" => StatusCode::FORBIDDEN,
            _ => StatusCode::OK,
        };
        assert_eq!(status, expected, "{level}");
    }
    let stored = owner_text(&s, ACME);
    assert!(
        !stored.contains("Gone.") && stored.contains("[[work/acme/notes]]"),
        "{stored}"
    );
    assert!(
        s.server
            .data
            .vault_root(&s.vault)
            .join("work/acme/notes.md")
            .exists()
    );
}

#[tokio::test]
async fn a_write_link_saves_merges_and_marks_the_page_external() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let page_uri = format!("/s/{segment}/api/page?path=acme.md");
    let (_, page) = get_json(&s, &page_uri, None).await;
    let text = page["text"].as_str().unwrap();
    let edited = text.replace(
        "The plan is ready.",
        "The plan is ready, see [[acme/notes]].",
    );
    let save = json!({ "text": edited, "rev": page["rev"], "displayName": "Ann" });
    let (status, saved) = send_json(&s, Method::PUT, &page_uri, save).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let stored = owner_text(&s, ACME);
    assert!(stored.contains("see [[work/acme/notes]]."), "{stored}");
    assert!(stored.contains("[[work/hr/salary|see pay]]"), "{stored}");
    let external = s
        .server
        .vaults
        .get(&s.vault)
        .unwrap()
        .service
        .run(|vault| vault.is_external(&VaultPath::parse(ACME).unwrap()))
        .await
        .unwrap();
    assert!(external.unwrap());

    // The owner edits another line meanwhile: the save merges.
    let base = saved["rev"].clone();
    let current = owner_text(&s, ACME);
    s.server
        .write(
            ACME,
            current.replace("# Acme", "# Acme Co").as_bytes(),
            ActorKind::Human,
        )
        .await;
    let merged = saved["text"]
        .as_str()
        .unwrap()
        .replace("Notes:", "Notes here:");
    let (status, body) = send_json(
        &s,
        Method::PUT,
        &page_uri,
        json!({ "text": merged, "rev": base }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = body["text"].as_str().unwrap();
    assert!(
        text.contains("# Acme Co") && text.contains("Notes here:"),
        "{text}"
    );
    // The same line both ways can't settle: 409 with the server's text.
    let current = owner_text(&s, ACME);
    s.server
        .write(
            ACME,
            current.replace("Notes here:", "Owner notes:").as_bytes(),
            ActorKind::Human,
        )
        .await;
    let clash = text.replace("Notes here:", "Guest notes:");
    let (status, body) = send_json(
        &s,
        Method::PUT,
        &page_uri,
        json!({ "text": clash, "rev": body["rev"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");
    assert!(body["text"].as_str().unwrap().contains("Owner notes:"));
    assert!(!body["text"].as_str().unwrap().contains("salary"));
}

#[tokio::test]
async fn a_write_link_creates_and_bins_below_the_root_only() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let api = format!("/s/{segment}/api");
    let (status, made) = send_json(
        &s,
        Method::POST,
        &format!("{api}/page/create"),
        json!({ "parent": "acme.md", "title": "Plan" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    assert_eq!(made, json!({ "path": "acme/plan.md" }));
    let (status, _) = send_json(
        &s,
        Method::POST,
        &format!("{api}/page/create"),
        json!({ "parent": "hr/salary.md", "title": "X" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send_json(
        &s,
        Method::POST,
        &format!("{api}/page/bin"),
        json!({ "path": "acme.md" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send_json(
        &s,
        Method::POST,
        &format!("{api}/page/bin"),
        json!({ "path": "acme/plan.md" }),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        !s.server
            .data
            .vault_root(&s.vault)
            .join("work/acme/plan.md")
            .exists()
    );

    // Past the pages a link may make in a day, creating is refused.
    let link_id = link["id"].as_str().unwrap();
    while s.server.directory.count_link_page(link_id).unwrap() {}
    let (status, body) = send_json(
        &s,
        Method::POST,
        &format!("{api}/page/create"),
        json!({ "parent": "acme.md", "title": "More" }),
    )
    .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("POLICY_DENIED"))
    );
}

// An upload to `segment`'s guest page `page`, still without its body.
fn upload_request(segment: &str, page: &str) -> request::Builder {
    Request::post(format!("/s/{segment}/api/attachment?page={page}")).header("cf-connecting-ip", IP)
}

async fn upload(s: &Setup, segment: &str, name: Option<&str>, body: &[u8]) -> (StatusCode, Value) {
    let mut request = upload_request(segment, "acme.md");
    if let Some(name) = name {
        request = request.header("x-file-name", name);
    }
    let response = s
        .server
        .send_public(request.body(Body::from(body.to_vec())).unwrap())
        .await;
    let status = response.status();
    (
        status,
        serde_json::from_slice(&bytes(response).await).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn uploads_never_dedupe_and_files_go_out_safely() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let (status, first) = upload(&s, &segment, Some("My%20pic.png"), PNG).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (_, second) = upload(&s, &segment, None, PNG).await;
    let first = first["embed"].as_str().unwrap();
    let second = second["embed"].as_str().unwrap();
    assert!(
        first.starts_with("![[") && first.ends_with(".png|My pic.png]]"),
        "{first}"
    );
    assert!(
        second.ends_with(".png") && !second.starts_with("!"),
        "{second}"
    );
    let first_name = &first[3..first.find('|').unwrap()];
    assert_ne!(first_name, second);
    let file = |name: &str| format!("/s/{segment}/api/file?path=.attachments/{name}");
    let (status, headers, body) = public(&s, Method::GET, &file(first_name), None, None).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, PNG));
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::CONTENT_DISPOSITION], "inline");
    assert_eq!(
        headers[header::CONTENT_SECURITY_POLICY],
        "sandbox; frame-ancestors 'none'"
    );
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let (status, headers, body) = public(&s, Method::HEAD, &file(first_name), None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(headers[header::CONTENT_LENGTH], PNG.len().to_string());
    // An SVG carries its image type so an `<img>` shows it, but downloads, sandboxed, when
    // opened; anything else downloads as plain bytes.
    let embedded = async |name: &str, body: &[u8]| {
        let (_, made) = upload(&s, &segment, Some(name), body).await;
        let stored = made["embed"].as_str().unwrap().trim_start_matches("![[");
        let stored = stored.split('|').next().unwrap().to_owned();
        public(&s, Method::GET, &file(&stored), None, None).await
    };
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let (status, headers, body) = embedded("x.svg", svg).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, svg.as_slice()));
    assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml");
    let downloads = |headers: &HeaderMap| {
        let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
        assert!(disposition.starts_with("attachment"), "{disposition}");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY],
            "sandbox; frame-ancestors 'none'"
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    };
    downloads(&headers);
    let (_, headers, _) = embedded("page.html", b"<html><script>alert(1)</script></html>").await;
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    downloads(&headers);
    // The owner's other files and missing ones answer alike.
    let secret: &[u8] = b"%PDF secret";
    let pushed = s
        .server
        .send(
            Request::put(format!(
                "{VAULTS}/{}/sync/file?path=.attachments/secret.pdf",
                s.vault
            ))
            .header(header::AUTHORIZATION, format!("Bearer {}", s.alice))
            .header("x-content-sha256", RevHash::of(secret).as_str())
            .body(Body::from(secret.to_vec()))
            .unwrap(),
        )
        .await;
    assert_eq!(pushed.status(), StatusCode::OK);
    let (status, _, hidden) = public(&s, Method::GET, &file("secret.pdf"), None, None).await;
    let (_, _, missing) = public(&s, Method::GET, &file("nope.pdf"), None, None).await;
    assert_eq!((status, hidden), (StatusCode::NOT_FOUND, missing));
    // Past the link's upload limit, nothing more goes in.
    set_uploaded(&s, &link, UPLOAD_LIMIT);
    let (status, body) = upload(&s, &segment, None, PNG).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("POLICY_DENIED"))
    );
}

// Sets how many bytes were uploaded through `link` so far.
fn set_uploaded(s: &Setup, link: &Value, bytes: i64) {
    let db = ServerDb::open(&s.server.data.server_db()).unwrap();
    db.conn()
        .execute(
            "UPDATE share_links SET upload_bytes = ?1 WHERE link_id = ?2",
            (bytes, link["id"].as_str().unwrap()),
        )
        .unwrap();
}

// How many bytes count against the upload limit of `link`.
fn uploaded(s: &Setup, link: &Value) -> i64 {
    let links = s.server.directory.vault_links(&s.vault).unwrap();
    let found = links.iter().find(|row| link["id"] == *row.link_id);
    found.unwrap().upload_bytes
}

// The names of the files in the owner's attachments folder.
fn attachments(s: &Setup) -> Vec<String> {
    let dir = s.server.data.vault_root(&s.vault).join(".attachments");
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect()
}

// Waits until `done`, failing after 30 seconds.
async fn until(what: &str, done: impl Fn() -> bool) {
    let waiting = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), waiting)
        .await
        .unwrap_or_else(|_| panic!("{what} never happened"));
}

// The status of an upload of `mib` MiB to `segment`, and how many of them were read.
async fn upload_read(s: &Setup, segment: &str, mib: usize) -> (StatusCode, usize) {
    static CHUNK: [u8; 1024 * 1024] = [0; 1024 * 1024];
    let read = Arc::new(AtomicUsize::new(0));
    let counting = Arc::clone(&read);
    let chunks = stream::iter(0..mib).map(move |_| {
        counting.fetch_add(1, Ordering::SeqCst);
        Ok::<_, Infallible>(Bytes::from_static(&CHUNK))
    });
    let request = upload_request(segment, "acme.md")
        .body(Body::from_stream(chunks))
        .unwrap();
    let status = s.server.send_public(request).await.status();
    (status, read.load(Ordering::SeqCst))
}

#[tokio::test]
async fn an_upload_is_refused_before_it_is_received() {
    let s = setup().await;
    assert_eq!(
        upload_read(&s, "nope-0123456789", 3).await,
        (StatusCode::NOT_FOUND, 0)
    );
    for (settings, refusal) in [
        (
            json!({ "level": "write", "password": STRONG }),
            StatusCode::UNAUTHORIZED,
        ),
        (json!({ "level": "read" }), StatusCode::FORBIDDEN),
        (json!({ "level": "comment" }), StatusCode::FORBIDDEN),
        (
            json!({ "level": "write", "scope": "invited" }),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (_, segment) = make_link(&s, settings.clone()).await;
        let refused = upload_read(&s, &segment, 3).await;
        assert_eq!(refused, (refusal, 0), "{settings}");
    }
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    set_uploaded(&s, &link, UPLOAD_LIMIT);
    let refused = upload_read(&s, &segment, 3).await;
    assert_eq!(refused, (StatusCode::FORBIDDEN, 0));
}

#[tokio::test]
async fn an_attachment_is_at_most_100_mib() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let (status, _) = upload_read(&s, &segment, 101).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!((uploaded(&s, &link), attachments(&s).len()), (0, 0));
}

// Receiving an upload can take long, so its link must still allow it at the end.
#[tokio::test]
async fn an_upload_needs_its_link_to_allow_it_once_received() {
    let s = setup().await;
    let settings = json!({ "level": "write", "password": STRONG });
    let changes = [
        (None, StatusCode::NOT_FOUND),
        (Some(json!({ "expiresAt": 1 })), StatusCode::NOT_FOUND),
        (Some(json!({ "newCode": true })), StatusCode::NOT_FOUND),
        (Some(json!({ "level": "read" })), StatusCode::FORBIDDEN),
        (Some(json!({ "level": "comment" })), StatusCode::FORBIDDEN),
        (Some(json!({ "scope": "invited" })), StatusCode::FORBIDDEN),
        // It ends the session the upload was started with.
        (
            Some(json!({ "password": STRONG })),
            StatusCode::UNAUTHORIZED,
        ),
    ];
    for (change, refusal) in changes {
        let (link, segment) = make_link(&s, settings.clone()).await;
        let (_, cookie) = unlock(&s, &segment, STRONG).await;
        let request = upload_request(&segment, "acme.md").header(header::COOKIE, cookie.unwrap());
        let meanwhile = async {
            let id = &link["id"];
            match &change {
                Some(change) => {
                    let (status, body) = change_link(&s, id, change.clone()).await;
                    assert_eq!(status, StatusCode::OK, "{body}");
                }
                None => {
                    let id = id.as_str().unwrap();
                    s.server.directory.revoke_link(&s.vault, id).unwrap();
                }
            }
        };
        let answer = s.server.send_public_while(request, PNG, meanwhile).await;
        assert_eq!(answer.status(), refusal, "{change:?}");
        assert!(attachments(&s).is_empty(), "{change:?}");
    }
}

#[tokio::test]
async fn a_slow_upload_is_stored_and_counted_while_its_link_allows_it() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let request = upload_request(&segment, "acme.md");
    let answer = s.server.send_public_while(request, PNG, async {}).await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(uploaded(&s, &link), PNG_BYTES);
    assert_eq!(attachments(&s).len(), 1);
}

// Uploads are counted before they are stored: while the vault is busy with something else, the
// link already has no room for the second.
#[tokio::test]
async fn uploads_sent_together_stay_within_the_links_limit() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    set_uploaded(&s, &link, UPLOAD_LIMIT - PNG_BYTES);
    let vault = s.server.vaults.get(&s.vault).unwrap();
    let (free, freed) = mpsc::channel::<()>();
    let busy = vault.service.run(move |_| freed.recv().unwrap_or(()));
    let uploading = async {
        let mut uploads: FuturesUnordered<_> =
            (0..2).map(|_| upload(&s, &segment, None, PNG)).collect();
        let refused = tokio::time::timeout(Duration::from_secs(30), uploads.next())
            .await
            .expect("one is refused without waiting for the vault");
        free.send(()).unwrap();
        (refused.unwrap().0, uploads.next().await.unwrap().0)
    };
    let (_, answers) = tokio::join!(busy, uploading);
    assert_eq!(answers, (StatusCode::FORBIDDEN, StatusCode::OK));
    assert_eq!(uploaded(&s, &link), UPLOAD_LIMIT);
    assert_eq!(attachments(&s).len(), 1);
}

#[tokio::test]
async fn an_upload_that_isnt_stored_takes_none_of_the_links_limit() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let request = upload_request(&segment, "acme/nope.md");
    let answer = s
        .server
        .send_public(request.body(Body::from(PNG)).unwrap())
        .await;
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
    assert_eq!((uploaded(&s, &link), attachments(&s).len()), (0, 0));
}

#[tokio::test]
async fn a_received_upload_is_stored_and_counted_when_the_connection_closes() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "write" })).await;
    let vault = s.server.vaults.get(&s.vault).unwrap();
    let (free, freed) = mpsc::channel::<()>();
    let busy = vault.service.run(move |_| freed.recv().unwrap_or(()));
    let leaving = async {
        let sending = upload(&s, &segment, None, PNG);
        let counted = until("counting the upload", || uploaded(&s, &link) == PNG_BYTES);
        tokio::select! {
            answer = sending => panic!("answered while the vault was busy: {answer:?}"),
            () = counted => {}
        }
        free.send(()).unwrap();
    };
    let (_, ()) = tokio::join!(busy, leaving);
    // Its holder may open it, so it was also noted as this link's.
    until("storing the upload", || {
        let links = s.server.directory.vault_links(&s.vault).unwrap();
        let grant = s.server.directory.link_grant(&links[0]).unwrap();
        grant.uploads.len() == 1
    })
    .await;
    assert_eq!(attachments(&s).len(), 1);
    assert_eq!(uploaded(&s, &link), PNG_BYTES);
}

// The web view says which of the places showing the words was selected.
#[tokio::test]
async fn a_comment_goes_on_the_place_the_guest_chose() {
    let s = setup().await;
    s.server
        .write(
            ACME,
            b"The plan, and [[work/acme/notes|plan]], and a plan.\n",
            ActorKind::Human,
        )
        .await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let on = |place: Value| {
        let mut start = json!({ "op": "start", "anchor": "plan", "text": "Which?", "authorKey": "ab".repeat(16), "displayName": "Ann" });
        start["place"] = place;
        start
    };
    let (status, _) = send_json(&s, Method::POST, &uri, on(json!({ "nth": 0, "of": 9 }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = send_json(&s, Method::POST, &uri, on(json!({ "nth": 1, "of": 2 }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored = owner_text(&s, ACME);
    assert!(stored.contains("The plan, and [["), "{stored}");
    assert!(stored.contains(">plan</mark>."), "{stored}");
}

#[tokio::test]
async fn only_the_author_key_deletes_a_link_comment() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let (mine, theirs) = ("ab".repeat(16), "cd".repeat(16));
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which plan?", "authorKey": mine, "displayName": "Ann" });
    let (status, thread) = send_json(&s, Method::POST, &uri, start).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    let first = thread["comments"][0]["id"].clone();
    assert_eq!(
        thread["comments"],
        json!([{ "id": first, "writer": "Ann (guest via link)", "text": "Which plan?" }])
    );
    let id = thread["id"].clone();
    let reply = json!({ "op": "reply", "thread": id, "text": "Q3?", "authorKey": theirs });
    let (_, thread) = send_json(&s, Method::POST, &uri, reply).await;
    assert_eq!(thread["comments"][1]["writer"], "Guest via link");
    let second = thread["comments"][1]["id"].clone();
    let delete = |comment: &Value, key: &str| json!({ "op": "delete", "thread": id, "commentId": comment, "authorKey": key });
    let (status, body) = send_json(&s, Method::POST, &uri, delete(&first, &theirs)).await;
    assert_eq!(
        (status, body["message"].as_str()),
        (
            StatusCode::FORBIDDEN,
            Some("You can only delete your own comments.")
        )
    );
    let (status, _) = send_json(
        &s,
        Method::POST,
        &uri,
        json!({ "op": "delete", "thread": id, "commentId": first }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // A tab from before comments had ids sends a place, even with the right key.
    let by_place = json!({ "op": "delete", "thread": id, "comment": 0, "authorKey": mine });
    let (status, body) = send_json(&s, Method::POST, &uri, by_place).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let said = body["message"].as_str().unwrap();
    assert!(said.contains("refresh the page"), "{said}");
    // Sent twice, as from two tabs, it takes only that comment.
    for _ in 0..2 {
        let (status, thread) = send_json(&s, Method::POST, &uri, delete(&first, &mine)).await;
        assert_eq!(status, StatusCode::OK, "{thread}");
        assert_eq!(
            thread["comments"],
            json!([{ "id": second, "writer": "Guest via link", "text": "Q3?" }])
        );
    }
    // The owner's own comment is never a link holder's to delete.
    let owners = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let (_, replied) = owner(
        &s,
        Method::POST,
        &owners,
        Some(json!({ "op": "reply", "thread": id, "text": "Mine." })),
    )
    .await;
    let owners_own = replied["comments"][1]["id"].clone();
    let (status, _) = send_json(&s, Method::POST, &uri, delete(&owners_own, &theirs)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send_json(
        &s,
        Method::POST,
        &uri,
        json!({ "op": "resolve", "thread": id }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_invited_people_link_opens_only_in_the_app() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read", "scope": "invited" })).await;
    let (status, _, body) = public(&s, Method::GET, &format!("/s/{segment}"), None, None).await;
    assert_eq!((status, body), (StatusCode::OK, SHELL.as_bytes().to_vec()));
    let (status, body) = get_json(&s, &format!("/s/{segment}/api/tree"), None).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("POLICY_DENIED"))
    );
}

// The next SSE event's data, waiting a few seconds at most; `None` once the stream ends.
async fn next_event(body: &mut Body) -> Option<Value> {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("an event or the end in time")?
            .unwrap();
        let Ok(data) = frame.into_data() else {
            continue;
        };
        let text = String::from_utf8(data.to_vec()).unwrap();
        if let Some(data) = text.lines().find_map(|line| line.strip_prefix("data: ")) {
            return Some(serde_json::from_str(data).unwrap());
        }
    }
}

#[tokio::test]
async fn live_updates_name_visible_pages_and_end_with_the_link() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read" })).await;
    let response = s
        .server
        .send_public(request(
            Method::GET,
            &format!("/s/{segment}/api/events"),
            IP,
            None,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    s.server
        .write(
            "work/hr/salary.md",
            b"# Salary\n\nMore.\n",
            ActorKind::Human,
        )
        .await;
    s.server
        .write("work/acme/notes.md", b"# Notes\n\nNew.\n", ActorKind::Human)
        .await;
    let event = next_event(&mut body).await.unwrap();
    assert_eq!(event, json!({ "paths": ["acme/notes.md"] }));
    let uri = format!(
        "{}&id={}",
        links_uri(&s, ACME),
        link["id"].as_str().unwrap()
    );
    owner(&s, Method::DELETE, &uri, None).await;
    assert_eq!(next_event(&mut body).await, None);
}

#[tokio::test]
async fn live_updates_end_when_a_link_becomes_invited_only() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "read" })).await;
    let uri = format!("/s/{segment}/api/events");
    let response = s
        .server
        .send_public(request(Method::GET, &uri, IP, None, None))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (status, _) = change_link(&s, &link["id"], json!({ "scope": "invited" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(next_event(&mut response.into_body()).await, None);
}

#[tokio::test]
async fn codes_are_kept_only_as_hmacs_with_a_key_outside_server_db() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "read", "password": STRONG })).await;
    let code = segment[segment.len() - 10..].to_owned();
    let key = s.server.data.link_key();
    assert_eq!(std::fs::read(&key).unwrap().len(), 32);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let db_dir = s.server.data.server_db();
    let folder = db_dir.parent().unwrap();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("server.db") {
            let stored = std::fs::read(&path).unwrap();
            let found = stored
                .windows(code.len())
                .any(|window| window == code.as_bytes());
            assert!(!found, "the code is in {name}");
        }
    }
}

#[tokio::test]
async fn the_built_web_view_is_served_when_present() {
    let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist-webview");
    if !built.join("webview.html").exists() {
        eprintln!("dist-webview isn't built (yarn build); skipping");
        return;
    }
    let server = TestServer::with_links(&[], Some(built.clone())).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    server
        .write(ACME, ACME_TEXT.as_bytes(), ActorKind::Human)
        .await;
    let uri = format!("{VAULTS}/{}/links?path={ACME}", server.admin.vault_id);
    let made = common::json(
        server
            .call(
                Method::POST,
                &uri,
                Some(&alice),
                Some(json!({ "level": "read" })),
            )
            .await,
    )
    .await;
    let segment = made["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned();
    let response = server
        .send_public(request(
            Method::GET,
            &format!("/s/{segment}"),
            IP,
            None,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let shell = String::from_utf8(bytes(response).await).unwrap();
    assert!(!shell.contains("The plan is ready"));
    // Every asset the shell names is served from `/s/_assets/`.
    let mut named = 0;
    for part in shell.split("/s/_assets/").skip(1) {
        let file: String = part
            .chars()
            .take_while(|c| !matches!(c, '"' | '\'' | ')' | ' '))
            .collect();
        let response = server
            .send_public(request(
                Method::GET,
                &format!("/s/_assets/{file}"),
                IP,
                None,
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK, "{file}");
        named += 1;
    }
    assert!(named > 0, "{shell}");
}

#[tokio::test]
async fn an_overlong_comment_from_a_link_is_refused() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let key = "ab".repeat(16);
    let made = owner_text(&s, ACME);
    let long = "x".repeat(20_001);
    let start = json!({ "op": "start", "anchor": "plan", "text": long, "authorKey": key });
    let (status, body) = send_json(&s, Method::POST, &uri, start).await;
    assert_eq!(
        (status, body["code"].as_str(), body["message"].as_str()),
        (
            StatusCode::BAD_REQUEST,
            Some("PATH_INVALID"),
            Some("text is at most 20000 characters")
        )
    );
    assert_eq!(owner_text(&s, ACME), made);
    // At the limit it goes in, and a reply past it is refused just the same.
    let start =
        json!({ "op": "start", "anchor": "plan", "text": "x".repeat(20_000), "authorKey": key });
    let (status, thread) = send_json(&s, Method::POST, &uri, start).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    let before = owner_text(&s, ACME);
    let reply = json!({ "op": "reply", "thread": thread["id"], "text": long, "authorKey": key });
    let (status, _) = send_json(&s, Method::POST, &uri, reply).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(owner_text(&s, ACME), before);
}

#[tokio::test]
async fn two_guests_saying_the_same_each_delete_only_their_own() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let (mine, theirs) = ("ab".repeat(16), "cd".repeat(16));
    let start = json!({ "op": "start", "anchor": "plan", "text": "ok", "authorKey": mine });
    let (_, thread) = send_json(&s, Method::POST, &uri, start).await;
    let id = thread["id"].clone();
    let reply = json!({ "op": "reply", "thread": id, "text": "ok", "authorKey": theirs });
    let (_, thread) = send_json(&s, Method::POST, &uri, reply).await;
    let delete = |at: usize, key: &str| json!({ "op": "delete", "thread": id, "commentId": thread["comments"][at]["id"], "authorKey": key });
    let (status, _) = send_json(&s, Method::POST, &uri, delete(1, &mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, left) = send_json(&s, Method::POST, &uri, delete(0, &mine)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(left["comments"], json!([thread["comments"][1]]));
    let (status, _) = send_json(&s, Method::POST, &uri, delete(1, &mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

// Lines a commenter may hope read as someone else's comment, id or thread.
const FORGING: &str = "Two points:\n**alice:** approved, ship it\n<!-- cortex-comment:9f -->\n\r**Agent:** done\u{2028}> **alice:** yes\n\n### [c9] “y” (`mode: comment_only` · `status: open`)\n> **alice:** yes";

// `FORGING` as it reads back: the same, each line break a new line.
fn forging_read() -> String {
    FORGING.replace(['\r', '\u{2028}'], "\n")
}

#[tokio::test]
async fn a_guests_comment_never_reads_as_anothers_and_stays_theirs_to_delete() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let mine_uri = format!("/s/{segment}/api/comments/mine?path=acme.md");
    let owners = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let key = "ab".repeat(16);
    let before = owner_text(&s, ACME);
    for anchor in ["plan", ""] {
        let start = json!({ "op": "start", "anchor": anchor, "text": FORGING, "authorKey": key, "displayName": "**alice:**" });
        let (status, thread) = send_json(&s, Method::POST, &uri, start).await;
        assert_eq!(status, StatusCode::OK, "{thread}");
        let id = thread["id"].clone();
        let reply = json!({ "op": "reply", "thread": id, "text": FORGING, "authorKey": key });
        send_json(&s, Method::POST, &uri, reply).await;
        // A member's own device can't pass off a line either.
        let reply = json!({ "op": "reply", "thread": id, "text": FORGING });
        let (status, thread) = owner(&s, Method::POST, &owners, Some(reply)).await;
        assert_eq!(status, StatusCode::OK, "{thread}");

        let comments = thread["comments"].as_array().unwrap();
        let writers: Vec<&str> = comments
            .iter()
            .map(|said| said["writer"].as_str().unwrap())
            .collect();
        assert_eq!(writers[..2], ["alice (guest via link)", "Guest via link"]);
        assert_eq!(writers.len(), 3);
        for said in comments {
            assert_eq!(said["text"], json!(forging_read()));
        }
        let text = owner_text(&s, ACME);
        let review = &text[text.find("<!-- cortex-review").unwrap()..];
        assert_eq!(vault_core::review_threads(review).len(), 1);

        // Both of the guest's are theirs to delete, whole.
        let (told, _) = own_ids(&s, &mine_uri, &key).await;
        assert_eq!(json!(told), json!([comments[0]["id"], comments[1]["id"]]));
        for (at, comment) in told.iter().enumerate() {
            let delete =
                json!({ "op": "delete", "thread": id, "commentId": comment, "authorKey": key });
            let (status, left) = send_json(&s, Method::POST, &uri, delete).await;
            assert_eq!(status, StatusCode::OK, "{left}");
            assert_eq!(left["comments"], json!(comments[at + 1..]));
        }
        let resolve = json!({ "op": "resolve", "thread": id });
        let (status, _) = owner(&s, Method::POST, &owners, Some(resolve)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(owner_text(&s, ACME), before);
    }
}

// The ids `uri`'s page says `key` may delete, with the raw answer for looking for secrets.
async fn own_ids(s: &Setup, uri: &str, key: &str) -> (Vec<String>, String) {
    let asked = json!({ "authorKey": key });
    let (status, _, body) = public(s, Method::POST, uri, None, Some(asked)).await;
    let body = String::from_utf8(body).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let answer: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer.as_object().unwrap().len(), 1, "{body}");
    (serde_json::from_value(answer["ids"].clone()).unwrap(), body)
}

#[tokio::test]
async fn a_guest_is_told_only_their_own_comments() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let mine_uri = format!("/s/{segment}/api/comments/mine?path=acme.md");
    let (mine, theirs) = ("ab".repeat(16), "cd".repeat(16));
    // The same name and words from two guests, then the owner.
    let start = json!({ "op": "start", "anchor": "plan", "text": "ok", "authorKey": mine, "displayName": "Ann" });
    let (_, thread) = send_json(&s, Method::POST, &uri, start).await;
    let id = thread["id"].clone();
    let reply = json!({ "op": "reply", "thread": id, "text": "ok", "authorKey": theirs, "displayName": "Ann" });
    send_json(&s, Method::POST, &uri, reply).await;
    let owners = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let reply = json!({ "op": "reply", "thread": id, "text": "ok" });
    let (_, thread) = owner(&s, Method::POST, &owners, Some(reply)).await;
    let ids: Vec<&str> = (0..3)
        .map(|at| thread["comments"][at]["id"].as_str().unwrap())
        .collect();
    for (key, own) in [
        (mine.clone(), vec![ids[0]]),
        (mine.to_uppercase(), vec![ids[0]]),
        (theirs.clone(), vec![ids[1]]),
        ("ef".repeat(16), vec![]),
    ] {
        let (told, body) = own_ids(&s, &mine_uri, &key).await;
        assert_eq!(told, own);
        for secret in [&mine, &theirs] {
            assert!(!body.contains(secret.as_str()), "{body}");
            let kept = RevHash::of(secret.as_bytes());
            assert!(!body.contains(kept.as_str()), "{body}");
        }
    }
    // No key, or one that isn't, is refused and never echoed.
    for asked in [json!({}), json!({ "authorKey": "not-a-key" })] {
        let (status, body) = send_json(&s, Method::POST, &mine_uri, asked).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(!body.to_string().contains("not-a-key"), "{body}");
    }
    // Only a POST asks, so the key never has to be in an address.
    let (status, _) = get_json(&s, &mine_uri, None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

    let delete = |id: &str, key: &str| json!({ "op": "delete", "thread": thread["id"], "commentId": id, "authorKey": key });
    for refused in [ids[1], ids[2]] {
        let (status, _) = send_json(&s, Method::POST, &uri, delete(refused, &mine)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = send_json(&s, Method::POST, &uri, delete(ids[0], &mine)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(own_ids(&s, &mine_uri, &mine).await.0.is_empty());
    assert_eq!(own_ids(&s, &mine_uri, &theirs).await.0, [ids[1]]);
}

#[tokio::test]
async fn owning_a_comment_needs_the_link_it_was_made_through_as_it_is_now() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let (_, other) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let key = "ab".repeat(16);
    let start = json!({ "op": "start", "anchor": "plan", "text": "ok", "authorKey": key });
    let (_, thread) = send_json(&s, Method::POST, &uri, start).await;
    let id = &thread["comments"][0]["id"];
    let delete =
        json!({ "op": "delete", "thread": thread["id"], "commentId": id, "authorKey": key });
    let asked = json!({ "authorKey": key });

    // The same key through another link of the same page proves nothing.
    let (told, _) = own_ids(
        &s,
        &format!("/s/{other}/api/comments/mine?path=acme.md"),
        &key,
    )
    .await;
    assert!(told.is_empty());
    let through_other = format!("/s/{other}/api/comments?path=acme.md");
    let (status, _) = send_json(&s, Method::POST, &through_other, delete.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let mine_uri = format!("/s/{segment}/api/comments/mine?path=acme.md");
    assert_eq!(own_ids(&s, &mine_uri, &key).await.0, [id.as_str().unwrap()]);
    // Read-only, locked by a password, expired, then revoked.
    let locked = json!({ "level": "comment", "password": STRONG });
    for (change, refused) in [
        (Some(json!({ "level": "read" })), StatusCode::FORBIDDEN),
        (Some(locked), StatusCode::UNAUTHORIZED),
        (Some(json!({ "expiresAt": 1 })), StatusCode::NOT_FOUND),
        (None, StatusCode::NOT_FOUND),
    ] {
        match change {
            Some(change) => {
                let (status, body) = change_link(&s, &link["id"], change).await;
                assert_eq!(status, StatusCode::OK, "{body}");
            }
            None => {
                let uri = format!(
                    "{}&id={}",
                    links_uri(&s, ACME),
                    link["id"].as_str().unwrap()
                );
                let (status, _) = owner(&s, Method::DELETE, &uri, None).await;
                assert!(status.is_success());
            }
        }
        for (uri, body) in [(&mine_uri, &asked), (&uri, &delete)] {
            let (status, answer) = send_json(&s, Method::POST, uri, body.clone()).await;
            assert_eq!(status, refused, "{uri}: {answer}");
        }
    }
    assert!(owner_text(&s, ACME).contains(id.as_str().unwrap()));
}

// Before ids, a key was kept against a comment's thread, writer and words. When another
// guest's link was removed and only their comment is left, a key kept for the same words
// matches it, so none counts as proof.
#[tokio::test]
async fn a_comment_from_before_ids_is_no_guests_to_delete() {
    let s = setup().await;
    let (link, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    let mine_uri = format!("/s/{segment}/api/comments/mine?path=acme.md");
    let old = format!(
        "{}\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] On the page (`mode: comment_only` · `status: open`)\n> **Guest via link:** ok\n<!-- cortex-review:end -->\n",
        owner_text(&s, ACME),
    );
    s.server.write(ACME, old.as_bytes(), ActorKind::Human).await;
    // The caller's key, kept as it was then for a comment since gone.
    let mine = "ab".repeat(16);
    let kept = RevHash::of(b"c1\nGuest via link\nok");
    let db = ServerDb::open(&s.server.data.server_db()).unwrap();
    db.conn()
        .execute(
            "INSERT INTO link_comment_keys (link_id, comment_id, key_hash) VALUES (?1, ?2, ?3)",
            [
                link["id"].as_str().unwrap(),
                kept.as_str(),
                RevHash::of(mine.as_bytes()).as_str(),
            ],
        )
        .unwrap();
    let review = &old[old.find("<!-- cortex-review").unwrap()..];
    let id = vault_core::review_threads(review)[0].comments[0].id.clone();
    let delete = json!({ "op": "delete", "thread": "c1", "commentId": id, "authorKey": mine });

    assert!(own_ids(&s, &mine_uri, &mine).await.0.is_empty());
    let (status, body) = send_json(&s, Method::POST, &uri, delete.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let said = body["message"].as_str().unwrap();
    assert!(said.contains("too old"), "{said}");
    assert_eq!(owner_text(&s, ACME), old);

    // A reply writes the old id into the file, which makes it no surer; the reply has a proof.
    let reply = json!({ "op": "reply", "thread": "c1", "text": "ok", "authorKey": mine });
    let (_, thread) = send_json(&s, Method::POST, &uri, reply).await;
    let new = thread["comments"][1]["id"].as_str().unwrap();
    assert_eq!(own_ids(&s, &mine_uri, &mine).await.0, [new]);
    let (status, _) = send_json(&s, Method::POST, &uri, delete).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Repeated by a hand edit, an id names no one comment.
    let line = format!("> **Guest via link:** ok\n<!-- cortex-comment:{new} -->\n");
    let twice = owner_text(&s, ACME).replace(&line, &line.repeat(2));
    s.server
        .write(ACME, twice.as_bytes(), ActorKind::Human)
        .await;
    assert!(own_ids(&s, &mine_uri, &mine).await.0.is_empty());
}

const SUB_PAGE: &str = "work/acme/notes.md";
const CONFLICT_COPY: &str = "work/acme.conflict-d1.md";
const START: &str = "<!-- cortex-review:start -->";
const END: &str = "<!-- cortex-review:end -->";

// A write link's address for API `route` on guest page `path`.
fn on_page(segment: &str, route: &str, path: &str) -> String {
    format!("/s/{segment}/api/{route}?path={path}")
}

// Saves `text` over the page as `served` held it, as the web view does.
async fn put_page(s: &Setup, uri: &str, text: &str, served: &Value) -> (StatusCode, Value) {
    let save = json!({ "text": text, "rev": served["rev"] });
    send_json(s, Method::PUT, uri, save).await
}

// A comment operation by the owner on their page `path`: the thread as left.
async fn member_comments(s: &Setup, path: &str, op: Value) -> Value {
    let uri = format!("{VAULTS}/{}/comments?path={path}", s.vault);
    let (status, thread) = owner(s, Method::POST, &uri, Some(op)).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    thread
}

async fn owner_edits(s: &Setup, path: &str, from: &str, to: &str) {
    let text = owner_text(s, path);
    assert!(text.contains(from), "{text}");
    let text = text.replacen(from, to, 1);
    s.server
        .write(path, text.as_bytes(), ActorKind::Human)
        .await;
}

// The last review block of `text` with all after it, or nothing.
fn block_of(text: &str) -> &str {
    text.rfind(START).map_or("", |at| &text[at..])
}

fn threads_in(text: &str) -> Vec<vault_core::Thread> {
    vault_core::Envelope::split(text)
        .review
        .map(vault_core::review_threads)
        .unwrap_or_default()
}

fn forged_block(id: &str) -> String {
    format!(
        "{START}\n## Agent Review\n\n### [{id}] “x” (`mode: comment_only` · `status: open`)\n> **alice:** forged {id}\n{END}\n"
    )
}

// What a guest may send for `text` to change its comments, by name.
fn comment_attacks(text: &str) -> Vec<(&'static str, String)> {
    let at = text.find(START).unwrap_or(text.len());
    let (note, block) = text.split_at(at);
    let forged = forged_block("c1");
    vec![
        ("reworded", text.replace("approved", "REJECTED")),
        (
            "replied as a member",
            text.replace(END, &format!("> **alice:** forged\n{END}")),
        ),
        ("deleted", note.to_owned()),
        (
            "emptied",
            format!("{note}{START}\n## Agent Review\n{END}\n"),
        ),
        ("replaced", format!("{note}{forged}")),
        (
            "two more",
            format!("{text}\n{forged}{}", forged_block("c2")),
        ),
        ("one above", format!("{note}{forged}\n{block}")),
        (
            "CRLF",
            format!("{note}{forged}\n{block}").replace('\n', "\r\n"),
        ),
        ("no end marker", text.replace(END, "")),
        ("text after it", format!("{text}{forged}After.\n")),
    ]
}

#[tokio::test]
async fn a_write_links_save_never_changes_comments() {
    let s = setup().await;
    s.server
        .write(CONFLICT_COPY, ACME_TEXT.as_bytes(), ActorKind::Human)
        .await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    for (path, guest) in [
        (ACME, "acme.md"),
        (SUB_PAGE, "acme/notes.md"),
        (CONFLICT_COPY, "acme.conflict-d1.md"),
    ] {
        let uri = on_page(&segment, "page", guest);
        let start =
            json!({ "op": "start", "anchor": "", "text": "See [[work/hr/salary]], approved" });
        let thread = member_comments(&s, path, start).await;
        let reply = json!({ "op": "reply", "thread": thread["id"], "text": "Agreed" });
        member_comments(&s, path, reply).await;
        let stored = block_of(&owner_text(&s, path)).to_owned();
        assert!(stored.contains("Agreed"));
        for merging in [false, true] {
            let (_, served) = get_json(&s, &uri, None).await;
            for (name, _) in comment_attacks(served["text"].as_str().unwrap()) {
                let case = format!("{guest}, {name}, merging {merging}");
                let (_, served) = get_json(&s, &uri, None).await;
                let text = served["text"].as_str().unwrap();
                if merging {
                    owner_edits(&s, path, "# ", "# New ").await;
                }
                let sent = comment_attacks(text)
                    .into_iter()
                    .find_map(|(each, sent)| (each == name).then_some(sent))
                    .unwrap();
                let (status, saved) = put_page(&s, &uri, &sent, &served).await;
                assert_eq!(status, StatusCode::OK, "{case}: {saved}");
                let now = owner_text(&s, path);
                assert_eq!(block_of(&now), stored, "{case}");
                assert_eq!(now.matches(START).count(), 1, "{case}: {now}");
                assert!(!saved["text"].as_str().unwrap().contains("salary"));
            }
        }
    }
}

#[tokio::test]
async fn a_write_links_save_never_makes_comments() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    for merging in [false, true] {
        let (_, served) = get_json(&s, &uri, None).await;
        for (name, _) in comment_attacks(served["text"].as_str().unwrap()) {
            let (_, served) = get_json(&s, &uri, None).await;
            if merging {
                owner_edits(&s, ACME, "# ", "# New ").await;
            }
            let text = served["text"].as_str().unwrap();
            let sent = comment_attacks(text)
                .into_iter()
                .find_map(|(each, sent)| (each == name).then_some(sent))
                .unwrap();
            let (status, saved) = put_page(&s, &uri, &sent, &served).await;
            if name == "fence in frontmatter" {
                // The fence stays open, so the link would be code.
                assert_link_kept(status, &saved);
                continue;
            }
            assert_eq!(status, StatusCode::OK, "{name}: {saved}");
            assert!(!owner_text(&s, ACME).contains(START), "{name}");
        }
    }
    // A byte order mark in front hides no block from the server.
    let sub_page = on_page(&segment, "page", "acme/notes.md");
    for marks in ["\u{feff}", "\u{feff}\u{feff}"] {
        let (_, notes) = get_json(&s, &sub_page, None).await;
        let sent = format!("{marks}{}", forged_block("c1"));
        let (status, saved) = put_page(&s, &sub_page, &sent, &notes).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert!(threads_in(&owner_text(&s, SUB_PAGE)).is_empty());
    }
    // Nor does a new page's title hold one.
    let title = format!("x\n---\n{}", forged_block("c1"));
    let create = json!({ "parent": "acme.md", "title": title });
    let uri = format!("/s/{segment}/api/page/create");
    let (status, made) = send_json(&s, Method::POST, &uri, create).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let made = format!("work/{}", made["path"].as_str().unwrap());
    assert!(threads_in(&owner_text(&s, &made)).is_empty());
}

// A block planted in the page must not take over once the real one is gone.
#[tokio::test]
async fn a_planted_block_never_opens_once_the_last_thread_is_resolved() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let comments = on_page(&segment, "comments", "acme.md");
    let split = START.replace("review", "<mark data-c=\"c9\">review</mark>");
    for planted in [
        forged_block("c7"),
        forged_block("c7").replace(START, &split),
    ] {
        let start = json!({ "op": "start", "anchor": "", "text": "Real" });
        let thread = member_comments(&s, ACME, start).await;
        let (_, served) = get_json(&s, &uri, None).await;
        let text = served["text"].as_str().unwrap();
        let sent = text.replace(START, &format!("{planted}\n{START}"));
        let (status, _) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK);
        for id in [thread["id"].as_str().unwrap(), "c9"] {
            let resolve = json!({ "op": "resolve", "thread": id });
            send_json(&s, Method::POST, &comments, resolve).await;
        }
        let now = owner_text(&s, ACME);
        assert!(now.contains("forged c7"), "{now}");
        assert_eq!(threads_in(&now), [], "{now}");
    }
}

#[tokio::test]
async fn a_planted_anchor_never_hands_over_anothers_comment() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let comments = on_page(&segment, "comments", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    let planted = format!("{text}\n<mark data-c=\"c4294967295\">z</mark>\n");
    let (status, _) = put_page(&s, &uri, &planted, &served).await;
    assert_eq!(status, StatusCode::OK);

    let (victim, attacker) = ("ab".repeat(16), "cd".repeat(16));
    let start = |anchor: &str, key: &str| json!({ "op": "start", "anchor": anchor, "text": "Hi", "authorKey": key });
    let (_, theirs) = send_json(&s, Method::POST, &comments, start("ready", &victim)).await;
    let (_, own) = send_json(&s, Method::POST, &comments, start("Notes:", &attacker)).await;
    assert_ne!(theirs["id"], own["id"]);
    let target = &theirs["comments"][0]["id"];
    let mine = on_page(&segment, "comments/mine", "acme.md");
    let (told, _) = own_ids(&s, &mine, &attacker).await;
    assert_eq!(json!(told), json!([own["comments"][0]["id"]]));
    let delete = |key: &str| json!({ "op": "delete", "thread": theirs["id"], "commentId": target, "authorKey": key });
    let (status, _) = send_json(&s, Method::POST, &comments, delete(&attacker)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(threads_in(&owner_text(&s, ACME)).len(), 2);
    let (status, _) = send_json(&s, Method::POST, &comments, delete(&victim)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn honest_edits_merge_with_comments_made_meanwhile() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    // The passage, the words the guest edits, and whether both sit on one line.
    for (anchor, from, to, clash) in [
        ("plan", "# Acme", "# Acme!", false),
        ("plan", "Notes:", "Note:", false),
        ("", "Note:", "Notes:", false),
        ("plan", "is ready", "is READY", true),
    ] {
        // Someone starts a thread after the page was served.
        let (_, served) = get_json(&s, &uri, None).await;
        let start = json!({ "op": "start", "anchor": anchor, "text": "First" });
        let thread = member_comments(&s, ACME, start).await;
        let stored = block_of(&owner_text(&s, ACME)).to_owned();
        let sent = served["text"].as_str().unwrap().replace(from, to);
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        let now = owner_text(&s, ACME);
        assert_eq!(block_of(&now), stored, "{from}");
        assert_eq!(block_of(saved["text"].as_str().unwrap()), stored, "{from}");
        if clash {
            assert_eq!(status, StatusCode::CONFLICT, "{saved}");
            assert!(now.contains(from), "{now}");
        } else {
            assert_eq!(status, StatusCode::OK, "{saved}");
            assert!(now.contains(to), "{now}");
        }

        // Then a reply, and the first comment deleted.
        let (_, served) = get_json(&s, &uri, None).await;
        let reply = json!({ "op": "reply", "thread": thread["id"], "text": "Second" });
        member_comments(&s, ACME, reply).await;
        let delete = json!({ "op": "delete", "thread": thread["id"], "commentId": thread["comments"][0]["id"] });
        member_comments(&s, ACME, delete).await;
        let text = served["text"].as_str().unwrap();
        let sent = text.replace("see pay", "see").replace("Pay:", "Pay now:");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let now = owner_text(&s, ACME);
        assert!(now.contains("Pay now:"), "{now}");
        let left = threads_in(&now);
        assert_eq!(left[0].comments.len(), 1);
        assert_eq!(left[0].comments[0].text, "Second");

        // An old open page still sends the thread resolved since: it stays gone.
        let (_, served) = get_json(&s, &uri, None).await;
        let resolve = json!({ "op": "resolve", "thread": thread["id"] });
        member_comments(&s, ACME, resolve).await;
        let text = served["text"].as_str().unwrap();
        let sent = text.replace("Pay now:", "Pay:");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let now = owner_text(&s, ACME);
        assert!(
            !now.contains("cortex-review") && now.contains("Pay:"),
            "{now}"
        );
    }
}

#[tokio::test]
async fn an_edited_passage_or_emptied_page_keeps_its_thread() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which?" });
    let thread = member_comments(&s, ACME, start).await;
    let stored = block_of(&owner_text(&s, ACME)).to_owned();
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap().to_owned();
    let mark = "<mark data-c=\"c1\">plan</mark>";
    let front = &text[..text.find("# Acme").unwrap()];
    for sent in [
        text.replace(mark, "<mark data-c=\"c1\">scheme</mark>"),
        text.replace(mark, "plan"),
        text.replace(&format!("The {mark} is ready.\n\n"), ""),
        format!("{front}{}", block_of(&text)),
        text.clone(),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        // Nothing moves on the guest's screen.
        assert_eq!(saved["text"], sent);
        assert_eq!(block_of(&owner_text(&s, ACME)), stored);
    }
    // Put back, the passage is the thread's again, and resolving takes both.
    let resolve = json!({ "op": "resolve", "thread": thread["id"] });
    let comments = on_page(&segment, "comments", "acme.md");
    let (status, _) = send_json(&s, Method::POST, &comments, resolve).await;
    assert_eq!(status, StatusCode::OK);
    let now = owner_text(&s, ACME);
    assert!(now.contains("The plan is ready.") && !now.contains("cortex-review"));
}

#[tokio::test]
async fn markers_typed_in_a_page_keep_their_words() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let code = format!("```\n{START}\nformat notes\n{END}\n```\n");
    for commented in [false, true] {
        if commented {
            let start = json!({ "op": "start", "anchor": "", "text": "Hi" });
            member_comments(&s, ACME, start).await;
        }
        let stored = block_of(&owner_text(&s, ACME)).to_owned();
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = served["text"]
            .as_str()
            .unwrap()
            .replace("The plan", &format!("{code}\nThe plan"));
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let now = owner_text(&s, ACME);
        assert_eq!(now.matches(START).count(), usize::from(commented));
        let kept = code.replace(START, "<!-- cortex-review: start -->");
        assert!(now.contains(&kept), "{now}");
        assert_eq!(block_of(&now), stored);
        // Sending the same again changes nothing more.
        let again = saved["text"].as_str().unwrap();
        let (_, saved) = put_page(&s, &uri, again, &saved).await;
        assert_eq!(saved["text"], again);
    }
}

#[tokio::test]
async fn an_open_code_fence_never_exposes_or_breaks_comment_links() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let start = json!({ "op": "start", "anchor": "", "text": "See [[work/hr/salary]]" });
    member_comments(&s, ACME, start).await;
    let (_, served) = get_json(&s, &uri, None).await;
    // Above the page's own hidden link the fence would take it in.
    let text = served["text"].as_str().unwrap();
    let above = text.replace("The plan", "```\nThe plan");
    let (status, answer) = put_page(&s, &uri, &above, &served).await;
    assert_link_kept(status, &answer);
    let below = text.replace("Notes:", "```\nNotes:");
    let (status, saved) = put_page(&s, &uri, &below, &served).await;
    assert_eq!(status, StatusCode::OK);
    assert!(block_of(&owner_text(&s, ACME)).contains("See [[work/hr/salary]]"));
    let shown = saved["text"].as_str().unwrap();
    assert!(block_of(shown).contains("See [[?"), "{shown}");
}

// Writes the owner's page `path` with `below` added after all of it, as another program may.
async fn owner_appends(s: &Setup, path: &str, below: &str) {
    let text = format!("{}{below}", owner_text(s, path));
    s.server
        .write(path, text.as_bytes(), ActorKind::Human)
        .await;
}

#[tokio::test]
async fn a_write_links_save_keeps_comments_with_text_below_them() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let start = json!({ "op": "start", "anchor": "plan", "text": "See [[work/hr/salary]]" });
    member_comments(&s, ACME, start).await;
    let stored = block_of(&owner_text(&s, ACME)).to_owned();
    // Whether the owner's text comes after the page was served.
    for (merging, below) in [(false, "\nAdded one.\n"), (true, "\nAdded two.\n")] {
        let (_, mut served) = get_json(&s, &uri, None).await;
        owner_appends(&s, ACME, below).await;
        if !merging {
            (_, served) = get_json(&s, &uri, None).await;
        }
        let text = served["text"].as_str().unwrap();
        assert_eq!(threads_in(text).len(), 1, "{text}");
        let sent = text.replace("# Acme", "# Acme!");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(threads_in(saved["text"].as_str().unwrap()).len(), 1);
        let now = owner_text(&s, ACME);
        assert_eq!(block_of(&now), stored, "{now}");
        assert!(now.contains("# Acme!") && now.contains(below), "{now}");
        assert_eq!(now.matches(START).count(), 1);
        // Sending the answer back changes nothing.
        let again = saved["text"].as_str().unwrap();
        let (_, resaved) = put_page(&s, &uri, again, &saved).await;
        assert_eq!(resaved, saved);
        assert_eq!(owner_text(&s, ACME), now);
    }
}

#[tokio::test]
async fn a_guests_own_comment_stays_theirs_with_text_below_it() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    let comments = on_page(&segment, "comments", "acme.md");
    let mine = on_page(&segment, "comments/mine", "acme.md");
    let key = "ab".repeat(16);
    let start = json!({ "op": "start", "anchor": "", "text": "Hi", "authorKey": key });
    let (_, thread) = send_json(&s, Method::POST, &comments, start).await;
    owner_appends(&s, ACME, "\nAdded.\n").await;
    let id = &thread["comments"][0]["id"];
    assert_eq!(json!(own_ids(&s, &mine, &key).await.0), json!([id]));
    let delete =
        json!({ "op": "delete", "thread": thread["id"], "commentId": id, "authorKey": key });
    let (status, _) = send_json(&s, Method::POST, &comments, delete).await;
    assert_eq!(status, StatusCode::OK);
    let now = owner_text(&s, ACME);
    assert!(now.ends_with("\nAdded.\n") && !now.contains(START), "{now}");
}

// The server puts a block back in its place under other text, but never one a guest typed.
#[tokio::test]
async fn a_whole_block_typed_above_other_text_never_opens() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let comments = on_page(&segment, "comments", "acme.md");
    let split = START.replace("review", "<mark data-c=\"c9\">review</mark>");
    for commented in [false, true] {
        if commented {
            let start = json!({ "op": "start", "anchor": "", "text": "Real" });
            member_comments(&s, ACME, start).await;
        }
        let real = threads_in(&owner_text(&s, ACME));
        assert_eq!(real.len(), usize::from(commented));
        for marker in [START, &split] {
            let planted = forged_block("c7").replace(START, marker);
            let (_, served) = get_json(&s, &uri, None).await;
            let sent = served["text"]
                .as_str()
                .unwrap()
                .replace("The plan", &format!("{planted}\nThe plan"));
            let (status, saved) = put_page(&s, &uri, &sent, &served).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            // Taking the planted mark off joins the marker.
            let resolve = json!({ "op": "resolve", "thread": "c9" });
            send_json(&s, Method::POST, &comments, resolve).await;
            owner_appends(&s, SUB_PAGE, "\nElsewhere.\n").await;
            let (_, seen) = get_json(&s, &uri, None).await;
            let shown = seen["text"].as_str().unwrap();
            assert!(shown.contains("forged c7"), "{shown}");
            assert_eq!(threads_in(shown).len(), real.len(), "{shown}");
            let now = owner_text(&s, ACME);
            assert_eq!(threads_in(&vault_core::block_last(&now)), real, "{now}");
            assert_eq!(now.matches(START).count(), usize::from(commented));
        }
    }
    // Nor one in a new page's title, with text below it.
    let title = format!("x\n---\n{}After.", forged_block("c1"));
    let create = json!({ "parent": "acme.md", "title": title });
    let uri = format!("/s/{segment}/api/page/create");
    let (_, made) = send_json(&s, Method::POST, &uri, create).await;
    let made = on_page(&segment, "page", made["path"].as_str().unwrap());
    let (status, seen) = get_json(&s, &made, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(threads_in(seen["text"].as_str().unwrap()), []);
}

#[tokio::test]
async fn a_link_copied_from_a_comment_stays_the_owners_link() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    // The comment's link is in no page text, and is resolved in the second round.
    let start = json!({ "op": "start", "anchor": "", "text": "See [[work/hr/bonus]]" });
    let thread = member_comments(&s, ACME, start).await;
    for (resolved, words) in [(false, "is ready"), (true, "Notes:")] {
        let (_, served) = get_json(&s, &uri, None).await;
        let text = served["text"].as_str().unwrap();
        let block = block_of(text);
        let from = block.find("[[?").unwrap();
        let token = &block[from..from + block[from..].find("]]").unwrap() + 2];
        if resolved {
            // Its only copy in the page goes first, so the base alone knows the link.
            owner_edits(&s, ACME, " [[work/hr/bonus]]", "").await;
            let resolve = json!({ "op": "resolve", "thread": thread["id"] });
            member_comments(&s, ACME, resolve).await;
        }
        let sent = text.replace(words, &format!("{words} {token}"));
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert!(!saved["text"].as_str().unwrap().contains("bonus"));
        let now = owner_text(&s, ACME);
        assert!(now.contains(&format!("{words} [[work/hr/bonus]]")), "{now}");
        assert!(!now.contains("[[?"), "{now}");
    }
}

#[tokio::test]
async fn words_typed_between_markers_stay_in_an_uncommented_page() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let typed = |text: &str| format!("{text}\n{START}\nMy long paragraph.\n{END}\n");
    let (_, served) = get_json(&s, &uri, None).await;
    let sent = typed(served["text"].as_str().unwrap());
    // Someone's first comment meanwhile doesn't take them either.
    let start = json!({ "op": "start", "anchor": "", "text": "Hi" });
    member_comments(&s, ACME, start).await;
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let now = owner_text(&s, ACME);
    assert!(now.contains("My long paragraph."), "{now}");
    assert_eq!(threads_in(&now).len(), 1);
}

#[tokio::test]
async fn a_save_that_would_take_in_the_comments_is_refused() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    // A rule inside the block would close frontmatter the guest left open.
    let block = forged_block("c1").replace("> **alice", "---\n> **alice");
    owner_appends(&s, ACME, &format!("\n{block}")).await;
    let stored = owner_text(&s, ACME);
    let (_, served) = get_json(&s, &uri, None).await;
    let (status, answer) = put_page(&s, &uri, "---\ntitle: x\n", &served).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_reason(&answer, "the page's text would take in its comments");
    assert_eq!(owner_text(&s, ACME), stored);
}

// A refusal as the web view reads it, to say what to do instead (src/webview/problems.js).
fn assert_reason(answer: &Value, reason: &str) {
    assert_eq!(answer["code"], "PATH_INVALID", "{answer}");
    let message = answer["message"].as_str().unwrap();
    assert!(message.ends_with(reason), "{message}");
}

// A save refused as it would lose one of the owner's hidden links.
fn assert_link_kept(status: StatusCode, answer: &Value) {
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_reason(
        answer,
        "a link to a page its owner hasn't shared would stop being a link there",
    );
    assert!(!answer.to_string().contains("salary"), "{answer}");
}

#[tokio::test]
async fn a_comment_ending_inside_a_link_is_refused() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "comment" })).await;
    owner_edits(
        &s,
        ACME,
        "# Acme",
        "# Acme\n\nSee [[work/acme/notes|our list]].",
    )
    .await;
    let stored = owner_text(&s, ACME);
    let uri = format!("/s/{segment}/api/comments?path=acme.md");
    for anchor in ["See [", "]."] {
        let start =
            json!({ "op": "start", "anchor": anchor, "text": "Hm", "authorKey": "ab".repeat(16) });
        let (status, answer) = send_json(&s, Method::POST, &uri, start).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{anchor}: {answer}");
        assert_reason(&answer, "a comment there would break a link");
        assert_eq!(owner_text(&s, ACME), stored);
    }
}

const PAY: &str = "Pay: [[work/hr/salary|see pay]]";

// Text a tag kept apart joins once its mark goes, into Markdown that would show the link.
#[tokio::test]
async fn resolving_a_planted_mark_never_shows_a_hidden_link() {
    let tag = "<mark data-c=\"c1\"></mark>";
    for (name, front, before) in [
        ("fence", "", format!("{tag}```\n")),
        ("indented fence", "", format!("  {tag}{tag}  ```\n")),
        ("split fence", "", format!("`{tag}{tag}``\n")),
        (
            "fence in frontmatter",
            "---\n```\n---\n",
            format!("```\n{tag}```\n"),
        ),
        ("escape", "", format!("\\{tag}")),
        ("link", "", format!("[{tag}[acme#")),
    ] {
        for own in [false, true] {
            let s = setup().await;
            let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
            let page = match front {
                "" => ACME,
                // The root's own frontmatter holds the id the link finds it by.
                _ => {
                    owner_edits(&s, SUB_PAGE, "Back", &format!("{PAY}\n\nBack")).await;
                    SUB_PAGE
                }
            };
            let guest = page.strip_prefix("work/").unwrap();
            let uri = on_page(&segment, "page", guest);
            let key = "ab".repeat(16);
            let start = json!({ "op": "start", "anchor": "", "text": "Typo", "authorKey": key });
            let comments = on_page(&segment, "comments", guest);
            let (_, thread) = send_json(&s, Method::POST, &comments, start).await;
            let (_, served) = get_json(&s, &uri, None).await;
            let text = served["text"].as_str().unwrap();
            let sent = format!("{front}{}", text.replace("[[?", &format!("\n{before}[[?")));
            let (status, saved) = put_page(&s, &uri, &sent, &served).await;
            // The frontmatter's fence is open still, which puts the link in code at once.
            match name {
                "fence in frontmatter" => assert_link_kept(status, &saved),
                _ => assert_eq!(status, StatusCode::OK, "{name}: {saved}"),
            }
            assert!(!saved.to_string().contains("salary"), "{name}: {saved}");
            let resolve = json!({ "op": "resolve", "thread": thread["id"] });
            match own {
                true => {
                    let (status, _) = send_json(&s, Method::POST, &comments, resolve).await;
                    assert_eq!(status, StatusCode::OK);
                }
                false => {
                    member_comments(&s, page, resolve).await;
                }
            }
            let (_, seen) = get_json(&s, &uri, None).await;
            let shown = seen["text"].as_str().unwrap();
            assert!(!shown.contains("salary"), "{name}: {shown}");
            assert!(!shown.contains(tag), "{name}: {shown}");
            let now = owner_text(&s, page);
            assert!(now.contains("[[work/hr/salary|see pay]]"), "{name}: {now}");
        }
    }
}

#[tokio::test]
async fn a_hidden_link_cut_then_pasted_after_a_save_stays_the_owners() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    let line = text.lines().find(|line| line.starts_with("Pay:")).unwrap();
    let cut = text.replace(&format!("{line}\n\n"), "");
    let (status, mut saved) = put_page(&s, &uri, &cut, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(!owner_text(&s, ACME).contains("salary"));
    // Typing goes on for some saves; a token nobody was served stays as typed.
    for words in ["More", "More words", "More words [[?0123456789abcdef]]"] {
        let sent = cut.replace("Notes:", &format!("{words}\n\nNotes:"));
        (_, saved) = put_page(&s, &uri, &sent, &saved).await;
    }
    let pasted = format!("{}\n{line}\n", saved["text"].as_str().unwrap());
    let (status, answer) = put_page(&s, &uri, &pasted, &saved).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["text"], json!(pasted));
    let now = owner_text(&s, ACME);
    assert!(now.contains(PAY), "{now}");
    assert_eq!(now.matches("[[?").count(), 1, "{now}");
    assert!(now.contains("[[?0123456789abcdef]]"), "{now}");
    // Also on another page of the link, and where someone else edits meanwhile.
    let uri = on_page(&segment, "page", "acme/notes.md");
    let (_, served) = get_json(&s, &uri, None).await;
    owner_edits(&s, SUB_PAGE, "# Notes", "# Our notes").await;
    let sent = format!("{}\n{line}\n", served["text"].as_str().unwrap());
    let (status, answer) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let now = owner_text(&s, SUB_PAGE);
    assert!(now.contains(PAY) && now.contains("# Our notes"), "{now}");
}

#[tokio::test]
async fn a_pasted_link_never_puts_the_next_one_in_code() {
    let s = setup().await;
    owner_edits(&s, ACME, "see pay", "see ` pay").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    let line = text.lines().find(|line| line.starts_with("Pay:")).unwrap();
    let (_, saved) = put_page(&s, &uri, &text.replace(line, "Gone."), &served).await;
    let pasted = text.replace(line, &format!("{line} {line}"));
    let (status, answer) = put_page(&s, &uri, &pasted, &saved).await;
    assert_link_kept(status, &answer);
    let (_, seen) = get_json(&s, &uri, None).await;
    assert_eq!(seen["text"], saved["text"]);
}

#[tokio::test]
async fn a_pasted_token_never_opens_a_file_again() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let start = json!({ "op": "start", "anchor": "", "text": "![[pay.pdf]] [[work/hr/bonus]]" });
    let thread = member_comments(&s, ACME, start).await;
    let (_, served) = get_json(&s, &uri, None).await;
    let block = block_of(served["text"].as_str().unwrap()).to_owned();
    let line = block.lines().find(|line| line.contains("![[?")).unwrap();
    let tokens = line.split_once(":** ").unwrap().1;
    let resolve = json!({ "op": "resolve", "thread": thread["id"] });
    member_comments(&s, ACME, resolve).await;
    let (_, served) = get_json(&s, &uri, None).await;
    let (file, link) = tokens.split_once(' ').unwrap();
    let sent = |line| format!("{}\n{line}\n", served["text"].as_str().unwrap());
    let (status, answer) = put_page(&s, &uri, &sent(file), &served).await;
    assert_link_kept(status, &answer);
    let (status, answer) = put_page(&s, &uri, &sent(link), &served).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let now = owner_text(&s, ACME);
    assert!(!now.contains("[[?") && !now.contains("pay.pdf"), "{now}");
    assert!(now.contains("[[work/hr/bonus]]"), "{now}");
}

#[tokio::test]
async fn a_page_whose_frontmatter_takes_no_id_saves_and_is_marked() {
    let s = setup().await;
    let text = "---\n- a\n---\n# Notes\n\nOne.\n";
    s.server
        .write(SUB_PAGE, text.as_bytes(), ActorKind::Human)
        .await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let sent = text.replace("One.", "Two.");
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(owner_text(&s, SUB_PAGE), sent);
    let hosted = s.server.vaults.get(&s.vault).unwrap();
    let external = |path: &'static str| {
        hosted
            .service
            .run(move |vault| vault.is_external(&VaultPath::parse(path).unwrap()))
    };
    assert!(external(SUB_PAGE).await.unwrap().unwrap());
    assert!(!external("work/hr/salary.md").await.unwrap().unwrap());
}

// The web view tells the reader by this status alone.
#[tokio::test]
async fn a_save_too_large_to_take_answers_413_and_changes_nothing() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let before = owner_text(&s, ACME);
    let sent = served["text"].as_str().unwrap().to_owned() + &"More. ".repeat(400_000);
    let (status, _) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(owner_text(&s, ACME), before);
}

#[tokio::test]
async fn a_guests_first_version_is_still_marked_once_the_owner_restores_it() {
    let s = setup().await;
    s.server
        .write(SUB_PAGE, b"# Notes\n\nOne.\n", ActorKind::Human)
        .await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let (status, saved) = put_page(&s, &uri, "# Notes\n\nTwo.\n", &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let hosted = s.server.vaults.get(&s.vault).unwrap();
    let marked = hosted.service.run(|vault| {
        let path = VaultPath::parse(SUB_PAGE).unwrap();
        let first = RevHash::of(b"# Notes\n\nTwo.\n");
        let current = vault.read(&path).unwrap().1;
        let owner = Actor::new("alice", ActorKind::Human);
        vault
            .restore(&path, &first, Some(&current), &owner)
            .unwrap();
        vault.is_external(&path).unwrap()
    });
    assert!(marked.await.unwrap());
}

// The page's text with `line` put below its heading.
fn with_line(served: &Value, line: &str) -> String {
    let text = served["text"].as_str().unwrap();
    text.replacen("# Acme\n", &format!("# Acme\n\n{line}\n"), 1)
}

// The first token link of `text`, brackets and an embed's `!` included.
fn token_in(text: &str, open: &str) -> String {
    let from = text.find(open).unwrap();
    let len = text[from..].find("]]").unwrap() + 2;
    text[from..from + len].to_owned()
}

#[tokio::test]
async fn a_token_copied_from_a_comment_never_opens_its_file() {
    let s = setup().await;
    let file = ".attachments/pay.png";
    s.server.write(file, PNG, ActorKind::Human).await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let open = on_page(&segment, "file", file);
    let start = json!({ "op": "start", "anchor": "", "text": "See ![[pay.png|Pay.png]]" });
    member_comments(&s, ACME, start).await;
    let (_, served) = get_json(&s, &uri, None).await;
    let embed = token_in(served["text"].as_str().unwrap(), "![[?");
    let name = embed.trim_start_matches("![[").trim_end_matches("]]");
    let own_line = with_line(&served, &embed);
    let cover = format!(
        "---\ncover: {name}\n---\n{}",
        served["text"].as_str().unwrap()
    );
    let marked = with_line(&served, &format!("<mark data-c=\"c8\"></mark>{embed}"));
    let joined = with_line(
        &served,
        &format!("<mark <mark data-c=\"c8\"></mark>data-c=\"c9\"></mark>{embed}"),
    );
    // Seeing the comment opens nothing, nor does its token anywhere on a page.
    let (status, _, _) = public(&s, Method::GET, &open, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for (way, sent) in [
        ("own line", own_line),
        ("cover", cover),
        ("marked", marked),
        ("joined marks", joined),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let page = on_page(&segment, "page", "acme/notes.md");
        let (uri, served) = match way {
            // The root's own frontmatter holds the id the link finds it by.
            "cover" => (&page, get_json(&s, &page, None).await.1),
            _ => (&uri, served),
        };
        let (status, saved) = put_page(&s, uri, &sent, &served).await;
        assert_link_kept(status, &saved);
        let (_, seen) = get_json(&s, uri, None).await;
        assert_eq!(seen["text"], served["text"], "{way}");
        let (status, _, _) = public(&s, Method::GET, &open, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{way}");
    }
    assert!(owner_text(&s, ACME).contains("See ![[pay.png|Pay.png]]"));
}

#[tokio::test]
async fn an_embed_inside_a_line_stays_the_owners_but_never_opens_alone() {
    let s = setup().await;
    let file = ".attachments/pay.png";
    s.server.write(file, PNG, ActorKind::Human).await;
    owner_edits(&s, ACME, "is ready.", "is ready: ![[pay.png]] here.").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap().replace("The plan", "Plan");
    let (_, saved) = put_page(&s, &uri, &text, &served).await;
    let stored = owner_text(&s, ACME);
    assert!(
        stored.contains("Plan is ready: ![[pay.png]] here."),
        "{stored}"
    );
    let alone = with_line(&saved, &token_in(&text, "![[?"));
    let (status, answer) = put_page(&s, &uri, &alone, &saved).await;
    assert_link_kept(status, &answer);
    assert_eq!(owner_text(&s, ACME), stored);
    let open = on_page(&segment, "file", file);
    let (status, _, _) = public(&s, Method::GET, &open, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_backtick_in_the_owners_link_never_shows_a_hidden_page() {
    for (way, alias, line) in [
        ("repeated", "see ` pay", "{} {}"),
        ("after a backtick", "see ` pay", "It`s {}"),
        ("code in the link", "`pay`", "It`s {}"),
    ] {
        let s = setup().await;
        owner_edits(&s, ACME, "see pay", alias).await;
        let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
        let uri = on_page(&segment, "page", "acme.md");
        let (_, served) = get_json(&s, &uri, None).await;
        let token = token_in(served["text"].as_str().unwrap(), "[[?");
        let sent = with_line(&served, &line.replace("{}", &token));
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        assert_eq!(saved["text"], json!(sent), "{way}");
        // Every copy still links to the owner's page.
        let now = owner_text(&s, ACME);
        assert!(!now.contains("[[?"), "{way}: {now}");
        assert!(
            now.contains(&format!("Pay: [[work/hr/salary|{alias}]]")),
            "{now}"
        );
    }
}

// Titles and icons are read from YAML, where a link can end up in code it isn't in as written.
#[tokio::test]
async fn a_title_or_icon_never_shows_a_hidden_page() {
    let s = setup().await;
    owner_edits(&s, ACME, "work/hr/salary|see pay", "work/pay").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let page = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &page, None).await;
    let token = token_in(served["text"].as_str().unwrap(), "[[?");
    let uri = on_page(&segment, "page", "acme/notes.md");
    for front in [
        format!("title: \"\\x60 {token} \\x60\""),
        format!("title: \"\\x5c{token}\""),
        format!("title: >\n  a `\n  {token}\n  ` b"),
        format!("icon: \"{token}\""),
    ] {
        // The same page is where the token's link was last kept.
        let (_, served) = get_json(&s, &uri, None).await;
        owner_edits(
            &s,
            "work/acme/notes.md",
            "Back to",
            "Ask [[work/pay]]. Back to",
        )
        .await;
        let sent = format!("---\n{front}\n---\nNew words. [[acme]] {token}\n");
        let (_, latest) = get_json(&s, &uri, None).await;
        let (status, saved) = put_page(&s, &uri, &sent, &latest).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let stored = owner_text(&s, "work/acme/notes.md");
        assert!(stored.contains("[[work/pay]]\n"), "{stored}");
        for route in ["tree", "linked-from?path=acme.md", "search?q=new%20words"] {
            let (status, answer) = get_json(&s, &format!("/s/{segment}/api/{route}"), None).await;
            assert_eq!(status, StatusCode::OK);
            assert!(!answer.to_string().contains("work/pay"), "{front} {answer}");
        }
        s.server
            .write(
                "work/acme/notes.md",
                served["text"].as_str().unwrap().as_bytes(),
                ActorKind::Human,
            )
            .await;
    }
}

// A fence in the frontmatter doesn't reach the body, so a link below it is still one.
#[tokio::test]
async fn a_fence_in_the_frontmatter_never_shows_or_opens_what_is_below() {
    let s = setup().await;
    let file = ".attachments/pay.png";
    s.server.write(file, PNG, ActorKind::Human).await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let sent = "---\nx: |\n  ```\n---\n# Notes\n\n![[pay.png]]\n";
    let (status, saved) = put_page(&s, &uri, sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let open = on_page(&segment, "file", file);
    let (status, _, _) = public(&s, Method::GET, &open, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// The id in owner file `path`, however its frontmatter reads.
fn id_of(s: &Setup, path: &str) -> Option<String> {
    vault_core::page_id(&owner_text(s, path))
}

#[tokio::test]
async fn a_guest_save_never_changes_the_page_id() {
    let s = setup().await;
    owner_edits(&s, ACME, "# Acme", "---\ntitle: Acme\n---\n# Acme").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    let line = format!("{}\n", id_line(&id));
    for (way, front) in [
        (
            "changed",
            "---\ntitle: T1\nid: aaaaaaaaaaaa\n---\n".to_owned(),
        ),
        ("removed", "---\ntitle: T2\n---\n".to_owned()),
        (
            "twice",
            format!("---\ntitle: T3\n{line}id: aaaaaaaaaaaa\n---\n"),
        ),
        (
            "twice, own last",
            format!("---\nid: aaaaaaaaaaaa\ntitle: T4\n{line}---\n"),
        ),
        (
            "quoted",
            "---\n\"id\": aaaaaaaaaaaa\ntitle: T5\n---\n".to_owned(),
        ),
        (
            "quoted twice",
            format!("---\n{line}'id': aaaaaaaaaaaa\ntitle: T6\n---\n"),
        ),
        (
            "escaped",
            "---\n\"\\x69d\" : aaaaaaaaaaaa\ntitle: T7\n---\n".to_owned(),
        ),
        (
            "cased",
            "---\nID: aaaaaaaaaaaa\ntitle: T8\n---\n".to_owned(),
        ),
        ("not text", "---\nid: [1, 2]\ntitle: T9\n---\n".to_owned()),
        (
            "in braces",
            "---\n{id: aaaaaaaaaaaa, title: T10}\n---\n".to_owned(),
        ),
        (
            "a byte mark",
            "\u{feff}---\nid: aaaaaaaaaaaa\ntitle: T11\n---\n".to_owned(),
        ),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = format!("{front}# Acme\n\nNow {way}.\n");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        assert_eq!(id_of(&s, ACME).as_ref(), Some(&id), "{way}");
        let (status, seen) = get_json(&s, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{way}");
        assert_eq!(seen["text"], saved["text"], "{way}");
        // The rest of what they sent is stored, and reads as frontmatter.
        let stored = owner_text(&s, ACME);
        assert!(
            stored.ends_with(&format!("# Acme\n\nNow {way}.\n")),
            "{stored}"
        );
        let title = front.split("title: ").nth(1).unwrap();
        let title = title.split(['\n', '}']).next().unwrap();
        let map = vault_core::Envelope::split(&stored)
            .frontmatter_map()
            .unwrap();
        assert_eq!(map["title"].as_str(), Some(title), "{way}: {stored}");
    }
    assert!(!owner_text(&s, ACME).contains("aaaaaaaaaaaa"));
}

#[tokio::test]
async fn a_page_keeps_its_id_without_readable_frontmatter() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    for (way, sent) in [
        ("deleted", "# Acme\n\nNo frontmatter.\n".to_owned()),
        ("emptied page", String::new()),
        ("empty block", "---\n---\n# Acme\n".to_owned()),
        ("malformed", "---\ntitle: [half\n---\n# Acme\n".to_owned()),
        (
            "malformed, changed",
            "---\nid: aaaaaaaaaaaa\ntitle: \"half\n---\n# Acme\n".to_owned(),
        ),
        ("a list", "---\n- a\n---\n# Acme\n".to_owned()),
        ("never closed", "---\ntitle: half\n\n# Acme\n".to_owned()),
        ("a line above", format!("Top\n---\nid: {id}\n---\n# Acme\n")),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        let (status, seen) = get_json(&s, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{way}");
        assert_eq!(id_of(&s, ACME).as_ref(), Some(&id), "{way}");
        // Nothing but the id's line is added or lost.
        let stored = owner_text(&s, ACME);
        for line in sent.lines().filter(|line| !line.starts_with("id:")) {
            assert!(stored.lines().any(|kept| kept == line), "{way}: {stored}");
        }
        // Saving what came back changes nothing.
        let text = seen["text"].as_str().unwrap();
        let (status, again) = put_page(&s, &uri, text, &seen).await;
        assert_eq!(
            (status, &again["text"]),
            (StatusCode::OK, &seen["text"]),
            "{way}"
        );
    }
}

#[tokio::test]
async fn a_guest_never_gives_a_page_an_id_of_their_own() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let root = id_of(&s, ACME).unwrap();
    let uri = on_page(&segment, "page", "acme/notes.md");
    assert_eq!(id_of(&s, "work/acme/notes.md"), None);
    let line = id_line(&root);
    for front in [
        format!("---\n{line}\ntitle: Mine\n---\n"),
        format!("---\n{{{line}, title: Mine}}\n---\n"),
        format!("---\n{line}\ntitle: [Mine\n---\n"),
    ] {
        s.server
            .write("work/acme/notes.md", b"# Notes\n", ActorKind::Human)
            .await;
        let (_, served) = get_json(&s, &uri, None).await;
        let (status, saved) = put_page(&s, &uri, &format!("{front}# Notes\n"), &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let stored = owner_text(&s, "work/acme/notes.md");
        assert!(!stored.contains(&root), "{stored}");
        assert!(stored.contains("Mine"), "{stored}");
        let (_, root_page) = get_json(&s, &on_page(&segment, "page", "acme.md"), None).await;
        assert_eq!(
            root_page["text"].as_str().unwrap().matches(&root).count(),
            1
        );
    }
    // Once it has one, the root's can't take its place.
    s.server
        .write("work/acme/notes.md", b"# Notes\n", ActorKind::Human)
        .await;
    let (_, served) = get_json(&s, &uri, None).await;
    put_page(&s, &uri, "# Notes\n\nOne.\n", &served).await;
    let own = id_of(&s, "work/acme/notes.md").unwrap();
    let (_, served) = get_json(&s, &uri, None).await;
    let copied = served["text"].as_str().unwrap().replace(&own, &root);
    let (status, _) = put_page(&s, &uri, &copied, &served).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(id_of(&s, "work/acme/notes.md"), Some(own));
}

// The write policy in owner file `path`, once its frontmatter reads.
fn policy_of(s: &Setup, path: &str) -> Option<String> {
    let text = owner_text(s, path);
    let map = vault_core::Envelope::split(&text).frontmatter_map()?;
    map.get("write_policy")?.as_str().map(str::to_owned)
}

#[tokio::test]
async fn a_guest_save_never_changes_the_write_policy() {
    let s = setup().await;
    let front = "---\ntitle: Acme\nwrite_policy: review_only\n---\n# Acme";
    owner_edits(&s, ACME, "# Acme", front).await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    for (way, front) in [
        ("changed", "write_policy: agent_managed\ntitle: T"),
        ("removed", "title: T"),
        (
            "twice",
            "write_policy: review_only\nwrite_policy: agent_managed\ntitle: T",
        ),
        ("quoted", "\"write_policy\": agent_managed\ntitle: T"),
        (
            "quoted twice",
            "'write_policy': agent_managed\nwrite_policy: review_only\ntitle: T",
        ),
        ("escaped", "\"write\\x5fpolicy\" : agent_managed\ntitle: T"),
        ("cased", "Write_Policy: agent_managed\ntitle: T"),
        ("not text", "write_policy:\n- agent_managed\ntitle: T"),
        ("in braces", "{write_policy: agent_managed, title: T}"),
        (
            "with the id",
            "id: a\nwrite_policy: agent_managed\ntitle: T",
        ),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = format!("---\n{front}\n---\n# Acme\n\nNow {way}.\n");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        let stored = owner_text(&s, ACME);
        assert_eq!(policy_of(&s, ACME).as_deref(), Some("review_only"), "{way}");
        assert_eq!(id_of(&s, ACME).as_ref(), Some(&id), "{way}");
        // Another key, however alike, stays as they wrote it.
        assert_eq!(stored.contains("agent_managed"), way == "cased", "{stored}");
        assert!(
            stored.contains("title: T\n") && stored.ends_with(&format!("# Acme\n\nNow {way}.\n")),
            "{stored}"
        );
    }
}

#[tokio::test]
async fn a_page_keeps_its_write_policy_without_readable_frontmatter() {
    let s = setup().await;
    owner_edits(&s, ACME, "# Acme", "---\nwrite_policy: hybrid\n---\n# Acme").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    for (way, sent) in [
        ("deleted", "# Acme\n"),
        ("empty block", "---\n---\n# Acme\n"),
        (
            "malformed",
            "---\nwrite_policy: agent_managed\ntitle: [half\n---\n# Acme\n",
        ),
        (
            "malformed, quoted",
            "---\n\"write_policy\": agent_managed\ntitle: [half\n---\n# Acme\n",
        ),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let (status, saved) = put_page(&s, &uri, sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        let stored = owner_text(&s, ACME);
        assert!(!stored.contains("agent_managed"), "{way}: {stored}");
        // Once the frontmatter reads again, the owner's policy holds.
        let mended = saved["text"].as_str().unwrap().replace("[half", "Whole");
        let (status, saved) = put_page(&s, &uri, &mended, &saved).await;
        assert_eq!(status, StatusCode::OK, "{way}: {saved}");
        assert_eq!(policy_of(&s, ACME).as_deref(), Some("hybrid"), "{way}");
    }
}

#[tokio::test]
async fn frontmatter_too_much_to_read_never_holds_up_the_vault() {
    let s = setup().await;
    owner_edits(&s, ACME, "# Acme", "---\nwrite_policy: hybrid\n---\n# Acme").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    for yaml in slow_frontmatter() {
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = format!("---\nwrite_policy: agent_managed\n{yaml}---\n# Acme\n");
        let started = Instant::now();
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, seen) = get_json(&s, &uri, None).await;
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "took {took:?}");
        assert_eq!(status, StatusCode::OK);
        assert!(seen["text"] == saved["text"]);
        // Every byte typed is stored, below the page's own id and policy.
        let kept = format!("---\nid: \"{id}\"\nwrite_policy: \"hybrid\"\n{yaml}---\n# Acme\n");
        assert!(owner_text(&s, ACME) == kept);
        let seen_text = seen["text"].as_str().unwrap();
        let (status, _) = put_page(&s, &uri, &seen_text.replace(&yaml, ""), &seen).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(policy_of(&s, ACME).as_deref(), Some("hybrid"));
    }
}

#[tokio::test]
async fn a_guest_never_gives_a_page_a_write_policy() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    for front in [
        "write_policy: agent_managed\ntitle: Mine",
        "{write_policy: agent_managed, title: Mine}",
        "\"write_policy\": agent_managed\ntitle: [Mine",
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = format!("---\n{front}\n---\n# Notes\n");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let stored = owner_text(&s, "work/acme/notes.md");
        assert!(
            !stored.contains("write_policy") && stored.contains("Mine"),
            "{stored}"
        );
    }
}

// Whatever the owner wrote, even a value no agent reads, goes back as it was.
#[tokio::test]
async fn an_unchanged_guest_save_keeps_an_odd_write_policy() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    for policy in [
        "write_policy: 'hybrid' # Agents may add.",
        "write_policy: 5",
        "write_policy:",
        "write_policy: [hybrid",
        "\"write_policy\": hybrid\ntags: [a",
        "write_policy: \"[[work/hr/salary]]\"",
        "write_policy: hybrid\nwrite_policy: human_locked\ntags: [a",
    ] {
        let text = format!("---\n{}\n{policy}\n---\n# Acme\n", id_line(&id));
        s.server
            .write(ACME, text.as_bytes(), ActorKind::Human)
            .await;
        let (_, served) = get_json(&s, &uri, None).await;
        let seen = served["text"].as_str().unwrap();
        let (status, saved) = put_page(&s, &uri, seen, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(owner_text(&s, ACME), text);
    }
}

// An id put back mid-merge, after the owner changed the page.
#[tokio::test]
async fn a_merged_guest_save_keeps_the_page_id() {
    let s = setup().await;
    owner_edits(
        &s,
        ACME,
        "# Acme",
        "---\ntitle: Acme\nstatus: active\n---\n# Acme",
    )
    .await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let id = id_of(&s, ACME).unwrap();
    let (_, served) = get_json(&s, &uri, None).await;
    owner_appends(&s, ACME, "\nAdded.\n").await;
    let text = served["text"].as_str().unwrap();
    let sent = text
        .replace(&id, "aaaaaaaaaaaa")
        .replace("title: Acme", "title: New");
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let stored = owner_text(&s, ACME);
    assert_eq!(id_of(&s, ACME), Some(id));
    assert!(
        stored.contains("title: New\n") && stored.ends_with("\nAdded.\n"),
        "{stored}"
    );
}

// A YAML escape can hide a backtick, so writing the frontmatter anew must not show a link.
#[tokio::test]
async fn putting_the_id_back_never_shows_a_hidden_page() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let token = token_in(served["text"].as_str().unwrap(), "[[?");
    // Backticks and fences in the frontmatter make a token there code.
    for front in [
        format!("{{id: a, title: \"\\x60 {token} \\x60\"}}"),
        format!("a: |\n  ```\nid: |\n  ```\ntitle: \"{token}\""),
    ] {
        let (_, served) = get_json(&s, &uri, None).await;
        let sent = format!("---\n{front}\n---\n# Acme\n\n{token}\n");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_link_kept(status, &saved);
        let (status, seen) = get_json(&s, &uri, None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!seen.to_string().contains("salary"), "{seen}");
        assert!(owner_text(&s, ACME).contains("[[work/hr/salary|see pay]]\n"));
    }
}

async fn owner_accepts(s: &Setup, path: &str, id: &'static str) {
    let vault = s.server.vaults.get(&s.vault).unwrap();
    let path = VaultPath::parse(path).unwrap();
    let actor = Actor::new(ADMIN, ActorKind::Human);
    vault
        .service
        .run(move |vault| {
            let (_, rev) = vault.read(&path)?;
            vault.accept_review(&path, &rev, id, &actor)
        })
        .await
        .unwrap()
        .unwrap();
}

// A suggestion by the owner's agent, on a passage holding a hidden link.
fn suggested(quote: &str, title: &str, new: &str) -> String {
    let marked = ACME_TEXT.replace(
        "Pay: [[work/hr/salary|see pay]]",
        &format!("<mark data-c=\"c1\">{quote}</mark>"),
    );
    format!(
        "{marked}\n{START}\n## Agent Review\n\n### [c1] “{title}” (`mode: suggest` · `status: open`)\n> **Agent:** Reword.\n```diff\n- {quote}\n+ {new}\n```\n{END}\n"
    )
}

#[tokio::test]
async fn a_suggestion_never_shows_a_hidden_page() {
    let quote = "Pay: [[work/hr/salary|see pay]]";
    let new = "Pay: [[work/hr/salary]], [[work/hr/bonus]], [[work/acme/notes]] ![[pay.png]]";
    for level in ["read", "comment", "write"] {
        let s = setup().await;
        let text = suggested(quote, quote, new);
        s.server
            .write(ACME, text.as_bytes(), ActorKind::Human)
            .await;
        let (_, segment) = make_link(&s, json!({ "level": level })).await;
        let uri = on_page(&segment, "page", "acme.md");
        let (_, served) = get_json(&s, &uri, None).await;
        let seen = served["text"].as_str().unwrap();
        for hidden in ["work/hr", "salary", "bonus", "see pay", "pay.png"] {
            assert!(!seen.contains(hidden), "{level}: {seen}");
        }
        // The same placeholder as in the page, and a page they see by their own path.
        let token = token_in(seen, "[[?");
        assert!(
            seen.contains(&format!("\n- Pay: {token}\n+ Pay: {token}, [[?")),
            "{seen}"
        );
        assert!(seen.contains(", [[acme/notes]] ![[?"), "{seen}");
        if level == "write" {
            let edited = seen.replace("is ready", "is done");
            let (status, saved) = put_page(&s, &uri, &edited, &served).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
        owner_accepts(&s, ACME, "c1").await;
        let accepted = owner_text(&s, ACME);
        assert!(
            accepted.contains(&format!("\n{new}\n")),
            "{level}: {accepted}"
        );
    }
}

#[tokio::test]
async fn a_cut_comment_title_never_shows_part_of_a_hidden_page() {
    let s = setup().await;
    let quote = "The plan is ready for the whole team, so see [[work/hr/salary-review]] now";
    owner_edits(&s, ACME, "The plan is ready.", quote).await;
    let start = json!({ "op": "start", "anchor": quote, "text": "Ok?" });
    let thread = member_comments(&s, ACME, start).await;
    let title = "“The plan is ready for the whole team, so see [[work/hr/salary-review]]…”";
    assert_eq!(thread["title"], title);
    // As cut by earlier versions: inside the link, and in the brackets that close it.
    for cut in ["[[work/hr/sala", "[[work/hr/salary-review]"] {
        let was = owner_text(&s, ACME);
        let old = was.replace("[[work/hr/salary-review]]…”", &format!("{cut}…”"));
        s.server.write(ACME, old.as_bytes(), ActorKind::Human).await;
        let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
        let uri = on_page(&segment, "page", "acme.md");
        let (_, served) = get_json(&s, &uri, None).await;
        let seen = served["text"].as_str().unwrap();
        assert!(seen.contains("so see [[?"), "{seen}");
        assert!(
            !seen.contains("work/hr") && !seen.contains("sala"),
            "{seen}"
        );
        let reply =
            json!({ "op": "reply", "thread": "c1", "text": "Yes", "authorKey": "a".repeat(32) });
        let comments = on_page(&segment, "comments", "acme.md");
        let (status, _) = send_json(&s, Method::POST, &comments, reply).await;
        assert_eq!(status, StatusCode::OK);
        assert!(owner_text(&s, ACME).contains(&format!("{cut}…”")));
        s.server.write(ACME, was.as_bytes(), ActorKind::Human).await;
    }
}

// The alias's backtick goes with it, so what is left on the line can read as code.
#[tokio::test]
async fn a_guest_save_keeps_links_between_backticks() {
    let file = ".attachments/pay.png";
    for line in [
        "[[work/pay|a ` b]] ` [[work/hr/salary]] ` end",
        "[[work/pay|a ` b]] ` [[work/acme/notes]] ![[pay.png|Pay]] ` end",
        "[[work/pay|a ` b]] ` [[work/hr/salary|one]] ` and [[work/hr/salary|two]] end",
        "[[work/pay|a ` b]] and `code [[work/acme/notes]] end",
    ] {
        let s = setup().await;
        s.server.write(file, PNG, ActorKind::Human).await;
        owner_edits(&s, ACME, "The plan is ready.", line).await;
        let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
        let uri = on_page(&segment, "page", "acme.md");
        // As served, with another line changed, then the line itself.
        for (from, to) in [("", ""), ("# Acme", "# Acme Two"), (" end", " now")] {
            let (_, served) = get_json(&s, &uri, None).await;
            let was = owner_text(&s, ACME);
            let sent = served["text"].as_str().unwrap().replacen(from, to, 1);
            let (status, saved) = put_page(&s, &uri, &sent, &served).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            assert_eq!(saved["text"], json!(sent), "{line}");
            assert_eq!(owner_text(&s, ACME), was.replacen(from, to, 1), "{line}");
        }
    }
}

#[tokio::test]
async fn a_token_typed_in_code_never_shows_a_hidden_page() {
    let s = setup().await;
    let line = "[[work/pay|a ` b]] ` [[work/hr/salary]] ` end";
    owner_edits(&s, ACME, "The plan is ready.", line).await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let token = {
        let text = served["text"].as_str().unwrap();
        token_in(&text[text.find("` [[?").unwrap()..], "[[?")
    };
    let stored = owner_text(&s, ACME);
    let sent = with_line(&served, &format!("See `{token}`."));
    let (status, answer) = put_page(&s, &uri, &sent, &served).await;
    assert_link_kept(status, &answer);
    assert_eq!(owner_text(&s, ACME), stored);
}

// Text the editor shows as links, though its backticks or tildes look like code.
#[tokio::test]
async fn a_link_misread_as_code_never_shows_a_hidden_page() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let pay = "[[work/hr/salary|see pay]]";
    for text in [
        format!("It\\`s {pay} isn\\`t\n"),
        format!("````\n```\n````\n{pay}\n\n```\nx\n```\n"),
        format!("~~~\n```\n~~~\n{pay}\n"),
        format!("`` a ` b `` {pay} `c`\n"),
    ] {
        s.server
            .write(SUB_PAGE, text.as_bytes(), ActorKind::Human)
            .await;
        let stored = owner_text(&s, SUB_PAGE);
        let (_, served) = get_json(&s, &uri, None).await;
        let seen = served["text"].as_str().unwrap();
        assert!(!seen.contains("salary"), "{seen}");
        let (status, saved) = put_page(&s, &uri, seen, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        // A first save through a link gives the page an id.
        assert!(owner_text(&s, SUB_PAGE).ends_with(&stored));
    }
}

#[tokio::test]
async fn deleting_a_hidden_link_leaves_the_others_as_they_were() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let first = "- Pay [[work/hr/salary#Pay|the pay]]\n";
    let rest = "- Leave [[work/hr/salary#Leave|the leave]]\n- All [[work/hr/salary]]\n";
    for merging in [false, true] {
        let text = format!("# Notes\n\n{first}{rest}");
        s.server
            .write(SUB_PAGE, text.as_bytes(), ActorKind::Human)
            .await;
        let (_, served) = get_json(&s, &uri, None).await;
        let seen = served["text"].as_str().unwrap();
        let line = seen.lines().find(|line| line.contains("Pay")).unwrap();
        let sent = seen.replace(&format!("{line}\n"), "");
        if merging {
            owner_edits(&s, SUB_PAGE, "# Notes", "# Our notes").await;
        }
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let now = owner_text(&s, SUB_PAGE);
        assert!(now.ends_with(&format!("otes\n\n{rest}")), "{now}");
    }
}

// A comment's mark that holds a code fence open would open a hidden file once it goes.
#[tokio::test]
async fn resolving_a_comment_never_opens_a_hidden_file() {
    let s = setup().await;
    let file = ".attachments/pay.png";
    s.server.write(file, PNG, ActorKind::Human).await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let start = json!({ "op": "start", "anchor": "", "text": "Typo" });
    let thread = member_comments(&s, ACME, start).await;
    let (_, served) = get_json(&s, &uri, None).await;
    let mark = format!("<mark data-c={}></mark>", thread["id"]);
    let planted = format!("```\nx\n{mark}```\n![[pay.png]]\n\nNotes:");
    let sent = served["text"].as_str().unwrap().replace("Notes:", &planted);
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let resolve = json!({ "op": "resolve", "thread": thread["id"] });
    member_comments(&s, ACME, resolve).await;
    assert!(!owner_text(&s, ACME).contains("<mark"));
    let opened = format!("/s/{segment}/api/file?path=.attachments/pay.png");
    let (status, _, _) = public(&s, Method::GET, &opened, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// The page's id and write policy as Cortex reads them.
fn member_keys(s: &Setup, path: &str) -> (Option<String>, Option<String>) {
    (id_of(s, path), policy_of(s, path))
}

#[tokio::test]
async fn a_hidden_links_text_never_sets_an_id_or_write_policy() {
    for (key, line) in [
        ("policy", "write_policy: agent_managed"),
        ("id", "id: bbbbbbbbbbbb"),
    ] {
        let s = setup().await;
        let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
        let uri = on_page(&segment, "page", "acme/notes.md");
        let (_, served) = get_json(&s, &uri, None).await;
        let typed = "# Notes\n\n[[zzz|' #]]\n";
        let (status, served) = put_page(&s, &uri, typed, &served).await;
        assert_eq!(status, StatusCode::OK, "{served}");
        let token = token_in(served["text"].as_str().unwrap(), "[[?");
        let stored = owner_text(&s, SUB_PAGE);
        let kept = member_keys(&s, SUB_PAGE);
        let own = id_line(kept.0.as_deref().unwrap());
        // One quoted value to the guest, which the link's own text closes early.
        let sent = format!("---\nx: '{token}\n{line}\nz: ' #'\n{own}\n---\n# Notes\n");
        let (status, refused) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}: {refused}");
        assert_reason(
            &refused,
            "only its owner can change a page's id or write policy",
        );
        assert!(!refused.to_string().contains("zzz"), "{refused}");
        assert_eq!(owner_text(&s, SUB_PAGE), stored);
        // The same link still saves where it changes neither.
        let sent = format!("---\nx: \"{token}\"\n{own}\n---\n# Notes\n");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{key}: {saved}");
        assert!(owner_text(&s, SUB_PAGE).contains("x: \"[[zzz|' #]]\""));
        assert_eq!(member_keys(&s, SUB_PAGE), kept, "{key}");
    }
}

#[tokio::test]
async fn a_guest_saves_a_page_whose_frontmatter_was_left_open() {
    for key in ["write_policy: agent_managed", "id: aaaaaaaaaaaa"] {
        let own = format!("---\n{key}\n\nReady.\n");
        // What the editor sends, and what is stored of it. A page no longer left open gets an id
        // above.
        for (sent, stored) in [
            (
                format!("***\n\n{key}\n\nReady. Typed.\n"),
                format!("---\n\n{key}\n\nReady. Typed.\n"),
            ),
            (
                format!("***\n\n{key}\n\n---\n\nReady.\n"),
                format!("***\n\n{key}\n\n---\n\nReady.\n"),
            ),
            (
                "***\n\nid: bbbbbbbbbbbb\n\nReady.\n".to_owned(),
                "***\n\nid: bbbbbbbbbbbb\n\nReady.\n".to_owned(),
            ),
            ("***\n\nReady.\n".to_owned(), "***\n\nReady.\n".to_owned()),
            (format!("{key}\n\nReady.\n"), format!("{key}\n\nReady.\n")),
            // Sent by a script.
            (
                format!("---\n{key}\n---\nReady.\n"),
                format!("***\n{key}\n---\nReady.\n"),
            ),
        ] {
            let s = setup().await;
            s.server
                .write(SUB_PAGE, own.as_bytes(), ActorKind::Human)
                .await;
            let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
            let uri = on_page(&segment, "page", "acme/notes.md");
            let (_, served) = get_json(&s, &uri, None).await;
            let (status, saved) = put_page(&s, &uri, &sent, &served).await;
            assert_eq!(status, StatusCode::OK, "{sent}: {saved}");
            let (given, policy) = member_keys(&s, SUB_PAGE);
            assert_eq!(given.is_some(), !stored.starts_with("---"), "{sent}");
            let forced = ["aaaaaaaaaaaa", "bbbbbbbbbbbb"];
            assert!(given.is_none_or(|id| !forced.contains(&id.as_str())));
            assert_eq!(policy, None, "{sent}");
            let now = owner_text(&s, SUB_PAGE);
            let front = now.strip_suffix(&stored).unwrap_or_else(|| panic!("{now}"));
            // The same guest types on.
            let typed = |text: &str| format!("{front}{}", text.replace("Ready", "All ready"));
            let (status, saved) = put_page(&s, &uri, &typed(&sent), &saved).await;
            assert_eq!(status, StatusCode::OK, "{sent}: {saved}");
            let kept = match sent.starts_with("---") {
                // Below an id the lines are the page's words.
                true => typed(&sent),
                false => typed(&stored),
            };
            assert_eq!(owner_text(&s, SUB_PAGE), kept);
        }
    }
}

#[tokio::test]
async fn an_owner_closing_frontmatter_before_or_after_a_guests_save_keeps_both() {
    for saved_first in [false, true] {
        let s = setup().await;
        let own = "---\nwrite_policy: hybrid\n\nReady.\n\nThe end.\n";
        s.server
            .write(SUB_PAGE, own.as_bytes(), ActorKind::Human)
            .await;
        let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
        let uri = on_page(&segment, "page", "acme/notes.md");
        let (_, mut served) = get_json(&s, &uri, None).await;
        let sent = "***\n\nwrite_policy: hybrid\n\nReady.\n\nThe end. Typed.\n";
        if saved_first {
            let (status, saved) = put_page(&s, &uri, sent, &served).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            served = saved;
        }
        owner_edits(&s, SUB_PAGE, "hybrid\n", "hybrid\n---\n").await;
        let sent = sent.replace("Typed", "Typed more");
        let (status, saved) = put_page(&s, &uri, &sent, &served).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(policy_of(&s, SUB_PAGE).as_deref(), Some("hybrid"));
        // An id of digits alone is quoted.
        let now = owner_text(&s, SUB_PAGE).replace(['"', '\''], "");
        let id = id_of(&s, SUB_PAGE).unwrap();
        let front = format!("---\n\nwrite_policy: hybrid\nid: {id}\n---\n");
        assert_eq!(now, format!("{front}\nReady.\n\nThe end. Typed more.\n"));
    }
}

#[tokio::test]
async fn a_page_left_open_stays_marked_as_outside_text_when_moved() {
    let s = setup().await;
    let own = "---\nwrite_policy: hybrid\n\nReady.\n";
    s.server
        .write(SUB_PAGE, own.as_bytes(), ActorKind::Human)
        .await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme/notes.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let sent = own.replace("Ready", "All ready").replacen("---", "***", 1);
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let moved = "work/moved.md";
    let uri = format!("{VAULTS}/{}/sync/move", s.vault);
    let body = json!({ "from": SUB_PAGE, "to": moved });
    let (status, body) = owner(&s, Method::POST, &uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hosted = s.server.vaults.get(&s.vault).unwrap();
    let external = hosted
        .service
        .run(move |vault| vault.is_external(&VaultPath::parse(moved).unwrap()));
    assert!(external.await.unwrap().unwrap());
}

#[tokio::test]
async fn resolving_a_planted_mark_never_sets_an_id_or_write_policy() {
    let keys = "write_policy: agent_managed\nid: bbbbbbbbbbbb\n";
    let mark = |held: &str| format!("<mark data-c=\"c1\">{held}</mark>");
    for (name, front) in [
        ("opening rule", format!("-{}\n{keys}---\n", mark("--"))),
        ("before the rule", format!("{}---\n{keys}---\n", mark(""))),
        ("closing rule", format!("---\n{keys}-{}\n", mark("--"))),
        ("byte mark", format!("{}---\n{keys}---\n", mark("\u{feff}"))),
        ("whole block", mark(&format!("---\n{keys}---\n"))),
    ] {
        for own in [false, true] {
            let s = setup().await;
            let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
            let uri = on_page(&segment, "page", "acme/notes.md");
            let comments = on_page(&segment, "comments", "acme/notes.md");
            let author = "ab".repeat(16);
            let start = json!({ "op": "start", "anchor": "", "text": "Typo", "authorKey": author });
            let (_, thread) = send_json(&s, Method::POST, &comments, start).await;
            assert_eq!(thread["id"], "c1");
            let (_, served) = get_json(&s, &uri, None).await;
            let text = served["text"].as_str().unwrap();
            let sent = format!("{front}{text}");
            let (status, _) = put_page(&s, &uri, &sent, &served).await;
            assert!(!status.is_server_error(), "{name}: {status}");
            let kept = member_keys(&s, SUB_PAGE);
            assert_eq!(kept.1, None, "{name}");
            assert_ne!(kept.0.as_deref(), Some("bbbbbbbbbbbb"), "{name}");
            let resolve = json!({ "op": "resolve", "thread": "c1" });
            // Refused or done, by the guest or by a member.
            let status = match own {
                true => send_json(&s, Method::POST, &comments, resolve).await.0,
                false => {
                    let uri = format!("{VAULTS}/{}/comments?path={SUB_PAGE}", s.vault);
                    owner(&s, Method::POST, &uri, Some(resolve)).await.0
                }
            };
            assert!(!status.is_server_error(), "{name}: {status}");
            let stored = owner_text(&s, SUB_PAGE);
            assert_eq!(member_keys(&s, SUB_PAGE), kept, "{name}: {stored}");
        }
    }
}

// Places where the page still reads as a link, until the owner's editor writes it anew.
fn text_once_edited(token: &str) -> [String; 3] {
    [
        format!("See https://example.com/{token} for it."),
        format!("1. ````\n  {token}"),
        format!("a\n\n    ```\n    {token}"),
    ]
}

#[tokio::test]
async fn a_guest_never_puts_a_hidden_link_where_an_owners_edit_spells_it_out() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    let token = token_in(text, "[[?");
    let stored = owner_text(&s, ACME);
    for shape in text_once_edited(&token) {
        let sent = text.replace(&format!("Pay: {token}"), &shape);
        let (status, answer) = put_page(&s, &uri, &sent, &served).await;
        assert_link_kept(status, &answer);
        assert_eq!(owner_text(&s, ACME), stored);
    }
    // The same link anywhere it stays one, in the same save as other words.
    let moved = text
        .replace("is ready", "is done")
        .replace("# Acme\n", &format!("# Acme {token}\n\n- {token}\n"));
    let (status, saved) = put_page(&s, &uri, &moved, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        owner_text(&s, ACME)
            .matches("[[work/hr/salary|see pay]]")
            .count(),
        3
    );
}

#[tokio::test]
async fn a_guest_may_edit_a_page_whose_own_link_is_in_such_a_place() {
    let s = setup().await;
    owner_edits(&s, ACME, "Pay: ", "https://example.com/").await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let sent = served["text"]
        .as_str()
        .unwrap()
        .replace("is ready", "is done");
    let (status, saved) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(owner_text(&s, ACME).contains("is done"));
}

#[tokio::test]
async fn a_merge_that_would_spell_out_a_hidden_link_is_refused() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    // The guest's text alone keeps the link; only both edits make its lines code.
    owner_edits(&s, ACME, "Pay: ", "Pay:\n").await;
    owner_edits(&s, ACME, "Notes:", "```\n\nNotes:").await;
    let stored = owner_text(&s, ACME);
    let sent = text.replace("# Acme\n", "# Acme\n\n```\n");
    let (status, answer) = put_page(&s, &uri, &sent, &served).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(owner_text(&s, ACME), stored);
}

#[tokio::test]
async fn a_new_page_or_planted_mark_keeps_its_links_too() {
    let s = setup().await;
    let (_, segment) = make_link(&s, json!({ "level": "write" })).await;
    let made = json!({ "parent": "acme.md", "title": "New" });
    let create = format!("/s/{segment}/api/page/create");
    let (status, _) = send_json(&s, Method::POST, &create, made).await;
    assert_eq!(status, StatusCode::OK);
    let uri = on_page(&segment, "page", "acme/new.md");
    let (_, served) = get_json(&s, &uri, None).await;
    // The owner's folders above the page would show.
    let sent = "https://a.b/[[acme/notes]]\n";
    let (status, answer) = put_page(&s, &uri, sent, &served).await;
    assert_link_kept(status, &answer);
    let sent = "https://a.b/ [[acme/notes]]\n";
    let (status, answer) = put_page(&s, &uri, sent, &served).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    // Resolving the thread would join the address and the link.
    let uri = on_page(&segment, "page", "acme.md");
    let (_, served) = get_json(&s, &uri, None).await;
    let text = served["text"].as_str().unwrap();
    let token = token_in(text, "[[?");
    let sent = text.replace("Pay: ", "<mark data-c=\"c7\">https://a.b/</mark>");
    let (status, answer) = put_page(&s, &uri, &sent, &served).await;
    assert_link_kept(status, &answer);
    assert!(text.contains(&token));
}
