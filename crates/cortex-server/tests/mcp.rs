// The agent tools on the server's `/mcp`, spoken to as an MCP client over Streamable HTTP.
mod common;

use axum::http::{Method, StatusCode};
use common::{ADMIN, McpClient as Client, TestServer, idle_worker, json};
use cortex_server::db::ServerDb;
use cortex_server::db::users::{self, NewUser};
use serde_json::json;
use vault_core::VaultPath;

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_token_calls_the_tools_on_its_users_vault() {
    let server = TestServer::start(&[], idle_worker()).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mut client = Client::connect(&server, agent.token).await;

    let note = json!({ "path": "plan", "title": "Plan", "body": "First step." });
    let (failed, created) = client.call("kb_create_note", note).await;
    assert!(!failed, "{created}");

    // The note is in the admin's vault, written as their agent.
    let vault = server.vaults.get(&server.admin.vault_id).unwrap();
    let text = vault
        .service
        .run(|vault| vault.read(&VaultPath::parse("plan.md").unwrap()).unwrap().0)
        .await
        .unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(text.contains("author: agent"), "{text}");
    assert!(text.contains("First step."));

    let (failed, read) = client.call("kb_read", json!({ "path": "plan" })).await;
    assert!(!failed, "{read}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_token_is_refused_on_its_open_session() {
    let server = TestServer::start(&[], idle_worker()).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mut client = Client::connect(&server, agent.token).await;
    let note = json!({ "path": "plan", "title": "Plan", "body": "First step." });
    let (failed, created) = client.call("kb_create_note", note).await;
    assert!(!failed, "{created}");

    // Every request is checked, so the session's next call is refused.
    server.directory.revoke_agent_token(&agent.id).unwrap();
    let call = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": { "name": "kb_read", "arguments": { "path": "plan" } },
    });
    let (status, _) = client.post(call, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_message_is_at_most_4_mib() {
    let server = TestServer::start(&[], idle_worker()).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mut client = Client::connect(&server, agent.token).await;
    let ping = |padding: usize| {
        let params = json!({ "_meta": { "padding": "x".repeat(padding) } });
        json!({ "jsonrpc": "2.0", "id": 99, "method": "ping", "params": params })
    };
    let limit = 4 * 1024 * 1024;
    let unpadded = ping(0).to_string().len();
    let (status, _) = client.post(ping(limit - unpadded), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = client.post(ping(limit - unpadded + 1), None).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_browser_request_to_mcp_is_refused() {
    let server = TestServer::start(&[], idle_worker()).await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mut client = Client::connect(&server, agent.token).await;
    let ping = json!({ "jsonrpc": "2.0", "id": 99, "method": "ping" });
    let (status, _) = client.post(ping, Some("https://evil.example")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_promoted_guests_agent_sees_the_new_personal_vault() {
    let server = TestServer::start(&[], idle_worker()).await;
    let admin = server.paired_token(ADMIN, "Laptop").await;
    let space = server
        .call(
            Method::POST,
            "/api/v1/spaces",
            Some(&admin),
            Some(json!({ "name": "Team" })),
        )
        .await;
    let space = json(space).await["vaultId"].as_str().unwrap().to_owned();
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    let guest = NewUser {
        name: "gina",
        display_name: "Gina",
        email: "gina@example.com",
        vault_id: None,
        admin: false,
    };
    users::insert(db.conn(), &guest).unwrap();
    let member = json!({ "user": "gina", "role": "editor" });
    let added = server
        .call(
            Method::POST,
            &format!("/api/v1/vaults/{space}/members"),
            Some(&admin),
            Some(member),
        )
        .await;
    assert_eq!(added.status(), StatusCode::OK);
    let agent = server
        .directory
        .create_agent_token("gina", "claude")
        .unwrap()
        .token;

    // A guest's agent has only the space, so a plain path names no vault.
    let mut client = Client::connect(&server, agent.clone()).await;
    let note = json!({ "path": "plan", "title": "Plan", "body": "First step." });
    let (failed, _) = client.call("kb_create_note", note.clone()).await;
    assert!(failed);

    let promoted = server
        .call(
            Method::POST,
            "/api/v1/admin/people/gina/promote",
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(promoted.status(), StatusCode::OK);

    // The same token now reaches the new personal vault.
    let mut client = Client::connect(&server, agent).await;
    let (failed, created) = client.call("kb_create_note", note).await;
    assert!(!failed, "{created}");
    let vault_id = server.directory.user("gina").unwrap().vault_id;
    let vault = server.vaults.get_or_open(&vault_id).await.unwrap();
    let text = vault
        .service
        .run(|vault| vault.read(&VaultPath::parse("plan.md").unwrap()).unwrap().0)
        .await
        .unwrap();
    assert!(String::from_utf8(text).unwrap().contains("First step."));
}
