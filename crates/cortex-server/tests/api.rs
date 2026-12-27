mod common;

use std::collections::HashMap;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{ADMIN, TestServer, bytes, idle_worker, json};
use cortex_server::domain::directory::DirectoryError;
use cortex_server::domain::staging::{Author, stage_and_commit};
use cortex_server::domain::vault_host::create_vault;
use http_body_util::BodyExt;
use vault_core::{Actor, ActorKind, RevHash};

#[tokio::test]
async fn init_makes_one_admin_with_a_vault() {
    let server = TestServer::start(&[], idle_worker()).await;
    let root = server.data.vault_root(&server.admin.vault_id);
    assert!(root.join(".cortex").is_dir());
    assert!(server.admin.admin);
    assert_eq!(server.admin.vault_id.len(), 16);
    let again = server
        .directory
        .init_admin("bob", "bob@example.com", None, |vault_id| {
            create_vault(&server.data, vault_id)
        });
    assert!(matches!(again, Err(DirectoryError::AlreadyInitialized)));
    assert_eq!(server.directory.users().unwrap().len(), 1);
}

#[tokio::test]
async fn init_refuses_bad_names_and_emails_and_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = cortex_server::config::DataDir::new(dir.path());
    let directory = cortex_server::domain::directory::Directory::open(&data.server_db()).unwrap();
    let make = |vault_id: &str| create_vault(&data, vault_id);
    assert!(matches!(
        directory.init_admin("Alice", "alice@example.com", None, make),
        Err(DirectoryError::InvalidUserName),
    ));
    assert!(matches!(
        directory.init_admin("alice", "alice", None, make),
        Err(DirectoryError::InvalidEmail),
    ));
    let failed = directory.init_admin("alice", "alice@example.com", None, |_| {
        Err(vault_core::VaultError::ReadOnly)
    });
    assert!(matches!(failed, Err(DirectoryError::Vault(_))));
    assert!(directory.users().unwrap().is_empty());
}

#[tokio::test]
async fn device_tokens_open_api_routes_and_nothing_else_does() {
    let server = TestServer::start(&[], idle_worker()).await;
    let device = server.paired_token(ADMIN, "Laptop").await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap()
        .token;

    let response = server.get("/api/v1/vaults", Some(&device)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = json(response).await;
    assert_eq!(
        listed,
        serde_json::json!({ "vaults": [{
            "vault_id": server.admin.vault_id,
            "kind": "personal",
            "name": server.admin.display_name,
            "role": "owner",
            "agent_access": "read_write",
            "archived": false,
        }] }),
    );

    // A different last character, whatever the real one is.
    let last = if device.ends_with('0') { '1' } else { '0' };
    let tampered = format!("{}{last}", &device[..device.len() - 1]);
    for token in [
        None,
        Some("nonsense"),
        Some(agent.as_str()),
        Some(tampered.as_str()),
    ] {
        let response = server.get("/api/v1/vaults", token).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    }
}

#[tokio::test]
async fn agent_tokens_reach_mcp_and_device_tokens_do_not() {
    let server = TestServer::start(&[], idle_worker()).await;
    let device = server.paired_token(ADMIN, "Laptop").await;
    let agent = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mcp = |token: Option<&str>| {
        let mut request = Request::post("/mcp");
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        request.body(Body::empty()).unwrap()
    };
    // Past the token check: MCP itself refuses an empty request.
    let status = server.send(mcp(Some(&agent.token))).await.status();
    assert!(
        status.is_client_error() && status != StatusCode::UNAUTHORIZED,
        "{status}"
    );
    assert_eq!(
        server.send(mcp(Some(&device))).await.status(),
        StatusCode::UNAUTHORIZED,
    );
    assert_eq!(
        server.send(mcp(None)).await.status(),
        StatusCode::UNAUTHORIZED
    );

    server.directory.revoke_agent_token(&agent.id).unwrap();
    assert_eq!(
        server.send(mcp(Some(&agent.token))).await.status(),
        StatusCode::UNAUTHORIZED,
    );
    let listed = server.directory.agent_tokens(ADMIN).unwrap();
    assert!(listed[0].revoked);
}

#[tokio::test]
async fn a_revoked_device_is_refused() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Phone").await;
    let other = server.paired_token(ADMIN, "Tablet").await;
    assert_eq!(
        server.get("/api/v1/vaults", Some(&token)).await.status(),
        StatusCode::OK,
    );
    server.directory.revoke_device("alice-phone").unwrap();
    assert_eq!(
        server.get("/api/v1/vaults", Some(&token)).await.status(),
        StatusCode::UNAUTHORIZED,
    );
    assert_eq!(
        server.get("/api/v1/vaults", Some(&other)).await.status(),
        StatusCode::OK,
    );
    assert!(matches!(
        server.directory.revoke_device("alice-phone"),
        Err(DirectoryError::UnknownDevice(_)),
    ));
}

