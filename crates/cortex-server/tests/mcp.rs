// The agent tools on the server's `/mcp`, spoken to as an MCP client over Streamable HTTP.
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{ADMIN, TestServer, idle_worker};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use vault_core::VaultPath;

struct Client<'a> {
    server: &'a TestServer,
    token: String,
    session: Option<String>,
    next_id: u64,
}

impl<'a> Client<'a> {
    async fn connect(server: &'a TestServer, token: String) -> Self {
        let mut client = Self {
            server,
            token,
            session: None,
            next_id: 1,
        };
        let init = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        });
        client.request("initialize", init).await;
        let done = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        let (status, _) = client.post(done, None).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        client
    }

    // Sends `body`, keeping the session id the server gives; the status and response body.
    async fn post(&mut self, body: Value, origin: Option<&str>) -> (StatusCode, Body) {
        let mut request = Request::post("/mcp")
            .header(header::HOST, "notes.example.com")
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        if let Some(session) = &self.session {
            request = request.header("mcp-session-id", session);
        }
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let response = self
            .server
            .send(request.body(Body::from(body.to_string())).unwrap())
            .await;
        if let Some(session) = response.headers().get("mcp-session-id") {
            self.session = Some(session.to_str().unwrap().to_owned());
        }
        (response.status(), response.into_body())
    }

    // The result of one JSON-RPC request, read from the event stream it answers on.
    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let (status, mut stream) = self.post(body, None).await;
        assert_eq!(status, StatusCode::OK);
        let mut text = String::new();
        while let Some(frame) = stream.frame().await {
            if let Ok(data) = frame.unwrap().into_data() {
                text.push_str(std::str::from_utf8(&data).unwrap());
            }
            let answer = text
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
                .find(|message| message["id"] == id);
            if let Some(answer) = answer {
                return answer["result"].clone();
            }
        }
        panic!("no answer to {method}: {text}");
    }

    // A tool's reply: whether it is an error, and its JSON text.
    async fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
        let params = json!({ "name": tool, "arguments": arguments });
        let result = self.request("tools/call", params).await;
        let text = result["content"][0]["text"].as_str().unwrap();
        (
            result["isError"] == true,
            serde_json::from_str(text).unwrap(),
        )
    }
}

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
