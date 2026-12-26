// Password sign-in (docs/06 §3): setting up the first admin, signing in, joining with an
// invite or reset code, Forgot password, and the pairing routes being gone.

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{
    ADMIN, PASSWORD, PASSWORD_QUEUE, RecordingMailer, TestServer, bytes, drop_while_queued,
    hold_password_checks, idle_worker, json,
};
use cortex_server::db::ServerDb;
use serde_json::{Value, json};

const ADMIN_EMAIL: &str = "alice@example.com";

// A server with no users, as before `init`.
async fn fresh() -> TestServer {
    let server = TestServer::start(&[], idle_worker()).await;
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    db.conn().execute("DELETE FROM users", []).unwrap();
    server
}

async fn setup(server: &TestServer, body: Value) -> axum::response::Response {
    server
        .call(Method::POST, "/api/v1/setup", None, Some(body))
        .await
}

fn admin_body(password: &str) -> Value {
    json!({
        "name": "Ada Lovelace",
        "email": " Ada@Example.com ",
        "password": password,
        "deviceName": "Ada's Laptop",
    })
}

async fn needs_admin(server: &TestServer) -> Value {
    let response = server.get("/api/v1/setup", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    json(response).await["needsAdmin"].clone()
}

#[tokio::test]
async fn the_first_admin_is_set_up_once_from_the_app() {
    let server = fresh().await;
    assert_eq!(needs_admin(&server).await, true);

    let response = setup(&server, admin_body(PASSWORD)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let made = json(response).await;
    assert_eq!(made["user"], "ada-lovelace");
    assert_eq!(made["device_id"], "ada-lovelace-ada-s-laptop");
    let token = made["token"].as_str().unwrap();
    let me = json(server.get("/api/v1/me", Some(token)).await).await;
    assert_eq!(me["admin"], true);
    assert_eq!(me["name"], "Ada Lovelace");
    assert_eq!(me["email"], "ada@example.com");
    // Their vault was made and is served.
    let vaults = json(server.get("/api/v1/vaults", Some(token)).await).await;
    assert_eq!(vaults["vaults"][0]["kind"], "personal");
    assert_eq!(needs_admin(&server).await, false);

    // Only the first to ask gets it.
    let mut second = admin_body(PASSWORD);
    second["email"] = json!("mallory@example.com");
    let refused = setup(&server, second).await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(
        json(refused).await["message"],
        "This server already has an admin. Sign in instead."
    );
    assert_eq!(server.directory.users().unwrap().len(), 1);

    // The admin signs in with the password they chose.
    let response = server.login("ada@example.com", PASSWORD, "Phone").await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_users_with_a_password_are_told_apart() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    db.conn()
        .execute(
            "UPDATE users SET password_hash = CASE name WHEN ?1 THEN 'hash' END",
            [ADMIN],
        )
        .unwrap();
    let alice = server.directory.user(ADMIN).unwrap();
    assert_eq!(
        server.directory.users_with_password().unwrap(),
        [alice.id].into(),
    );
}

#[tokio::test]
async fn an_initialised_server_never_offers_setup() {
    let server = TestServer::start(&[], idle_worker()).await;
    assert_eq!(needs_admin(&server).await, false);
    let refused = setup(&server, admin_body(PASSWORD)).await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(server.directory.users().unwrap().len(), 1);
}

#[tokio::test]
async fn setup_refuses_a_weak_password_or_a_bad_address_and_keeps_nothing() {
    let server = fresh().await;
    let weak = setup(&server, admin_body("short")).await;
    assert_eq!(weak.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json(weak).await["message"],
        "Use at least 8 characters for the password."
    );
    let guessable = setup(&server, admin_body("password1")).await;
    assert_eq!(guessable.status(), StatusCode::FORBIDDEN);
    let mut no_email = admin_body(PASSWORD);
    no_email["email"] = json!("ada");
    assert_eq!(
        setup(&server, no_email).await.status(),
        StatusCode::FORBIDDEN
    );
    assert!(server.directory.users().unwrap().is_empty());
    assert_eq!(needs_admin(&server).await, true);
}

#[tokio::test]
async fn signing_in_gives_a_device_token_and_each_device_its_own_id() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;

    let response = server
        .login(" Alice@Example.COM ", PASSWORD, "Alice's Laptop")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let paired = json(response).await;
    assert_eq!(paired["user"], ADMIN);
    assert_eq!(paired["device_id"], "alice-alice-s-laptop");
    let token = paired["token"].as_str().unwrap();
    assert!(token.starts_with("cxd_"));
    assert_eq!(
        server.get("/api/v1/me", Some(token)).await.status(),
        StatusCode::OK
    );

    let again = server.login(ADMIN_EMAIL, PASSWORD, "alice's laptop").await;
    assert_eq!(json(again).await["device_id"], "alice-alice-s-laptop-2");
    let devices = server.directory.devices().unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].name, "Alice's Laptop");
}