#[tokio::test]
async fn another_users_vault_answers_like_a_missing_one() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let bob = server.directory.user("bob").unwrap();
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bobs = server.paired_token("bob", "Laptop").await;
    let history = |vault_id: &str| format!("/api/v1/vaults/{vault_id}/history?path=plan.md");

    let theirs = server.get(&history(&bob.vault_id), Some(&alice)).await;
    assert_eq!(theirs.status(), StatusCode::NOT_FOUND);
    let theirs = json(theirs).await;
    let missing = json(server.get(&history("ffffffffffffffff"), Some(&alice)).await).await;
    assert_eq!(theirs, missing);
    assert_eq!(theirs["code"], "NOT_FOUND");

    let blob = format!(
        "/api/v1/vaults/{}/history/blob?path=plan.md&commit=abcd",
        bob.vault_id,
    );
    assert_eq!(
        server.get(&blob, Some(&alice)).await.status(),
        StatusCode::NOT_FOUND,
    );
    assert_eq!(
        server
            .get(&history(&bob.vault_id), Some(&bobs))
            .await
            .status(),
        StatusCode::OK,
    );
    let listed = json(server.get("/api/v1/vaults", Some(&bobs)).await).await;
    assert_eq!(listed["vaults"][0]["vault_id"], bob.vault_id);
}

// Commits the admin's vault as it is now, as the Git worker would.
async fn commit_now(server: &TestServer, authors: HashMap<String, Author>) -> usize {
    let vault = server.vaults.get(&server.admin.vault_id).unwrap();
    let git = std::sync::Arc::clone(&server.git);
    vault
        .service
        .run(move |vault| {
            vault.with_git_commit(|root, deleted| {
                let owner = Author::human(ADMIN);
                stage_and_commit(&git, root, deleted, &authors, &owner, |_| {
                    Some("alice@example.com".to_owned())
                })
            })
        })
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn history_lists_a_notes_commits_and_serves_old_versions() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    let (path, first_rev) = server.agent_creates("plan", "First draft.\n").await;
    let agent = Author::of(&Actor::new(ADMIN, ActorKind::Agent));
    assert_eq!(
        commit_now(&server, HashMap::from([(path.clone(), agent)])).await,
        1,
    );
    let second = b"# Plan\n\nSecond draft.\n";
    server.write(&path, second, ActorKind::Human).await;
    assert_eq!(commit_now(&server, HashMap::new()).await, 1);

    let base = format!("/api/v1/vaults/{}/history", server.admin.vault_id);
    let page = json(
        server
            .get(&format!("{base}?path={path}"), Some(&token))
            .await,
    )
    .await;
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["author"], "alice");
    assert_eq!(entries[0]["hash"], RevHash::of(second).as_str());
    assert_eq!(entries[1]["author"], "alice's agent");
    assert_eq!(entries[1]["hash"], first_rev.as_str());
    assert!(page["next_before"].is_null());

    let older = entries[1]["commit"].as_str().unwrap();
    let response = server
        .get(
            &format!("{base}/blob?path={path}&commit={older}"),
            Some(&token),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/markdown; charset=utf-8",
    );
    assert_eq!(RevHash::of(&bytes(response).await), first_rev);

    let newer = entries[0]["commit"].as_str().unwrap();
    let before = json(
        server
            .get(&format!("{base}?path={path}&before={newer}"), Some(&token))
            .await,
    )
    .await;
    assert_eq!(before["entries"].as_array().unwrap().len(), 1);
    assert_eq!(before["entries"][0]["commit"], older);

    let missing = server
        .get(
            &format!("{base}/blob?path=other.md&commit={older}"),
            Some(&token),
        )
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let bad_commit = server
        .get(
            &format!("{base}/blob?path={path}&commit=HEAD"),
            Some(&token),
        )
        .await;
    assert_eq!(bad_commit.status(), StatusCode::NOT_FOUND);
    let bad_path = server
        .get(&format!("{base}?path=../etc/passwd"), Some(&token))
        .await;
    assert_eq!(bad_path.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json(bad_path).await["code"], "PATH_INVALID");
}

