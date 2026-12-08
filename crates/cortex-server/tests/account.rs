// A user's own devices, agent tokens and Peers (phase7-plan 7a): each sees and changes
// only their own.

mod common;

use axum::http::{Method, StatusCode};
use common::{ADMIN, TestServer, idle_worker, json};
use cortex_server::db::now;
use serde_json::{Value, json};

async fn ok_json(
    server: &TestServer,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> Value {
    let response = server.call(method.clone(), uri, Some(token), body).await;
    assert_eq!(response.status(), StatusCode::OK, "{method} {uri}");
    json(response).await
}

#[tokio::test]
async fn devices_lists_the_users_own_with_this_one_marked() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    server.paired_token(ADMIN, "Phone").await;
    let bobs = server.paired_token("bob", "Laptop").await;
    // A revoked device is no longer listed.
    server.directory.revoke_device("alice-phone").unwrap();

    let listed = ok_json(&server, Method::GET, "/api/v1/devices", &laptop, None).await;
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["deviceId"], "alice-laptop");
    assert_eq!(listed[0]["name"], "Laptop");
    assert_eq!(listed[0]["current"], true);
    assert!(listed[0]["createdAt"].as_i64().unwrap() > 0);
    assert!(listed[0]["lastSeenAt"].as_i64().is_some());

    // Another user's device answers like a missing one, and stays.
    let theirs = server
        .call(
            Method::DELETE,
            "/api/v1/devices/bob-laptop",
            Some(&laptop),
            None,
        )
        .await;
    assert_eq!(theirs.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        server.get("/api/v1/me", Some(&bobs)).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn renaming_changes_only_the_callers_display_name() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let bob = server.paired_token("bob", "Laptop").await;
    let admins = server.directory.user(ADMIN).unwrap().display_name;
    let renamed = ok_json(
        &server,
        Method::PATCH,
        "/api/v1/me",
        &bob,
        Some(json!({ "name": "  Robert Zoë " })),
    )
    .await;
    assert_eq!(renamed["name"], "Robert Zoë");
    assert_eq!(renamed["user"], "bob");
    assert_eq!(renamed["deviceId"], "bob-laptop");
    assert_eq!(
        server.directory.user("bob").unwrap().display_name,
        "Robert Zoë"
    );
    assert_eq!(server.directory.user(ADMIN).unwrap().display_name, admins);

    // Each refusal leaves the name as it was.
    for name in [json!(" "), json!("a\nb"), json!("x".repeat(65))] {
        let refused = server
            .call(
                Method::PATCH,
                "/api/v1/me",
                Some(&bob),
                Some(json!({ "name": name })),
            )
            .await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{name}");
        assert_eq!(json(refused).await["code"], "POLICY_DENIED");
    }
    // Only the name can change, never the user name or rights.
    let sneaky = server
        .call(
            Method::PATCH,
            "/api/v1/me",
            Some(&bob),
            Some(json!({ "name": "Bob", "admin": true })),
        )
        .await;
    assert!(sneaky.status().is_client_error());
    let unsigned = server
        .call(
            Method::PATCH,
            "/api/v1/me",
            None,
            Some(json!({ "name": "Mallory" })),
        )
        .await;
    assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
    let user = server.directory.user("bob").unwrap();
    assert_eq!(
        (user.display_name.as_str(), user.admin),
        ("Robert Zoë", false)
    );
}

#[tokio::test]
async fn revoking_this_device_signs_it_out() {
    let server = TestServer::start(&[], idle_worker()).await;
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let revoked = server
        .call(
            Method::DELETE,
            "/api/v1/devices/alice-laptop",
            Some(&laptop),
            None,
        )
        .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        server.get("/api/v1/me", Some(&laptop)).await.status(),
        StatusCode::UNAUTHORIZED,
    );
}

#[tokio::test]
async fn add_device_gives_a_ten_minute_code_for_the_same_user() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let bobs = server.paired_token("bob", "Laptop").await;
    let before = now();
    let issued = ok_json(&server, Method::POST, "/api/v1/devices/code", &bobs, None).await;
    let expires_at = issued["expiresAt"].as_i64().unwrap();
    assert!(
        (before + 600..=now() + 600).contains(&expires_at),
        "{expires_at}"
    );
    let response = server.pair(issued["code"].as_str().unwrap(), "Phone").await;
    assert_eq!(json(response).await["user"], "bob");
}

