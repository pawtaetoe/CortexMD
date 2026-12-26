// Requests that take a while (docs/02 §1, Revocation; docs/06 §2, §3): the sender's sign-in and
// access are checked again once the body is in and any wait is over, so they hold when the
// change is made.
mod common;

use std::sync::mpsc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header, request};
use axum::response::Response;
use common::{
    ADMIN, McpClient, PASSWORD_QUEUE, TestServer, hold_password_checks, idle_worker, json,
    until_queue_full,
};
use cortex_server::domain::directory::DirectoryError;
use cortex_server::domain::spaces::NewMember;
use cortex_server::domain::vault_host::create_vault;
use futures_util::FutureExt;
use serde_json::json;
use tower::ServiceExt;
use vault_core::{ActorKind, RevHash};

const VAULTS: &str = "/api/v1/vaults";
const TEXT: &str = "# Late\n";
const NOTES: &str = "# Notes\n";

// Alice's server, with Bob an editor in her space and on her shared page `acme.md`.
struct Team {
    server: TestServer,
    bob: String,
    space: String,
    // Bob's share root, where the page is `acme.md`.
    root: String,
}

impl Team {
    async fn start() -> Self {
        let server = TestServer::start(&["bob"], idle_worker()).await;
        let alice = server.paired_token(ADMIN, "Laptop").await;
        let bob = server.paired_token("bob", "Phone").await;
        let directory = &server.directory;
        let space = directory
            .create_space(&server.admin, "Team", |id| create_vault(&server.data, id))
            .unwrap()
            .vault_id;
        let member = NewMember::User("bob".to_owned());
        directory
            .add_member(&server.admin, &space, &member, "editor")
            .unwrap();
        for (path, text) in [("acme.md", "# Acme\n"), ("acme/notes.md", NOTES)] {
            server.write(path, text.as_bytes(), ActorKind::Human).await;
        }
        let shares = format!("{VAULTS}/{}/shares?path=acme.md", server.admin.vault_id);
        let edit = json!({ "user": "bob", "level": "edit" });
        let shared = server
            .call(Method::PUT, &shares, Some(&alice), Some(edit))
            .await;
        assert_eq!(shared.status(), StatusCode::OK);
        let shares = json(server.get(&shares, Some(&alice)).await).await;
        let root = format!("p-{}", shares["pageId"].as_str().unwrap());
        Self {
            server,
            bob,
            space,
            root,
        }
    }

    // Bob's upload of `TEXT` to `path`, while `meanwhile` runs before the body arrives.
    async fn upload_while(&self, vault_id: &str, path: &str, meanwhile: impl FnOnce()) -> Response {
        let request = Request::put(file_uri(vault_id, path))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bob))
            .header("x-content-sha256", RevHash::of(TEXT.as_bytes()).as_str());
        let meanwhile = async { meanwhile() };
        self.server.send_while(request, TEXT, meanwhile).await
    }

    fn sign_out(&self, token: &str) {
        let directory = &self.server.directory;
        let session = directory.authenticate_device(token).unwrap().unwrap();
        directory.revoke_device(&session.device_id).unwrap();
    }

    fn holds(&self, vault_id: &str, path: &str) -> bool {
        self.server.data.vault_root(vault_id).join(path).exists()
    }
}

fn file_uri(vault_id: &str, path: &str) -> String {
    format!("{VAULTS}/{vault_id}/sync/file?path={path}")
}

fn json_request(method: Method, uri: &str, token: &str) -> request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
}

#[tokio::test]
async fn a_slow_upload_is_stored_while_its_sender_stays_signed_in() {
    let team = Team::start().await;
    let tablet = team.server.paired_token("bob", "Tablet").await;
    let answer = team
        .upload_while(&team.space, "late.md", || team.sign_out(&tablet))
        .await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert!(team.holds(&team.space, "late.md"));

    let answer = team.upload_while(&team.root, "acme/late.md", || {}).await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert!(team.holds(&team.server.admin.vault_id, "acme/late.md"));
}

#[tokio::test]
async fn an_upload_needs_its_device_signed_in_once_received() {
    let team = Team::start().await;
    let answer = team
        .upload_while(&team.space, "late.md", || team.sign_out(&team.bob))
        .await;
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    assert!(!team.holds(&team.space, "late.md"));
}