#[tokio::test]
async fn history_pages_hold_fifty_commits() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    for n in 0..52 {
        server
            .write(
                "log.md",
                format!("Entry {n}\n").as_bytes(),
                ActorKind::Human,
            )
            .await;
        commit_now(&server, HashMap::new()).await;
    }
    let base = format!(
        "/api/v1/vaults/{}/history?path=log.md",
        server.admin.vault_id
    );
    let first = json(server.get(&base, Some(&token)).await).await;
    assert_eq!(first["entries"].as_array().unwrap().len(), 50);
    let next = first["next_before"].as_str().unwrap();
    assert_eq!(next, first["entries"][49]["commit"]);
    let second = json(
        server
            .get(&format!("{base}&before={next}"), Some(&token))
            .await,
    )
    .await;
    assert_eq!(second["entries"].as_array().unwrap().len(), 2);
    assert_eq!(
        second["entries"][1]["hash"],
        RevHash::of(b"Entry 0\n").as_str(),
    );
    assert!(second["next_before"].is_null());
}

#[tokio::test]
async fn history_of_a_vault_with_no_commits_is_empty() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    let uri = format!(
        "/api/v1/vaults/{}/history?path=plan.md",
        server.admin.vault_id
    );
    let page = json(server.get(&uri, Some(&token)).await).await;
    assert_eq!(page["entries"], serde_json::json!([]));
}

// The next SSE frame's text, waiting at most a few seconds.
async fn next_frame(body: &mut Body) -> String {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("an event in time")
            .unwrap()
            .unwrap();
        if let Ok(data) = frame.into_data() {
            let text = String::from_utf8(data.to_vec()).unwrap();
            // Keep-alive comments carry no event.
            if !text.starts_with(':') {
                return text;
            }
        }
    }
}

#[tokio::test]
async fn events_stream_a_change_when_a_note_is_written() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    let response = server.get("/api/v1/events", Some(&token)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut body = response.into_body();

    // Another user's write is not theirs to hear.
    let bob = server.directory.user("bob").unwrap();
    let bobs = server.vaults.get(&bob.vault_id).unwrap();
    bobs.service
        .run(|vault| {
            let path = vault_core::VaultPath::parse("secret.md").unwrap();
            vault.save(
                &path,
                b"Bob's\n",
                None,
                &vault_core::Actor::new("bob", ActorKind::Human),
            )
        })
        .await
        .unwrap()
        .unwrap();
    server.write("plan.md", b"Plan\n", ActorKind::Human).await;

    let frame = next_frame(&mut body).await;
    assert!(frame.starts_with("event: change\n"), "{frame}");
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    let event: serde_json::Value = serde_json::from_str(data).unwrap();
    assert_eq!(
        event,
        serde_json::json!({
            "type": "change",
            "vault_id": server.admin.vault_id,
            "paths": ["plan.md"],
        }),
    );
}

#[tokio::test]
async fn revoking_a_device_ends_its_open_event_stream() {
    let server = TestServer::start(&[], idle_worker()).await;
    let phone = server.paired_token(ADMIN, "Phone").await;
    let tablet = server.paired_token(ADMIN, "Tablet").await;
    let mut phones = server.get("/api/v1/events", Some(&phone)).await.into_body();
    let mut tablets = server
        .get("/api/v1/events", Some(&tablet))
        .await
        .into_body();

    server.directory.revoke_device("alice-phone").unwrap();
    // A change before the next device check isn't delivered either.
    server.write("plan.md", b"Plan\n", ActorKind::Human).await;
    // Only keep-alive comments may come before the end.
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), phones.frame())
            .await
            .expect("the stream ends in time");
        let Some(frame) = frame else { break };
        if let Ok(data) = frame.unwrap().into_data() {
            assert!(data.starts_with(b":"), "{data:?}");
        }
    }

    let frame = next_frame(&mut tablets).await;
    assert!(frame.starts_with("event: change\n"), "{frame}");
}

