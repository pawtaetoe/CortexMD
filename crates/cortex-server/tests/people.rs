// Identity (docs/06 §3, phase7-plan 7a): invites, sign-in links, guests and removal.

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use common::{ADMIN, PASSWORD, RecordingMailer, SERVER_URL, TestServer, bytes, idle_worker, json};
use cortex_server::db::users::{self, NewUser};
use cortex_server::db::{ServerDb, login_codes, now};
use cortex_server::domain::secrets::{hash, normalize_code};
use http_body_util::BodyExt;
use serde_json::{Value, json};

const PEOPLE: &str = "/api/v1/admin/people";

async fn admin_token(server: &TestServer) -> String {
    server.paired_token(ADMIN, "Laptop").await
}

async fn invite(server: &TestServer, token: &str, name: &str, email: &str) -> (StatusCode, Value) {
    let body = json!({ "name": name, "email": email });
    let response = server
        .call(Method::POST, PEOPLE, Some(token), Some(body))
        .await;
    (response.status(), json(response).await)
}

async fn sign_in(server: &TestServer, email: &str) -> axum::response::Response {
    server
        .call(
            Method::POST,
            "/api/v1/signin",
            None,
            Some(json!({ "email": email })),
        )
        .await
}

// The device token joining with a code gives, setting `PASSWORD`, or the failing status.
async fn pair_with(server: &TestServer, code: &str) -> Result<String, StatusCode> {
    let response = server.join(code, PASSWORD, "Phone").await;
    match response.status() {
        StatusCode::OK => Ok(json(response).await["token"].as_str().unwrap().to_owned()),
        status => Err(status),
    }
}

fn code_in(text: &str) -> String {
    let start = text.find("&code=").unwrap() + "&code=".len();
    text[start..start + 11].to_owned()
}

#[tokio::test]
async fn me_names_the_user_and_whether_the_server_can_email() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = admin_token(&server).await;
    let me = json(server.get("/api/v1/me", Some(&token)).await).await;
    assert_eq!(
        me,
        json!({
            "user": "alice",
            "name": "alice",
            "email": "alice@example.com",
            "admin": true,
            "guest": false,
            "deviceId": "alice-laptop",
            "canEmail": false,
        }),
    );

    let mailing = TestServer::with_mail(&[], Arc::default()).await;
    let token = admin_token(&mailing).await;
    let me = json(mailing.get("/api/v1/me", Some(&token)).await).await;
    assert_eq!(me["canEmail"], true);
}

#[tokio::test]
async fn an_invited_person_pairs_once_with_the_emailed_code() {
    let mailer = Arc::new(RecordingMailer::default());
    let server = TestServer::with_mail(&[], Arc::clone(&mailer)).await;
    let admin = admin_token(&server).await;

    let (status, invited) = invite(&server, &admin, " Bob Smith ", "Bob@Example.com").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(invited["user"], "bob-smith");
    assert_eq!(invited["emailed"], true);
    let code = invited["code"].as_str().unwrap().to_owned();

    let sent = mailer.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to, "bob@example.com");
    assert!(sent[0].body.contains("Hi Bob Smith,"), "{}", sent[0].body);
    let link = format!("cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code={code}");
    assert!(sent[0].body.contains(&link), "{}", sent[0].body);
    assert!(sent[0].body.contains("7 days"), "{}", sent[0].body);
    assert!(sent[0].body.contains(SERVER_URL), "{}", sent[0].body);

    let people = json(server.get(PEOPLE, Some(&admin)).await).await;
    let bob = &people[1];
    assert_eq!(bob["user"], "bob-smith");
    assert_eq!(bob["name"], "Bob Smith");
    assert_eq!(bob["invitePending"], true);
    assert_eq!(bob["devices"], 0);
    assert_eq!(bob["guest"], false);
    assert!(bob["createdAt"].as_i64().unwrap() > 0);

    let token = pair_with(&server, &code.to_lowercase()).await.unwrap();
    assert_eq!(
        pair_with(&server, &code).await,
        Err(StatusCode::UNAUTHORIZED)
    );
    let me = json(server.get("/api/v1/me", Some(&token)).await).await;
    assert_eq!(me["user"], "bob-smith");
    assert_eq!(me["admin"], false);

    // Their vault, made at the invite, opens on first use.
    let vaults = json(server.get("/api/v1/vaults", Some(&token)).await).await;
    let vault_id = vaults["vaults"][0]["vault_id"].as_str().unwrap();
    let history = format!("/api/v1/vaults/{vault_id}/history?path=plan.md");
    assert_eq!(
        server.get(&history, Some(&token)).await.status(),
        StatusCode::OK
    );

    let people = json(server.get(PEOPLE, Some(&admin)).await).await;
    assert_eq!(people[1]["invitePending"], false);
    assert_eq!(people[1]["devices"], 1);
}

