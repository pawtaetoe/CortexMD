// Adding a device with a code (docs/06 §3, More Devices): a signed-in device makes a
// one-time code that signs another of the user's devices in, without a password.

mod common;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{Method, StatusCode, header};
use axum::response::Response;
use common::{ADMIN, PASSWORD, TestServer, bytes, idle_worker, json};
use cortex_server::db::ServerDb;
use serde_json::{Value, json};

const ADMIN_EMAIL: &str = "alice@example.com";

fn unix_now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_secs()).unwrap()
}

async fn make_code(server: &TestServer, token: &str) -> Value {
    let response = server
        .call(Method::POST, "/api/v1/device-codes", Some(token), None)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    json(response).await
}

async fn redeem(server: &TestServer, code: &str, device_name: &str) -> Response {
    let body = json!({ "code": code, "deviceName": device_name });
    server
        .call(
            Method::POST,
            "/api/v1/device-codes/redeem",
            None,
            Some(body),
        )
        .await
}

fn code_of(made: &Value) -> String {
    made["code"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_code_signs_another_device_in_as_the_same_user_once() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let made = make_code(&server, &laptop).await;
    let code = code_of(&made);
    // Ten symbols in two groups of five; expiring in ten minutes.
    assert_eq!(code.len(), 11);
    assert_eq!(&code[5..6], "-");
    let left = made["expiresAt"].as_i64().unwrap() - unix_now();
    assert!((595..=600).contains(&left), "{left}");

    // Typed in lower case without the dash, it still reads.
    let typed = code.replace('-', "").to_lowercase();
    let response = redeem(&server, &typed, "Phone").await;
    assert_eq!(response.status(), StatusCode::OK);
    let phone = json(response).await;
    assert_eq!(phone["user"], ADMIN);
    assert_eq!(phone["device_id"], "alice-phone");
    let token = phone["token"].as_str().unwrap();
    let me = json(server.get("/api/v1/me", Some(token)).await).await;
    assert_eq!(me["deviceId"], "alice-phone");

    // Used up.
    let reused = redeem(&server, &code, "Tablet").await;
    assert_eq!(reused.status(), StatusCode::UNAUTHORIZED);
    assert!(bytes(reused).await.is_empty());
    // The password and the device that made the code are as they were.
    assert_eq!(
        server.get("/api/v1/me", Some(&laptop)).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server.login(ADMIN_EMAIL, PASSWORD, "Desk").await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn only_a_signed_in_device_makes_a_code() {
    let server = TestServer::start(&[], idle_worker()).await;
    let response = server
        .call(Method::POST, "/api/v1/device-codes", None, None)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_expired_code_is_refused() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let code = code_of(&make_code(&server, &laptop).await);
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    db.conn()
        .execute(
            "UPDATE login_codes SET expires_at = ?1 WHERE kind = 'device'",
            [unix_now()],
        )
        .unwrap();
    let response = redeem(&server, &code, "Phone").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_new_code_replaces_the_open_one() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let first = code_of(&make_code(&server, &laptop).await);
    let second = code_of(&make_code(&server, &laptop).await);
    assert_ne!(first, second);
    assert_eq!(
        redeem(&server, &first, "Phone").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        redeem(&server, &second, "Phone").await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn device_and_invite_codes_work_only_where_they_belong() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let device = code_of(&make_code(&server, &laptop).await);
    // A device code never sets a password, so `/join` refuses it, and it stays usable.
    let joined = server.join(&device, "amber lantern meadow", "Phone").await;
    assert_eq!(joined.status(), StatusCode::UNAUTHORIZED);
    let invite = server.directory.invite(ADMIN).unwrap().code;
    assert_eq!(
        redeem(&server, &invite, "Phone").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        redeem(&server, &device, "Phone").await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_new_password_ends_open_codes() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let code = code_of(&make_code(&server, &laptop).await);
    server
        .directory
        .set_password(ADMIN, "another-hash")
        .unwrap();
    assert_eq!(
        redeem(&server, &code, "Phone").await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn revoking_or_signing_out_a_device_ends_its_open_code() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let code = code_of(&make_code(&server, &laptop).await);
    server.directory.revoke_device("alice-laptop").unwrap();
    assert_eq!(
        redeem(&server, &code, "Phone").await.status(),
        StatusCode::UNAUTHORIZED
    );

    // Signing out is the device revoking itself.
    let desk = server.paired_token(ADMIN, "Desk").await;
    let code = code_of(&make_code(&server, &desk).await);
    let signed_out = server
        .call(
            Method::DELETE,
            "/api/v1/devices/alice-desk",
            Some(&desk),
            None,
        )
        .await;
    assert_eq!(signed_out.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        redeem(&server, &code, "Phone").await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn revoking_an_unknown_device_leaves_open_codes() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let code = code_of(&make_code(&server, &laptop).await);
    assert!(server.directory.revoke_device("alice-nothing").is_err());
    assert_eq!(
        redeem(&server, &code, "Phone").await.status(),
        StatusCode::OK
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_two_redeems_at_once_only_one_signs_in() {
    let server = Arc::new(TestServer::start(&[], idle_worker()).await);
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    for round in 0..5 {
        let code = code_of(&make_code(&server, &laptop).await);
        let tries = ["Phone", "Tablet"].map(|name| {
            let server = Arc::clone(&server);
            let code = code.clone();
            tokio::spawn(async move { redeem(&server, &code, name).await.status() })
        });
        let mut statuses = Vec::new();
        for attempt in tries {
            statuses.push(attempt.await.unwrap());
        }
        statuses.sort();
        assert_eq!(
            statuses,
            [StatusCode::OK, StatusCode::UNAUTHORIZED],
            "round {round}"
        );
    }
}

#[test]
fn of_two_threads_redeeming_at_once_only_one_gets_a_device() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(TestServer::start(&[], idle_worker()));
    let laptop = runtime.block_on(server.paired_token(ADMIN, "Laptop"));
    let session = server.directory.authenticate_device(&laptop);
    let session = session.unwrap().unwrap();
    for _ in 0..20 {
        let code = server.directory.device_code(&session).unwrap().code;
        let won = std::thread::scope(|scope| {
            let tries: Vec<_> = ["Phone", "Tablet"]
                .into_iter()
                .map(|name| {
                    let directory = &server.directory;
                    let code = &code;
                    scope.spawn(move || directory.redeem_device_code(code, name).is_ok())
                })
                .collect();
            tries
                .into_iter()
                .map(|attempt| attempt.join().unwrap())
                .filter(|signed_in| *signed_in)
                .count()
        });
        assert_eq!(won, 1);
    }
}

#[tokio::test]
async fn redeeming_is_rate_limited_per_client() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    for _ in 0..10 {
        let response = redeem(&server, "AAAAA-AAAAA", "Phone").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let code = code_of(&make_code(&server, &laptop).await);
    let limited = redeem(&server, &code, "Phone").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
}