#[tokio::test]
async fn an_upload_to_ones_own_vault_needs_the_sign_in_a_new_password_ended() {
    let team = Team::start().await;
    let own = team.server.directory.user("bob").unwrap().vault_id;
    let answer = team
        .upload_while(&own, "late.md", || {
            team.server
                .directory
                .set_password("bob", "another-hash")
                .unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    assert!(!team.holds(&own, "late.md"));
}

#[tokio::test]
async fn an_upload_needs_its_sender_in_the_space_once_received() {
    let team = Team::start().await;
    let (directory, admin) = (&team.server.directory, &team.server.admin);
    let answer = team
        .upload_while(&team.space, "late.md", || {
            directory.remove_member(admin, &team.space, "bob").unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
    assert!(!team.holds(&team.space, "late.md"));
}

#[tokio::test]
async fn an_upload_needs_its_sender_to_be_an_editor_once_received() {
    let team = Team::start().await;
    let (directory, admin) = (&team.server.directory, &team.server.admin);
    let answer = team
        .upload_while(&team.space, "late.md", || {
            directory
                .set_member_role(admin, &team.space, "bob", "viewer")
                .unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert!(!team.holds(&team.space, "late.md"));
}

#[tokio::test]
async fn an_upload_needs_the_space_unarchived_once_received() {
    let team = Team::start().await;
    let (directory, admin) = (&team.server.directory, &team.server.admin);
    let answer = team
        .upload_while(&team.space, "late.md", || {
            directory.archive_space(admin, &team.space).unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert!(!team.holds(&team.space, "late.md"));
}

#[tokio::test]
async fn a_guests_upload_needs_their_device_signed_in_once_received() {
    for path in ["acme/late.md", ".attachments/late.png"] {
        let team = Team::start().await;
        let owner = &team.server.admin.vault_id;
        let answer = team
            .upload_while(&team.root, path, || team.sign_out(&team.bob))
            .await;
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert!(!team.holds(owner, "acme/late.md"));
        // An attachment would be kept under a name of the server's own.
        let attachments = team.server.data.vault_root(owner).join(".attachments");
        let kept = std::fs::read_dir(attachments).map_or(0, |files| files.count());
        assert_eq!(kept, 0, "{path}");
    }
}

#[tokio::test]
async fn a_guests_upload_needs_the_page_still_shared_once_received() {
    let team = Team::start().await;
    let owner = &team.server.admin.vault_id;
    let page_id = team.root.strip_prefix("p-").unwrap();
    let answer = team
        .upload_while(&team.root, "acme/late.md", || {
            let directory = &team.server.directory;
            directory.unshare_page(owner, page_id, "bob").unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
    assert!(!team.holds(owner, "acme/late.md"));
}

#[tokio::test]
async fn every_json_change_needs_its_device_signed_in_once_received() {
    let team = Team::start().await;
    let own = format!("{VAULTS}/{}", team.server.admin.vault_id);
    let space = format!("{VAULTS}/{}", team.space);
    let peer = json!({ "name": "Pat", "email": "pat@example.com" });
    let changes = [
        (
            Method::PATCH,
            "/api/v1/me".to_owned(),
            json!({ "name": "Al" }),
        ),
        (
            Method::POST,
            "/api/v1/agent-tokens".to_owned(),
            json!({ "name": "claude" }),
        ),
        (Method::POST, "/api/v1/peers".to_owned(), peer.clone()),
        (Method::PATCH, "/api/v1/peers/none".to_owned(), peer.clone()),
        (
            Method::POST,
            "/api/v1/peers/import".to_owned(),
            json!([peer.clone()]),
        ),
        (Method::POST, "/api/v1/admin/people".to_owned(), peer),
        (
            Method::POST,
            "/api/v1/spaces".to_owned(),
            json!({ "name": "Other" }),
        ),
        (Method::PATCH, space.clone(), json!({ "name": "Other" })),
        (
            Method::POST,
            format!("{space}/repos"),
            json!({ "repos": ["acme/site"] }),
        ),
        (
            Method::POST,
            format!("{space}/members"),
            json!({ "email": "pat@example.com", "role": "editor" }),
        ),
        (
            Method::PATCH,
            format!("{space}/members/bob"),
            json!({ "role": "viewer" }),
        ),
        (
            Method::POST,
            format!("{space}/transfer"),
            json!({ "user": "bob" }),
        ),
        (
            Method::PUT,
            format!("{own}/shares?path=acme.md"),
            json!({ "email": "pat@example.com", "level": "edit" }),
        ),
        (
            Method::POST,
            format!("{own}/shares/forget"),
            json!({ "pageIds": [] }),
        ),
        (
            Method::POST,
            format!("{own}/links?path=acme.md"),
            json!({ "level": "write" }),
        ),
        (
            Method::PATCH,
            format!("{own}/links?path=acme.md&id=none"),
            json!({ "level": "write" }),
        ),
        (
            Method::POST,
            format!("{own}/comments?path=acme.md"),
            json!({ "op": "start", "anchor": "", "text": "Late" }),
        ),
        (
            Method::POST,
            format!("{own}/presence"),
            json!({ "path": "acme.md" }),
        ),
        (
            Method::POST,
            format!("{own}/sync/move"),
            json!({ "from": "acme/notes.md", "to": "acme/moved.md" }),
        ),
    ];
    let mut taken = Vec::new();
    for (n, (method, uri, body)) in changes.into_iter().enumerate() {
        let token = team.server.paired_token(ADMIN, &format!("Desk {n}")).await;
        let request = json_request(method.clone(), &uri, &token);
        let meanwhile = async { team.sign_out(&token) };
        let answer = team
            .server
            .send_while(request, body.to_string(), meanwhile)
            .await;
        if answer.status() != StatusCode::UNAUTHORIZED {
            taken.push((method, uri, answer.status()));
        }
    }
    assert!(taken.is_empty(), "{taken:#?}");
}

#[tokio::test]
async fn a_new_password_also_ends_an_agent_token_still_being_asked_for() {
    let team = Team::start().await;
    let directory = &team.server.directory;
    let request = json_request(Method::POST, "/api/v1/agent-tokens", &team.bob);
    let answer = team
        .server
        .send_while(request, r#"{"name":"claude"}"#, async {
            directory.set_password("bob", "another-hash").unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    assert!(directory.agent_tokens("bob").unwrap().is_empty());
}

// What signs another device or agent in is made in the same step as the check.
#[tokio::test]
async fn a_signed_out_device_makes_no_token_or_code() {
    let team = Team::start().await;
    let directory = &team.server.directory;
    let session = directory.authenticate_device(&team.bob).unwrap().unwrap();
    team.sign_out(&team.bob);
    // A new device of the same name is another one.
    team.server.paired_token("bob", "Phone").await;
    let token = directory.create_own_agent_token(&session, "claude");
    assert!(matches!(token, Err(DirectoryError::SignedOut)), "{token:?}");
    assert!(directory.agent_tokens("bob").unwrap().is_empty());
    let code = directory.device_code(&session);
    assert!(matches!(code, Err(DirectoryError::SignedOut)), "{code:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_call_needs_its_token_live_once_received() {
    let team = Team::start().await;
    let directory = &team.server.directory;
    let agent = directory.create_agent_token("bob", "claude").unwrap();
    let client = McpClient::connect(&team.server, agent.token).await;
    let note = json!({ "path": "late", "title": "Late", "body": "Too late." });
    let call = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": { "name": "kb_create_note", "arguments": note },
    });
    let answer = team
        .server
        .send_while(client.message(), call.to_string(), async {
            directory.revoke_agent_token(&agent.id).unwrap();
        })
        .await;
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    let own = directory.user("bob").unwrap().vault_id;
    assert!(!team.holds(&own, "late.md"));
}

// A link's password is hashed in turn, so the change can wait after its body is in.
#[tokio::test]
async fn a_links_new_password_needs_its_device_signed_in_once_hashed() {
    let server = TestServer::with_links(&[], None).await;
    server.write("acme.md", b"# Acme\n", ActorKind::Human).await;
    let links = server.links.clone().unwrap();
    let vault_id = &server.admin.vault_id;
    let uri = format!("{VAULTS}/{vault_id}/links?path=acme.md");
    let laptop = server.paired_token(ADMIN, "Laptop").await;
    let read = Some(json!({ "level": "read" }));
    let made = server.call(Method::POST, &uri, Some(&laptop), read).await;
    let id = json(made).await["link"]["id"].as_str().unwrap().to_owned();

    for (method, uri) in [
        (Method::POST, uri.clone()),
        (Method::PATCH, format!("{uri}&id={id}")),
    ] {
        let token = server.paired_token(ADMIN, "Desk").await;
        let held = hold_password_checks(&links.passwords).await;
        let mut ahead: Vec<_> = (1..PASSWORD_QUEUE)
            .map(|_| links.passwords.verify_absent(String::new()).boxed())
            .collect();
        for check in &mut ahead {
            assert_eq!(check.now_or_never(), None);
        }
        let body = json!({ "password": "open sesame" }).to_string();
        let request = json_request(method.clone(), &uri, &token)
            .body(Body::from(body))
            .unwrap();
        let asking = tokio::spawn(server.app.clone().oneshot(request));
        until_queue_full(&links.passwords).await;
        server
            .directory
            .set_password(ADMIN, &format!("{method}-hash"))
            .unwrap();
        drop((held, ahead));
        let answer = asking.await.unwrap().unwrap();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED, "{method}");
        let kept = server.directory.vault_links(vault_id).unwrap();
        assert_eq!(kept.len(), 1, "{method}");
        assert_eq!(kept[0].password_hash, None, "{method}");
    }
}

// A vault does one thing at a time. The answer is the same if a delete gets this far only
// after the sign-out, so the pause can't fail the test.
#[tokio::test]
async fn a_delete_waiting_for_its_vault_needs_its_device_signed_in() {
    let team = Team::start().await;
    let own = &team.server.admin.vault_id;
    let vault = team.server.vaults.get(own).unwrap();
    for (user, vault_id) in [(ADMIN, own), ("bob", &team.root)] {
        let token = team.server.paired_token(user, "Desk").await;
        let request = Request::delete(file_uri(vault_id, "acme/notes.md"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header("x-base-hash", RevHash::of(NOTES.as_bytes()).as_str())
            .body(Body::empty())
            .unwrap();
        let (free, freed) = mpsc::channel::<()>();
        let busy = vault.service.run(move |_| freed.recv().unwrap());
        let deleting = async {
            let deleting = tokio::spawn(team.server.app.clone().oneshot(request));
            tokio::time::sleep(Duration::from_millis(300)).await;
            team.sign_out(&token);
            free.send(()).unwrap();
            deleting.await.unwrap().unwrap()
        };
        let (done, answer) = tokio::join!(busy, deleting);
        done.unwrap();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED, "{user}");
        assert!(team.holds(own, "acme/notes.md"), "{user}");
    }
}