#[tokio::test]
async fn every_wrong_sign_in_fails_alike() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    server.set_password(ADMIN).await;
    // `bob` has no password yet, as after the upgrade.
    let tries = [
        (ADMIN_EMAIL, "violet kettle orbiT"),
        ("nobody@example.com", PASSWORD),
        ("bob@example.com", PASSWORD),
        ("not an address", PASSWORD),
        (ADMIN_EMAIL, ""),
    ];
    for (email, password) in tries {
        let response = server.login(email, password, "Phone").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{email}");
        assert!(response.headers().get(header::CONTENT_TYPE).is_none());
        assert!(bytes(response).await.is_empty(), "{email}");
    }
    assert!(server.directory.devices().unwrap().is_empty());
}

#[tokio::test]
async fn sign_in_is_rate_limited_per_address() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    for _ in 0..5 {
        let response = server
            .login(ADMIN_EMAIL, "wrong password here", "Phone")
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    // The address is counted however it is written, and even the right password waits.
    let limited = server.login(" ALICE@example.com", PASSWORD, "Phone").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn sign_in_is_rate_limited_per_client() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    for n in 0..10 {
        let email = format!("p{n}@example.com");
        let response = server.login(&email, PASSWORD, "Phone").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let limited = server.login(ADMIN_EMAIL, PASSWORD, "Phone").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn closed_connections_leave_the_password_queue() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    let held = hold_password_checks(&server.passwords).await;
    let sign_ins = (0..PASSWORD_QUEUE).map(|n| {
        let body = json!({
            "email": format!("p{n}@example.com"),
            "password": PASSWORD,
            "deviceName": "Phone",
        });
        Request::post("/api/v1/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    });
    drop_while_queued(&server.app, &server.passwords, sign_ins).await;
    drop(held);
    let signed_in = server.login(ADMIN_EMAIL, PASSWORD, "Laptop").await;
    assert_eq!(signed_in.status(), StatusCode::OK);
}

#[tokio::test]
async fn an_invite_sets_the_password_once_and_signs_the_device_in() {
    let server = TestServer::start(&[], idle_worker()).await;
    let invited = server.directory.invite(ADMIN).unwrap();

    // A weak password is refused and leaves the code usable.
    let weak = server.join(&invited.code, "password", "Phone").await;
    assert_eq!(weak.status(), StatusCode::FORBIDDEN);
    assert_eq!(json(weak).await["code"], "POLICY_DENIED");

    let response = server
        .join(&invited.code.to_lowercase(), PASSWORD, "Phone")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let joined = json(response).await;
    assert_eq!(joined["user"], ADMIN);
    assert_eq!(joined["device_id"], "alice-phone");
    let token = joined["token"].as_str().unwrap();
    assert_eq!(
        server.get("/api/v1/me", Some(token)).await.status(),
        StatusCode::OK
    );

    // Used up.
    let reused = server.join(&invited.code, PASSWORD, "Laptop").await;
    assert_eq!(reused.status(), StatusCode::UNAUTHORIZED);
    assert!(bytes(reused).await.is_empty());
    // The password works from now on.
    let signed_in = server.login(ADMIN_EMAIL, PASSWORD, "Laptop").await;
    assert_eq!(signed_in.status(), StatusCode::OK);
}

#[tokio::test]
async fn unknown_codes_fail_and_joining_is_rate_limited() {
    let server = TestServer::start(&[], idle_worker()).await;
    for _ in 0..10 {
        let response = server.join("AAAAA-AAAAA", PASSWORD, "Phone").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let code = server.directory.invite(ADMIN).unwrap().code;
    let limited = server.join(&code, PASSWORD, "Phone").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn forgot_password_mails_a_link_that_sets_a_new_one() {
    let mailer = Arc::new(RecordingMailer::default());
    let server = TestServer::with_mail(&[], Arc::clone(&mailer)).await;
    let old_device = server.paired_token(ADMIN, "Laptop").await;

    let asked = server
        .call(
            Method::POST,
            "/api/v1/signin",
            None,
            Some(json!({ "email": ADMIN_EMAIL })),
        )
        .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    let sent = mailer.wait_for(1).await;
    assert_eq!(sent[0].subject, "Reset your CortexMD password");
    assert!(
        sent[0].body.contains("reset your CortexMD password"),
        "{}",
        sent[0].body
    );
    assert!(sent[0].body.contains("&reset=1"), "{}", sent[0].body);
    let start = sent[0].body.find("&code=").unwrap() + "&code=".len();
    let code = &sent[0].body[start..start + 11];

    let new_password = "amber lantern meadow";
    let response = server.join(code, new_password, "Phone").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        server.login(ADMIN_EMAIL, PASSWORD, "Tablet").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .login(ADMIN_EMAIL, new_password, "Tablet")
            .await
            .status(),
        StatusCode::OK
    );
    // A reset signs out the devices signed in before it.
    assert_eq!(
        server.get("/api/v1/me", Some(&old_device)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let phone = json(response).await;
    let phone_token = phone["token"].as_str().unwrap();
    assert_eq!(
        server.get("/api/v1/me", Some(phone_token)).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_first_password_keeps_devices_and_a_new_one_signs_them_out() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    // An account from before passwords.
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    db.conn()
        .execute("UPDATE users SET password_hash = NULL", [])
        .unwrap();
    let me = |token: String| {
        let server = &server;
        async move { server.get("/api/v1/me", Some(&token)).await.status() }
    };

    server.directory.set_password(ADMIN, "hash-one").unwrap();
    assert_eq!(me(laptop.clone()).await, StatusCode::OK);
    server.directory.set_password(ADMIN, "hash-two").unwrap();
    assert_eq!(me(laptop).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn pairing_codes_are_gone() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    let pair = json!({ "code": "AAAAA-AAAAA", "device_name": "Phone" });
    let response = server
        .call(Method::POST, "/api/v1/pair", None, Some(pair))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = server
        .call(Method::POST, "/api/v1/devices/code", Some(&token), None)
        .await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}

// A reset code for the admin, as Forgot password mails it.
fn reset_code(server: &TestServer) -> String {
    server
        .directory
        .sign_in_code(ADMIN_EMAIL)
        .unwrap()
        .unwrap()
        .code
}

#[tokio::test]
async fn a_reset_by_mail_revokes_agent_tokens() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();

    let code = reset_code(&server);
    let reset = server.join(&code, "amber lantern meadow", "Phone").await;
    assert_eq!(reset.status(), StatusCode::OK);
    assert!(
        server
            .directory
            .authenticate_agent(&agent.token)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn an_admin_reset_revokes_agent_tokens() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();

    server.directory.set_password(ADMIN, "hash-two").unwrap();
    assert!(
        server
            .directory
            .authenticate_agent(&agent.token)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_new_reset_code_ends_the_earlier_one() {
    let server = TestServer::start(&[], idle_worker()).await;
    server.set_password(ADMIN).await;
    let older = reset_code(&server);
    let newer = reset_code(&server);

    let stale = server.join(&older, "amber lantern meadow", "Phone").await;
    assert_eq!(stale.status(), StatusCode::UNAUTHORIZED);
    let fresh = server.join(&newer, "amber lantern meadow", "Phone").await;
    assert_eq!(fresh.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_reset_ends_the_users_other_open_codes() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let session = server.directory.authenticate_device(&laptop);
    let session = session.unwrap().unwrap();
    let invite = server.directory.invite(ADMIN).unwrap().code;
    let device = server.directory.device_code(&session).unwrap().code;

    let reset = server
        .join(&reset_code(&server), "amber lantern meadow", "Phone")
        .await;
    assert_eq!(reset.status(), StatusCode::OK);
    let invited = server
        .join(&invite, "copper willow harbour", "Laptop")
        .await;
    assert_eq!(invited.status(), StatusCode::UNAUTHORIZED);
    assert!(
        server
            .directory
            .redeem_device_code(&device, "Tablet")
            .is_err()
    );
}
