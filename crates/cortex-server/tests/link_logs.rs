// Link codes, invite codes and passwords never reach the request log (docs/05 §2, Secrets at Rest). Its
// own test binary, so no other test's thread races the scoped log subscriber.
mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Method, Request, header};
use common::{ADMIN, PASSWORD, PUBLIC_URL, TestServer, json};
use serde_json::json;
use vault_core::ActorKind;

const ACME: &str = "work/acme.md";
const STRONG: &str = "correct horse battery staple";

// Log lines written while the test runs.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn public(method: Method, uri: &str, body: Option<serde_json::Value>) -> Request<Body> {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("cf-connecting-ip", "203.0.113.9")
        .header(header::CONTENT_TYPE, "application/json");
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    request.body(body).unwrap()
}

#[tokio::test]
async fn codes_and_passwords_never_reach_the_log() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let server = TestServer::with_links(&[], None).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    server
        .write(ACME, b"# Acme\n\nThe plan.\n", ActorKind::Human)
        .await;
    let uri = format!("/api/v1/vaults/{}/links?path={ACME}", server.admin.vault_id);
    let settings = json!({ "level": "read", "password": STRONG });
    let made = json(
        server
            .call(Method::POST, &uri, Some(&alice), Some(settings))
            .await,
    )
    .await;
    let url = made["url"].as_str().unwrap();
    let segment = url.strip_prefix(&format!("{PUBLIC_URL}/s/")).unwrap();
    let code = &segment[segment.len() - 10..];
    for request in [
        public(Method::GET, &format!("/s/{segment}"), None),
        public(
            Method::POST,
            &format!("/s/{segment}/unlock"),
            Some(json!({ "password": STRONG })),
        ),
        public(
            Method::GET,
            &format!("/s/{segment}/api/page?path=acme.md"),
            None,
        ),
        public(Method::GET, &format!("/s/acme-{code}/api/tree"), None),
    ] {
        server.send_public(request).await;
    }
    // Account passwords and invite codes, right and wrong.
    let wrong = "wrong guess of a password";
    let new = "amber lantern meadow";
    let invite = server.directory.invite(ADMIN).unwrap().code;
    server.login("alice@example.com", PASSWORD, "Phone").await;
    server.login("alice@example.com", wrong, "Phone").await;
    let tablet = json(server.join(&invite, new, "Tablet").await).await;
    // A device code as made, then redeemed, then tried again.
    let tablet = tablet["token"].as_str().unwrap();
    let made = server
        .call(Method::POST, "/api/v1/device-codes", Some(tablet), None)
        .await;
    let device_code = json(made).await["code"].as_str().unwrap().to_owned();
    for _ in 0..2 {
        let body = json!({ "code": device_code, "deviceName": "Desk" });
        server
            .call(
                Method::POST,
                "/api/v1/device-codes/redeem",
                None,
                Some(body),
            )
            .await;
    }
    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("/s/{link}/api/page"), "{log}");
    assert!(log.contains("/s/{link}/unlock"), "{log}");
    assert!(log.contains("/api/v1/login"), "{log}");
    assert!(log.contains("/api/v1/join"), "{log}");
    assert!(log.contains("/api/v1/device-codes/redeem"), "{log}");
    for secret in [code, STRONG, PASSWORD, wrong, new, &invite, &device_code] {
        assert!(!log.contains(secret), "{secret} in {log}");
    }
}