#[tokio::test]
async fn events_start_with_a_standing_backup_warning() {
    let server = TestServer::start(&[], idle_worker()).await;
    let token = server.paired_token(ADMIN, "Laptop").await;
    server
        .events
        .publish(cortex_server::domain::events::ServerEvent::BackupFailing {
            vault_id: server.admin.vault_id.clone(),
            retry_in_secs: 30,
        });
    let mut body = server.get("/api/v1/events", Some(&token)).await.into_body();
    let frame = next_frame(&mut body).await;
    assert!(frame.starts_with("event: backup_failing\n"), "{frame}");
    assert!(frame.contains(r#""retry_in_secs":30"#), "{frame}");
}

#[tokio::test]
async fn an_overlong_anchor_is_refused() {
    let server = TestServer::start(&[], idle_worker()).await;
    let device = server.paired_token(ADMIN, "Laptop").await;
    let text = "# Plan\n\nThe plan is ready.\n";
    server
        .write("plan.md", text.as_bytes(), ActorKind::Human)
        .await;
    let uri = format!(
        "/api/v1/vaults/{}/comments?path=plan.md",
        server.admin.vault_id
    );
    let start =
        |anchor: String| serde_json::json!({ "op": "start", "anchor": anchor, "text": "Why?" });
    let response = server
        .call(
            Method::POST,
            &uri,
            Some(&device),
            Some(start("p".repeat(5_001))),
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json(response).await;
    assert_eq!(
        (body["code"].as_str(), body["message"].as_str()),
        (
            Some("PATH_INVALID"),
            Some("anchor is at most 5000 characters")
        )
    );
    let root = server.data.vault_root(&server.admin.vault_id);
    assert_eq!(std::fs::read_to_string(root.join("plan.md")).unwrap(), text);
    // A quote within the limit still starts a thread.
    let response = server
        .call(
            Method::POST,
            &uri,
            Some(&device),
            Some(start("plan".to_owned())),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

// A page as written before comments had ids: the admin's three comments, two the same.
const OLD_THREAD: &str = "The <mark data-c=\"c1\">plan</mark>.\n\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “plan” (`mode: comment_only` · `status: open`)\n> **alice:** ok\n> **alice:** ok\n> **alice:** Third.\n<!-- cortex-review:end -->\n";

#[tokio::test]
async fn two_devices_deleting_from_an_old_thread_never_take_another_comment() {
    let server = TestServer::start(&[], idle_worker()).await;
    let devices = [
        server.paired_token(ADMIN, "Laptop").await,
        server.paired_token(ADMIN, "Phone").await,
    ];
    let old = OLD_THREAD.replace("alice", ADMIN);
    server
        .write("plan.md", old.as_bytes(), ActorKind::Human)
        .await;
    let uri = format!(
        "/api/v1/vaults/{}/comments?path=plan.md",
        server.admin.vault_id
    );
    let file = server
        .data
        .vault_root(&server.admin.vault_id)
        .join("plan.md");
    // Both devices read the same ids from their copy of the page.
    let review = &old[old.find("<!-- cortex-review").unwrap()..];
    let ids: Vec<String> = vault_core::review_threads(review)[0]
        .comments
        .iter()
        .map(|comment| comment.id.clone())
        .collect();
    let delete = |id: &str| serde_json::json!({ "op": "delete", "thread": "c1", "commentId": id });
    // Both delete the first comment at once, then the phone deletes the second.
    let (one, two) = tokio::join!(
        server.call(Method::POST, &uri, Some(&devices[0]), Some(delete(&ids[0]))),
        server.call(Method::POST, &uri, Some(&devices[1]), Some(delete(&ids[0]))),
    );
    for response in [one, two] {
        assert_eq!(response.status(), StatusCode::OK);
        let left = json(response).await;
        assert_eq!(left["comments"].as_array().unwrap().len(), 2, "{left}");
        assert_eq!(left["comments"][0]["id"], ids[1].as_str());
    }
    let response = server
        .call(Method::POST, &uri, Some(&devices[1]), Some(delete(&ids[1])))
        .await;
    let left = json(response).await;
    assert_eq!(
        left["comments"],
        serde_json::json!([{ "id": ids[2], "writer": ADMIN, "text": "Third." }])
    );

    // An older client's delete, by place, is refused in words and changes nothing.
    let stored = std::fs::read_to_string(&file).unwrap();
    let by_place =
        serde_json::json!({ "op": "delete", "thread": "c1", "comment": 0, "opId": "old-1" });
    let response = server
        .call(Method::POST, &uri, Some(&devices[0]), Some(by_place))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = json(response).await;
    assert_eq!(body["code"], "POLICY_DENIED");
    let said = body["message"].as_str().unwrap();
    assert!(said.contains("Update the app"), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), stored);

    // The last one takes the thread, and deleting it again is harmless.
    for _ in 0..2 {
        let response = server
            .call(Method::POST, &uri, Some(&devices[0]), Some(delete(&ids[2])))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(json(response).await.is_null());
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "The plan.\n");
}