#[tokio::test]
async fn agent_tokens_are_shown_once_and_revoked_by_their_owner_only() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Laptop").await;

    let created = ok_json(
        &server,
        Method::POST,
        "/api/v1/agent-tokens",
        &alice,
        Some(json!({ "name": " Claude " })),
    )
    .await;
    assert_eq!(created["name"], "Claude");
    let token = created["token"].as_str().unwrap();
    assert!(token.starts_with("cxa_"));
    let id = created["id"].as_str().unwrap();

    let listed = ok_json(&server, Method::GET, "/api/v1/agent-tokens", &alice, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], id);
    assert!(listed[0].get("token").is_none());
    assert!(listed[0]["lastUsedAt"].is_null());
    let bobs = ok_json(&server, Method::GET, "/api/v1/agent-tokens", &bob, None).await;
    assert_eq!(bobs, json!([]));

    let uri = format!("/api/v1/agent-tokens/{id}");
    let theirs = server.call(Method::DELETE, &uri, Some(&bob), None).await;
    assert_eq!(theirs.status(), StatusCode::NOT_FOUND);
    let revoked = server.call(Method::DELETE, &uri, Some(&alice), None).await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
    let listed = ok_json(&server, Method::GET, "/api/v1/agent-tokens", &alice, None).await;
    assert_eq!(listed, json!([]));
    let mcp = server
        .call(Method::POST, "/mcp", Some(token), Some(json!({})))
        .await;
    assert_eq!(mcp.status(), StatusCode::UNAUTHORIZED);

    let unnamed = server
        .call(
            Method::POST,
            "/api/v1/agent-tokens",
            Some(&alice),
            Some(json!({ "name": "" })),
        )
        .await;
    assert_eq!(unnamed.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn peers_are_kept_per_user_and_link_to_accounts_by_email() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Laptop").await;

    let added = ok_json(
        &server,
        Method::POST,
        "/api/v1/peers",
        &alice,
        Some(json!({ "name": "Bob", "email": "BOB@example.com", "githubLogin": "@bobgh" })),
    )
    .await;
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(
        added,
        json!({
            "id": id,
            "name": "Bob",
            "email": "bob@example.com",
            "user": "bob",
            "githubLogin": "bobgh",
        }),
    );
    let outsider = ok_json(
        &server,
        Method::POST,
        "/api/v1/peers",
        &alice,
        Some(json!({ "name": "Carol", "email": "carol@example.com" })),
    )
    .await;
    assert!(outsider["user"].is_null());
    assert!(outsider["githubLogin"].is_null());

    let duplicate = server
        .call(
            Method::POST,
            "/api/v1/peers",
            Some(&alice),
            Some(json!({ "name": "Bobby", "email": "Bob@Example.com" })),
        )
        .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert_eq!(json(duplicate).await["code"], "ALREADY_EXISTS");

    // Bob sees none of Alice's peers and can't touch them.
    let bobs = ok_json(&server, Method::GET, "/api/v1/peers", &bob, None).await;
    assert_eq!(bobs, json!([]));
    let uri = format!("/api/v1/peers/{id}");
    let edit = Some(json!({ "name": "Mallory" }));
    for (method, body) in [(Method::PATCH, edit), (Method::DELETE, None)] {
        let response = server.call(method, &uri, Some(&bob), body).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    let edited = ok_json(
        &server,
        Method::PATCH,
        &uri,
        &alice,
        Some(json!({ "githubLogin": null })),
    )
    .await;
    assert_eq!(edited["name"], "Bob");
    assert!(edited["githubLogin"].is_null());
    let renamed = ok_json(
        &server,
        Method::PATCH,
        &uri,
        &alice,
        Some(json!({ "name": "Robert" })),
    )
    .await;
    assert_eq!(renamed["name"], "Robert");
    assert_eq!(renamed["email"], "bob@example.com");
    let clash = server
        .call(
            Method::PATCH,
            &uri,
            Some(&alice),
            Some(json!({ "email": "carol@example.com" })),
        )
        .await;
    assert_eq!(clash.status(), StatusCode::CONFLICT);
    let bad = server
        .call(
            Method::PATCH,
            &uri,
            Some(&alice),
            Some(json!({ "githubLogin": "not/valid" })),
        )
        .await;
    assert_eq!(bad.status(), StatusCode::FORBIDDEN);

    let removed = server.call(Method::DELETE, &uri, Some(&alice), None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let listed = ok_json(&server, Method::GET, "/api/v1/peers", &alice, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["name"], "Carol");
}

#[tokio::test]
async fn importing_peers_merges_by_email_and_fills_only_empty_fields() {
    let server = TestServer::start(&[], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    ok_json(
        &server,
        Method::POST,
        "/api/v1/peers",
        &alice,
        Some(json!({ "name": "Carol", "email": "carol@example.com" })),
    )
    .await;
    ok_json(
        &server,
        Method::POST,
        "/api/v1/peers",
        &alice,
        Some(json!({ "name": "Dan", "email": "dan@example.com", "githubLogin": "dan" })),
    )
    .await;

    let merged = ok_json(
        &server,
        Method::POST,
        "/api/v1/peers/import",
        &alice,
        Some(json!([
            { "name": "Caroline", "email": "Carol@example.com", "githubLogin": "carolgh" },
            { "name": "Daniel", "email": "dan@example.com", "githubLogin": "other" },
            { "name": "Erin", "email": "erin@example.com", "githubLogin": null },
        ])),
    )
    .await;
    let summary: Vec<(String, String, Value)> = merged
        .as_array()
        .unwrap()
        .iter()
        .map(|peer| {
            (
                peer["name"].as_str().unwrap().to_owned(),
                peer["email"].as_str().unwrap().to_owned(),
                peer["githubLogin"].clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "Carol".to_owned(),
                "carol@example.com".to_owned(),
                json!("carolgh")
            ),
            ("Dan".to_owned(), "dan@example.com".to_owned(), json!("dan")),
            (
                "Erin".to_owned(),
                "erin@example.com".to_owned(),
                Value::Null
            ),
        ],
    );

    // One bad entry keeps the whole upload out.
    let refused = server
        .call(
            Method::POST,
            "/api/v1/peers/import",
            Some(&alice),
            Some(json!([
                { "name": "Fay", "email": "fay@example.com" },
                { "name": "Gus", "email": "not-an-address" },
            ])),
        )
        .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let listed = ok_json(&server, Method::GET, "/api/v1/peers", &alice, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 3);
}
