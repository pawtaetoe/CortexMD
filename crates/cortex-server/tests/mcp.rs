// The agent tools on the server's `/mcp`, spoken to as an MCP client over Streamable HTTP.
mod common;

use axum::http::StatusCode;
use common::{ADMIN, McpClient as Client, TestServer, idle_worker};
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