#[tokio::test]
async fn without_smtp_an_invite_is_only_a_code() {
    let server = TestServer::start(&[], idle_worker()).await;
    let admin = admin_token(&server).await;
    let (status, invited) = invite(&server, &admin, "Bob", "bob@example.com").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(invited["emailed"], false);
    assert!(
        pair_with(&server, invited["code"].as_str().unwrap())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_failed_invite_email_still_returns_the_code() {
    let mailer = Arc::new(RecordingMailer::default());
    mailer.set_failing(true);
    let server = TestServer::with_mail(&[], Arc::clone(&mailer)).await;
    let admin = admin_token(&server).await;
    let (status, invited) = invite(&server, &admin, "Bob", "bob@example.com").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(invited["emailed"], false);
    assert!(
        pair_with(&server, invited["code"].as_str().unwrap())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn invites_refuse_taken_and_bad_addresses_and_number_names() {
    let server = TestServer::start(&[], idle_worker()).await;
    let admin = admin_token(&server).await;
    assert_eq!(
        invite(&server, &admin, "Bob", "bob@example.com").await.0,
        StatusCode::OK
    );

    let (status, taken) = invite(&server, &admin, "Robert", "BOB@example.com").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(taken["code"], "ALREADY_EXISTS");
    let (status, admins) = invite(&server, &admin, "Al", "Alice@Example.com").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(admins["code"], "ALREADY_EXISTS");

    let (status, bad) = invite(&server, &admin, "Bob", "bob").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(bad["code"], "POLICY_DENIED");
    assert_eq!(bad["message"], "That email address doesn't look right.");
    let (status, nameless) = invite(&server, &admin, "  ", "x@example.com").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(nameless["message"], "Enter a name.");

    let (_, second) = invite(&server, &admin, "Bob", "bob2@example.com").await;
    assert_eq!(second["user"], "bob-2");
    assert_eq!(server.directory.users().unwrap().len(), 3);
}

#[tokio::test]
async fn a_new_invite_replaces_the_open_one() {
    let server = TestServer::start(&[], idle_worker()).await;
    let admin = admin_token(&server).await;
    let (_, first) = invite(&server, &admin, "Bob", "bob@example.com").await;
    let again = server
        .call(
            Method::POST,
            &format!("{PEOPLE}/bob/invite"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(again.status(), StatusCode::OK);
    let again = json(again).await;
    assert_eq!(again["user"], "bob");
    assert_ne!(again["code"], first["code"]);

    assert_eq!(
        pair_with(&server, first["code"].as_str().unwrap()).await,
        Err(StatusCode::UNAUTHORIZED),
    );
    assert!(
        pair_with(&server, again["code"].as_str().unwrap())
            .await
            .is_ok()
    );

    let missing = server
        .call(
            Method::POST,
            &format!("{PEOPLE}/nobody/invite"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn expired_codes_do_not_pair() {
    let server = TestServer::start(&[], idle_worker()).await;
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    let past = now() - 1;
    let code_hash = |code: &str| hash(&normalize_code(code));
    login_codes::insert(
        db.conn(),
        &code_hash("AAAAA-AAAAA"),
        server.admin.id,
        login_codes::LoginKind::Invite,
        past,
    )
    .unwrap();
    login_codes::insert(
        db.conn(),
        &code_hash("BBBBB-BBBBB"),
        server.admin.id,
        login_codes::LoginKind::SignIn,
        past,
    )
    .unwrap();
    for code in ["AAAAA-AAAAA", "BBBBB-BBBBB"] {
        assert_eq!(
            pair_with(&server, code).await,
            Err(StatusCode::UNAUTHORIZED),
            "{code}"
        );
    }
    // The same code a minute before its expiry pairs.
    login_codes::insert(
        db.conn(),
        &code_hash("AAAAA-AAAAA"),
        server.admin.id,
        login_codes::LoginKind::SignIn,
        now() + 60,
    )
    .unwrap();
    assert!(pair_with(&server, "AAAAA-AAAAA").await.is_ok());
}

#[tokio::test]
async fn admin_routes_refuse_everyone_else() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let bob = server.paired_token("bob", "Laptop").await;
    let routes = [
        (Method::GET, PEOPLE.to_owned(), None),
        (
            Method::POST,
            PEOPLE.to_owned(),
            Some(json!({ "name": "Eve", "email": "eve@example.com" })),
        ),
        (Method::POST, format!("{PEOPLE}/alice/invite"), None),
        (Method::POST, format!("{PEOPLE}/alice/promote"), None),
        (Method::DELETE, format!("{PEOPLE}/alice"), None),
    ];
    for (method, uri, body) in routes {
        let response = server
            .call(method.clone(), &uri, Some(&bob), body.clone())
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {uri}");
        let answer = json(response).await;
        assert_eq!(answer["code"], "POLICY_DENIED");
        assert_eq!(
            answer["message"],
            "Only the server's admin can manage people."
        );
        let anonymous = server.call(method.clone(), &uri, None, body).await;
        assert_eq!(
            anonymous.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {uri}"
        );
    }
    assert_eq!(server.directory.users().unwrap().len(), 2);
}

#[tokio::test]
async fn sign_in_answers_alike_and_mails_only_known_addresses() {
    let mailer = Arc::new(RecordingMailer::default());
    let server = TestServer::with_mail(&[], Arc::clone(&mailer)).await;

    let unknown = sign_in(&server, "nobody@example.com").await;
    let known = sign_in(&server, " Alice@Example.COM ").await;
    for response in [unknown, known] {
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(response.headers().get(header::CONTENT_TYPE).is_none());
        assert!(bytes(response).await.is_empty());
    }

    // The queue is in order, so the unknown address was handled before this one went out.
    let sent = mailer.wait_for(1).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to, "alice@example.com");
    assert!(sent[0].body.contains("15 minutes"), "{}", sent[0].body);
    assert!(
        sent[0].body.contains("earlier reset emails no longer work"),
        "{}",
        sent[0].body
    );
    let code = code_in(&sent[0].body);
    let token = pair_with(&server, &code).await.unwrap();
    let me = json(server.get("/api/v1/me", Some(&token)).await).await;
    assert_eq!(me["user"], ADMIN);
    assert_eq!(
        pair_with(&server, &code).await,
        Err(StatusCode::UNAUTHORIZED)
    );
}

#[tokio::test]
async fn a_failed_sign_in_email_still_answers_202_and_later_ones_go_out() {
    let mailer = Arc::new(RecordingMailer::default());
    mailer.set_failing(true);
    let server = TestServer::with_mail(&[], Arc::clone(&mailer)).await;
    assert_eq!(
        sign_in(&server, "alice@example.com").await.status(),
        StatusCode::ACCEPTED
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    mailer.set_failing(false);
    assert_eq!(
        sign_in(&server, "alice@example.com").await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(mailer.wait_for(1).await.len(), 1);
}

#[tokio::test]
async fn sign_in_without_smtp_is_denied() {
    let server = TestServer::start(&[], idle_worker()).await;
    let response = sign_in(&server, "alice@example.com").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json(response).await,
        json!({
            "code": "POLICY_DENIED",
            "message": "This server can't send email. Ask its admin for an invite link.",
        }),
    );
}

#[tokio::test]
async fn sign_in_is_limited_per_address_and_per_ip() {
    let server = TestServer::with_mail(&[], Arc::default()).await;
    for _ in 0..3 {
        assert_eq!(
            sign_in(&server, "carol@example.com").await.status(),
            StatusCode::ACCEPTED
        );
    }
    // The address's fourth in 15 minutes, in any case.
    let limited = sign_in(&server, "CAROL@example.com").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    let wait: u64 = limited.headers()[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(wait > 14 * 60 && wait <= 15 * 60, "{wait}");

    // Four from this IP so far; six more addresses reach its 10 a minute.
    for n in 0..6 {
        let response = sign_in(&server, &format!("p{n}@example.com")).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED, "{n}");
    }
    let limited = sign_in(&server, "fresh@example.com").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
    assert!(bytes(limited).await.is_empty());
}

#[tokio::test]
async fn a_guest_has_no_vaults_until_made_a_full_user() {
    let server = TestServer::start(&[], idle_worker()).await;
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    users::insert(
        db.conn(),
        &NewUser {
            name: "gina",
            display_name: "Gina",
            email: "gina@example.com",
            vault_id: None,
            admin: false,
        },
    )
    .unwrap();
    let gina = server.paired_token("gina", "Phone").await;
    let me = json(server.get("/api/v1/me", Some(&gina)).await).await;
    assert_eq!(me["guest"], true);
    assert_eq!(
        json(server.get("/api/v1/vaults", Some(&gina)).await).await,
        json!({ "vaults": [] }),
    );
    let agent = server
        .directory
        .create_agent_token("gina", "claude")
        .unwrap()
        .token;
    let mcp = server
        .call(Method::POST, "/mcp", Some(&agent), Some(json!({})))
        .await;
    assert_eq!(mcp.status(), StatusCode::FORBIDDEN);

    let admin = admin_token(&server).await;
    let listed = json(server.get(PEOPLE, Some(&admin)).await).await;
    assert_eq!(listed[1]["guest"], true);
    let promoted = server
        .call(
            Method::POST,
            &format!("{PEOPLE}/gina/promote"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(promoted.status(), StatusCode::OK);
    let promoted = json(promoted).await;
    assert_eq!(promoted["user"], "gina");
    assert_eq!(promoted["guest"], false);
    assert_eq!(promoted["devices"], 1);

    let vaults = json(server.get("/api/v1/vaults", Some(&gina)).await).await;
    let vault_id = vaults["vaults"][0]["vault_id"].as_str().unwrap();
    assert!(server.data.vault_root(vault_id).join(".cortex").is_dir());
    let history = format!("/api/v1/vaults/{vault_id}/history?path=plan.md");
    assert_eq!(
        server.get(&history, Some(&gina)).await.status(),
        StatusCode::OK
    );

    // A full user stays as they are.
    let again = server
        .call(
            Method::POST,
            &format!("{PEOPLE}/gina/promote"),
            Some(&admin),
            None,
        )
        .await;
    let vaults_after = json(server.get("/api/v1/vaults", Some(&gina)).await).await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(vaults_after, vaults);
}

#[tokio::test]
async fn removing_a_person_revokes_their_tokens_and_keeps_their_files() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let admin = admin_token(&server).await;
    let bob = server.directory.user("bob").unwrap();
    let bobs_device = server.paired_token("bob", "Laptop").await;
    let bobs_agent = server
        .directory
        .create_agent_token("bob", "claude")
        .unwrap()
        .token;
    let peer = json!({ "name": "Carol", "email": "carol@example.com" });
    let added = server
        .call(
            Method::POST,
            "/api/v1/peers",
            Some(&bobs_device),
            Some(peer),
        )
        .await;
    assert_eq!(added.status(), StatusCode::OK);
    let mut events = server
        .get("/api/v1/events", Some(&bobs_device))
        .await
        .into_body();

    let removed = server
        .call(Method::DELETE, &format!("{PEOPLE}/bob"), Some(&admin), None)
        .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);

    assert_eq!(
        server.get("/api/v1/me", Some(&bobs_device)).await.status(),
        StatusCode::UNAUTHORIZED,
    );
    let mcp = server
        .call(Method::POST, "/mcp", Some(&bobs_agent), Some(json!({})))
        .await;
    assert_eq!(mcp.status(), StatusCode::UNAUTHORIZED);
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), events.frame())
            .await
            .expect("the stream ends in time");
        let Some(frame) = frame else { break };
        if let Ok(data) = frame.unwrap().into_data() {
            assert!(data.starts_with(b":"), "{data:?}");
        }
    }
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    let peers: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM peers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(peers, 0);
    let root = server.data.vault_root(&bob.vault_id);
    assert!(root.join(".cortex").is_dir());
    let people = json(server.get(PEOPLE, Some(&admin)).await).await;
    assert_eq!(people.as_array().unwrap().len(), 1);

    let again = server
        .call(Method::DELETE, &format!("{PEOPLE}/bob"), Some(&admin), None)
        .await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    let herself = server
        .call(
            Method::DELETE,
            &format!("{PEOPLE}/{ADMIN}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(herself.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json(herself).await["message"],
        "The admin can't be removed."
    );
}
