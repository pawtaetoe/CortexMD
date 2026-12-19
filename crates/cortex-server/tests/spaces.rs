// Shared spaces (docs/06 §2-§8, phase7-plan 7b): spaces and their members, roles on sync,
// presence, Recent Changes, and what agents reach.
mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{ADMIN, McpClient, RecordingMailer, TestServer, bytes, idle_worker, json};
use cortex_server::db::ServerDb;
use cortex_server::db::spaces;
use cortex_server::db::users::{self, NewUser};
use cortex_server::domain::events::{PresenceUser, ServerEvent};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use vault_core::{Actor, ActorKind, RevHash, VaultPath};

const SPACES: &str = "/api/v1/spaces";
const VAULTS: &str = "/api/v1/vaults";

// Makes a space called `name` as `token`'s user; its vault id.
async fn create_space(server: &TestServer, token: &str, name: &str) -> String {
    let response = server
        .call(
            Method::POST,
            SPACES,
            Some(token),
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    json(response).await["vaultId"].as_str().unwrap().to_owned()
}

async fn add_member(server: &TestServer, token: &str, vault_id: &str, body: Value) -> Value {
    let response = server
        .call(
            Method::POST,
            &format!("{VAULTS}/{vault_id}/members"),
            Some(token),
            Some(body),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    json(response).await
}

// The status and error code of a call that should fail.
async fn refused(
    server: &TestServer,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = server.call(method, uri, Some(token), body).await;
    let status = response.status();
    (status, json(response).await)
}

// The vaults `token`'s user sees, by vault id.
async fn listed(server: &TestServer, token: &str) -> Vec<Value> {
    let vaults = json(server.get(VAULTS, Some(token)).await).await;
    vaults["vaults"].as_array().unwrap().clone()
}

fn find<'a>(vaults: &'a [Value], vault_id: &str) -> Option<&'a Value> {
    vaults.iter().find(|vault| vault["vault_id"] == vault_id)
}

fn add_guest(server: &TestServer, name: &str) {
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    users::insert(
        db.conn(),
        &NewUser {
            name,
            display_name: name,
            email: &format!("{name}@example.com"),
            vault_id: None,
            admin: false,
        },
    )
    .unwrap();
}

// A sync push of `text` to `path` in `vault_id`.
async fn push(
    server: &TestServer,
    token: &str,
    vault_id: &str,
    path: &str,
    text: &str,
) -> StatusCode {
    let hash = RevHash::of(text.as_bytes());
    let request = Request::put(format!("{VAULTS}/{vault_id}/sync/file?path={path}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("x-content-sha256", hash.as_str())
        .body(Body::from(text.to_owned()))
        .unwrap();
    server.send(request).await.status()
}

#[tokio::test]
async fn a_space_is_created_renamed_deleted_and_restored() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;

    let response = server
        .call(
            Method::POST,
            SPACES,
            Some(&alice),
            Some(json!({ "name": "Team Notes" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json(response).await,
        json!({ "vaultId": "s-team-notes", "slug": "team-notes", "name": "Team Notes" }),
    );
    assert_eq!(
        create_space(&server, &alice, "Team notes!").await,
        "s-team-notes-2"
    );
    assert!(
        server
            .data
            .vault_root("s-team-notes")
            .join(".cortex")
            .is_dir()
    );

    let vaults = listed(&server, &alice).await;
    assert_eq!(vaults[0]["kind"], "personal");
    assert_eq!(vaults[0].get("slug"), None);
    assert_eq!(
        find(&vaults, "s-team-notes").unwrap(),
        &json!({
            "vault_id": "s-team-notes",
            "kind": "space",
            "name": "Team Notes",
            "slug": "team-notes",
            "role": "owner",
            "agent_access": "read_write",
            "archived": false,
            "repos": [],
        }),
    );

    // Renaming keeps the slug; others don't see the space at all.
    let space = format!("{VAULTS}/s-team-notes");
    let rename = json!({ "name": "Garden Club" });
    let response = server
        .call(Method::PATCH, &space, Some(&alice), Some(rename.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let renamed = listed(&server, &alice).await;
    let renamed = find(&renamed, "s-team-notes").unwrap();
    assert_eq!(renamed["name"], "Garden Club");
    assert_eq!(renamed["slug"], "team-notes");
    let (status, body) = refused(&server, Method::PATCH, &space, &bob, Some(rename)).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::NOT_FOUND, &json!("NOT_FOUND"))
    );
    assert_eq!(body["message"], "space does not exist");
    assert!(find(&listed(&server, &bob).await, "s-team-notes").is_none());
    let personal = format!("{VAULTS}/{}", server.admin.vault_id);
    let (status, _) = refused(&server, Method::DELETE, &personal, &alice, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let response = server
        .call(Method::DELETE, &space, Some(&alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(find(&listed(&server, &alice).await, "s-team-notes").is_none());
    let members = format!("{space}/members");
    let (status, _) = refused(&server, Method::GET, &members, &alice, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Its folder stays for the admin's `spaces restore`.
    assert!(server.data.vault_root("s-team-notes").is_dir());
    let restored = server.directory.restore_space("team-notes").unwrap();
    assert_eq!(restored.name, "Garden Club");
    assert!(find(&listed(&server, &alice).await, "s-team-notes").is_some());
}

#[tokio::test]
async fn removing_an_owner_hands_their_space_to_an_editor() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault_id = create_space(&server, &bob, "Bob's").await;
    add_member(
        &server,
        &bob,
        &vault_id,
        json!({ "user": ADMIN, "role": "editor" }),
    )
    .await;
    let response = server
        .call(
            Method::DELETE,
            "/api/v1/admin/people/bob",
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let vaults = listed(&server, &alice).await;
    assert_eq!(find(&vaults, &vault_id).unwrap()["role"], "owner");
}

#[tokio::test]
async fn guests_cannot_create_spaces() {
    let server = TestServer::start(&[], idle_worker()).await;
    add_guest(&server, "gina");
    let gina = server.paired_token("gina", "Phone").await;
    let (status, body) = refused(
        &server,
        Method::POST,
        SPACES,
        &gina,
        Some(json!({ "name": "Mine" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "POLICY_DENIED");
    assert_eq!(body["message"], "Guests can't create spaces.");
}

#[tokio::test]
async fn members_are_added_by_name_or_email_and_managed_by_the_owner() {
    let mailer = Arc::new(RecordingMailer::default());
    let server = TestServer::with_mail(&["bob"], Arc::clone(&mailer)).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    let members = format!("{VAULTS}/{vault_id}/members");

    let added = add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "editor" }),
    )
    .await;
    assert_eq!(
        added,
        json!({
            "member": { "user": "bob", "name": "bob", "email": "bob@example.com", "role": "editor", "guest": false },
            "invite": null,
        }),
    );
    let told = mailer.wait_for(1).await;
    assert_eq!(told[0].to, "bob@example.com");
    assert!(told[0].subject.contains("Team"), "{}", told[0].subject);

    // An address with no account becomes a guest with an invite.
    let carol = json!({ "email": "Carol@Example.com", "name": "Carol", "role": "viewer" });
    let added = add_member(&server, &alice, &vault_id, carol.clone()).await;
    assert_eq!(added["member"]["email"], "carol@example.com");
    assert_eq!(added["member"]["guest"], true);
    assert_eq!(added["member"]["role"], "viewer");
    assert_eq!(added["invite"]["emailed"], true);
    assert!(
        added["invite"]["code"]
            .as_str()
            .is_some_and(|code| !code.is_empty())
    );
    let carol_user = added["member"]["user"].as_str().unwrap().to_owned();
    let (status, body) = refused(&server, Method::POST, &members, &alice, Some(carol)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "They're already a member of this space.");

    // Any member lists them: the owner, then editors, then viewers.
    let listed = json(server.get(&members, Some(&bob)).await).await;
    let roles: Vec<(&str, &str)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|member| {
            (
                member["user"].as_str().unwrap(),
                member["role"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        roles,
        [
            (ADMIN, "owner"),
            ("bob", "editor"),
            (carol_user.as_str(), "viewer")
        ]
    );

    // Only the owner manages members.
    let dave = json!({ "email": "dave@example.com", "role": "editor" });
    let (status, body) = refused(&server, Method::POST, &members, &bob, Some(dave)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Only this space's owner can do that.");
    let bob_member = format!("{members}/bob");
    let response = server
        .call(
            Method::PATCH,
            &bob_member,
            Some(&alice),
            Some(json!({ "role": "viewer" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (status, body) = refused(
        &server,
        Method::PATCH,
        &bob_member,
        &alice,
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "A member's role is editor or viewer.");
    let (status, body) = refused(
        &server,
        Method::PATCH,
        &format!("{members}/{ADMIN}"),
        &alice,
        Some(json!({ "role": "viewer" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "The owner's role changes only by transferring ownership."
    );

    // Ownership goes to a full user only; the old owner stays as an editor.
    let transfer = format!("{VAULTS}/{vault_id}/transfer");
    let (status, body) = refused(
        &server,
        Method::POST,
        &transfer,
        &alice,
        Some(json!({ "user": carol_user })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "A guest can't own a space.");
    let response = server
        .call(
            Method::POST,
            &transfer,
            Some(&alice),
            Some(json!({ "user": "bob" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let after = json(server.get(&members, Some(&alice)).await).await;
    assert_eq!(after[0]["user"], "bob");
    assert_eq!(after[0]["role"], "owner");
    assert_eq!(after[1]["user"], ADMIN);
    assert_eq!(after[1]["role"], "editor");
    let space = format!("{VAULTS}/{vault_id}");
    let (status, _) = refused(
        &server,
        Method::PATCH,
        &space,
        &alice,
        Some(json!({ "name": "Mine" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let response = server
        .call(
            Method::DELETE,
            &format!("{members}/{carol_user}"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let left = json(server.get(&members, Some(&bob)).await).await;
    assert_eq!(left.as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_cannot_push_and_an_archived_space_is_read_only() {
    let server = TestServer::start(&["bob", "dave"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let dave = server.paired_token("dave", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "viewer" }),
    )
    .await;

    let manifest = format!("{VAULTS}/{vault_id}/sync/manifest?since=0");
    assert_eq!(
        server.get(&manifest, Some(&bob)).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server.get(&manifest, Some(&dave)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        push(&server, &alice, &vault_id, "a.md", "hello\n").await,
        StatusCode::OK
    );

    let put = Request::put(format!("{VAULTS}/{vault_id}/sync/file?path=b.md"))
        .header(header::AUTHORIZATION, format!("Bearer {bob}"))
        .header("x-content-sha256", RevHash::of(b"mine\n").as_str())
        .body(Body::from("mine\n"))
        .unwrap();
    let response = server.send(put).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = json(response).await;
    assert_eq!(body["code"], "POLICY_DENIED");
    assert_eq!(body["message"], "You can only view this space.");
    let delete = format!("{VAULTS}/{vault_id}/sync/file?path=a.md");
    let (status, _) = refused(&server, Method::DELETE, &delete, &bob, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let moved = json!({ "from": "a.md", "to": "c.md" });
    let (status, _) = refused(
        &server,
        Method::POST,
        &format!("{VAULTS}/{vault_id}/sync/move"),
        &bob,
        Some(moved),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Archived: read-only to everyone, still listed; only the owner archives or deletes.
    let archive = format!("{VAULTS}/{vault_id}/archive");
    let (status, _) = refused(&server, Method::POST, &archive, &bob, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = server
        .call(Method::POST, &archive, Some(&alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    for token in [&alice, &bob] {
        let vaults = listed(&server, token).await;
        assert_eq!(find(&vaults, &vault_id).unwrap()["archived"], true);
    }
    let put = Request::put(format!("{VAULTS}/{vault_id}/sync/file?path=a.md"))
        .header(header::AUTHORIZATION, format!("Bearer {alice}"))
        .header("x-content-sha256", RevHash::of(b"again\n").as_str())
        .body(Body::from("again\n"))
        .unwrap();
    let response = server.send(put).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json(response).await["message"],
        "This space is archived, so it's read-only."
    );
    assert_eq!(
        server.get(&manifest, Some(&bob)).await.status(),
        StatusCode::OK
    );
    let space = format!("{VAULTS}/{vault_id}");
    let (status, _) = refused(&server, Method::DELETE, &space, &bob, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = server
        .call(Method::DELETE, &space, Some(&alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

// The space's links as `token`'s user lists them.
async fn listed_repos(server: &TestServer, token: &str, vault_id: &str) -> Value {
    find(&listed(server, token).await, vault_id).unwrap()["repos"].clone()
}

#[tokio::test]
async fn only_the_owner_links_repositories_and_every_member_sees_them() {
    let server = TestServer::start(&["bob", "carol", "dave"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let carol = server.paired_token("carol", "Phone").await;
    let dave = server.paired_token("dave", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    for (user, role) in [("bob", "editor"), ("carol", "viewer")] {
        add_member(
            &server,
            &alice,
            &vault_id,
            json!({ "user": user, "role": role }),
        )
        .await;
    }
    let repos = format!("{VAULTS}/{vault_id}/repos");
    let link = |names: Value| json!({ "repos": names });

    // Linked in order; a name already linked, in any case, is skipped.
    let response = server
        .call(
            Method::POST,
            &repos,
            Some(&alice),
            Some(link(json!(["Acme/App", "acme/api"]))),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json(response).await,
        json!({ "repos": ["Acme/App", "acme/api"] })
    );
    let response = server
        .call(
            Method::POST,
            &repos,
            Some(&alice),
            Some(link(json!(["acme/app", "acme/web"]))),
        )
        .await;
    assert_eq!(
        json(response).await,
        json!({ "repos": ["Acme/App", "acme/api", "acme/web"] })
    );
    for token in [&alice, &bob, &carol] {
        assert_eq!(
            listed_repos(&server, token, &vault_id).await,
            json!(["Acme/App", "acme/api", "acme/web"]),
        );
    }
    // The personal vault carries no links.
    assert_eq!(listed(&server, &alice).await[0].get("repos"), None);

    // A bad name links nothing.
    let (status, body) = refused(
        &server,
        Method::POST,
        &repos,
        &alice,
        Some(link(json!(["acme/docs", "not a repo"]))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["message"],
        "That isn't a repository. Write it as owner/name."
    );
    assert_eq!(
        listed_repos(&server, &alice, &vault_id).await,
        json!(["Acme/App", "acme/api", "acme/web"]),
    );

    // Editors and viewers are refused; anyone else is told there is no such space.
    let unlink_api = format!("{repos}/acme/api");
    for token in [&bob, &carol] {
        let (status, body) = refused(
            &server,
            Method::POST,
            &repos,
            token,
            Some(link(json!(["acme/x"]))),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["message"], "Only this space's owner can do that.");
        let (status, _) = refused(&server, Method::DELETE, &unlink_api, token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = refused(
        &server,
        Method::POST,
        &repos,
        &dave,
        Some(link(json!(["acme/x"]))),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = refused(&server, Method::DELETE, &unlink_api, &dave, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(find(&listed(&server, &dave).await, &vault_id).is_none());

    // Unlinking matches any case and is idempotent.
    let response = server
        .call(
            Method::DELETE,
            &format!("{repos}/ACME/API"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json(response).await,
        json!({ "repos": ["Acme/App", "acme/web"] })
    );
    let response = server
        .call(Method::DELETE, &unlink_api, Some(&alice), None)
        .await;
    assert_eq!(
        json(response).await,
        json!({ "repos": ["Acme/App", "acme/web"] })
    );

    // Archived: the links stay listed but can't change.
    let response = server
        .call(
            Method::POST,
            &format!("{VAULTS}/{vault_id}/archive"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (status, body) = refused(
        &server,
        Method::POST,
        &repos,
        &alice,
        Some(link(json!(["acme/x"]))),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "This space is archived, so it's read-only."
    );
    assert_eq!(
        listed_repos(&server, &bob, &vault_id).await,
        json!(["Acme/App", "acme/web"]),
    );

    // Deleted, the space keeps its links for a restore until it is purged with them.
    let space = format!("{VAULTS}/{vault_id}");
    let response = server
        .call(Method::DELETE, &space, Some(&alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    let links = || -> i64 {
        db.conn()
            .query_row(
                "SELECT count(*) FROM space_repos WHERE vault_id = ?1",
                [&vault_id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(links(), 2);
    spaces::set_deleted(db.conn(), &vault_id, Some(0)).unwrap();
    let purged = server.directory.purge_deleted_spaces().unwrap();
    assert_eq!(purged.len(), 1);
    assert_eq!(links(), 0);
}

// The next presence event, skipping others.
async fn next_presence(heard: &mut broadcast::Receiver<ServerEvent>) -> ServerEvent {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), heard.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event, ServerEvent::Presence { .. }) {
            return event;
        }
    }
}

#[tokio::test]
async fn presence_reaches_other_members_and_expires_after_45_seconds() {
    let server = TestServer::start(&["bob", "dave"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let dave = server.paired_token("dave", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "viewer" }),
    )
    .await;
    let presence = format!("{VAULTS}/{vault_id}/presence");
    let mut heard = server.events.subscribe();

    let editing = json!({ "path": "plan.md" });
    let response = server
        .call(Method::POST, &presence, Some(&bob), Some(editing.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let event = next_presence(&mut heard).await;
    let bob_editing = ServerEvent::Presence {
        vault_id: vault_id.clone(),
        path: "plan.md".to_owned(),
        users: vec![PresenceUser {
            user: "bob".to_owned(),
            name: "bob".to_owned(),
        }],
    };
    assert_eq!(event, bob_editing);
    // Bob's own stream never lists him; a non-member can't post.
    let ServerEvent::Presence { users, .. } = event.clone().for_listener("bob") else {
        unreachable!();
    };
    assert!(users.is_empty());
    let (status, _) = refused(
        &server,
        Method::POST,
        &presence,
        &dave,
        Some(editing.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A repeat heartbeat says nothing new; a stale one is dropped.
    server.clock.advance(Duration::from_secs(30));
    server
        .call(Method::POST, &presence, Some(&bob), Some(editing))
        .await;
    server.clock.advance(Duration::from_secs(30));
    server.presence.sweep();
    assert!(heard.try_recv().is_err());
    assert_eq!(
        server.presence.standing(std::slice::from_ref(&vault_id)),
        vec![bob_editing]
    );
    server.clock.advance(Duration::from_secs(16));
    server.presence.sweep();
    let ServerEvent::Presence { path, users, .. } = next_presence(&mut heard).await else {
        unreachable!();
    };
    assert_eq!(path, "plan.md");
    assert!(users.is_empty());

    // `null` clears at once.
    server
        .call(
            Method::POST,
            &presence,
            Some(&alice),
            Some(json!({ "path": "a.md" })),
        )
        .await;
    next_presence(&mut heard).await;
    server
        .call(
            Method::POST,
            &presence,
            Some(&alice),
            Some(json!({ "path": null })),
        )
        .await;
    let ServerEvent::Presence { users, .. } = next_presence(&mut heard).await else {
        unreachable!();
    };
    assert!(users.is_empty());
}

// The next event on an open `/api/v1/events` stream, skipping keep-alive comments.
async fn next_streamed(body: &mut Body) -> Value {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("an event in time")
            .unwrap()
            .unwrap();
        let Ok(data) = frame.into_data() else {
            continue;
        };
        let text = String::from_utf8(data.to_vec()).unwrap();
        if let Some(data) = text.lines().find_map(|line| line.strip_prefix("data: ")) {
            return serde_json::from_str(data).unwrap();
        }
    }
}

#[tokio::test]
async fn an_open_event_stream_follows_space_membership() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    let mut events = server.get("/api/v1/events", Some(&bob)).await.into_body();
    let presence = format!("{VAULTS}/{vault_id}/presence");

    // Added while the stream is open: the space's events reach it at once.
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "viewer" }),
    )
    .await;
    let response = server
        .call(
            Method::POST,
            &presence,
            Some(&alice),
            Some(json!({ "path": "plan.md" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let event = next_streamed(&mut events).await;
    assert_eq!(event["type"], "presence", "{event}");
    assert_eq!(event["vault_id"], vault_id.as_str(), "{event}");
    assert_eq!(event["path"], "plan.md", "{event}");

    // Removed while the stream is open: the space's presence and changes stop at once.
    let response = server
        .call(
            Method::DELETE,
            &format!("{VAULTS}/{vault_id}/members/bob"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = server
        .call(
            Method::POST,
            &presence,
            Some(&alice),
            Some(json!({ "path": "salaries.md" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    server.events.publish(ServerEvent::Change {
        vault_id: vault_id.clone(),
        paths: vec!["salaries.md".to_owned()],
    });
    // Bob's own vault still reaches him, and is the next event he gets.
    let bob_user = server.directory.user("bob").unwrap();
    let bobs_vault = bob_user.vault().unwrap().to_owned();
    server.events.publish(ServerEvent::BackupOk {
        vault_id: bobs_vault.clone(),
    });
    let event = next_streamed(&mut events).await;
    assert_eq!(
        event,
        json!({ "type": "backup_ok", "vault_id": bobs_vault })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_changes_name_who_changed_each_file_and_how() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "editor" }),
    )
    .await;
    let changes = format!("{VAULTS}/{vault_id}/changes");
    assert_eq!(
        json(server.get(&changes, Some(&bob)).await).await,
        json!([])
    );

    assert_eq!(
        push(&server, &bob, &vault_id, "from-bob.md", "Bob\n").await,
        StatusCode::OK
    );
    let vault = server.vaults.get_or_open(&vault_id).await.unwrap();
    vault
        .service
        .run(|vault| {
            let path = VaultPath::parse("from-alice.md").unwrap();
            vault.save(
                &path,
                b"Alice\n",
                None,
                &Actor::new(ADMIN, ActorKind::Agent),
            )
        })
        .await
        .unwrap()
        .unwrap();
    // Pending writes are committed on shutdown, one commit per writer.
    server.vaults.shutdown().await;

    let listed = json(server.get(&changes, Some(&bob)).await).await;
    let mut entries: Vec<(String, String, String, String)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            assert!(change["at"].as_i64().unwrap() > 0);
            assert_eq!(change["commit"].as_str().unwrap().len(), 40);
            let field = |key: &str| change[key].as_str().unwrap().to_owned();
            (field("path"), field("user"), field("name"), field("actor"))
        })
        .collect();
    entries.sort();
    let alice_name = server.admin.display_name.clone();
    assert_eq!(
        entries,
        [
            (
                "from-alice.md".into(),
                ADMIN.into(),
                alice_name,
                "agent".into()
            ),
            (
                "from-bob.md".into(),
                "bob".into(),
                "bob".into(),
                "sync".into()
            ),
        ],
    );

    // A page goes on from a commit.
    let newest = listed[0]["commit"].as_str().unwrap();
    let older = json(
        server
            .get(&format!("{changes}?before={newest}"), Some(&bob))
            .await,
    )
    .await;
    assert_eq!(older.as_array().unwrap().len(), 1);
    assert_eq!(older[0], listed[1]);
    let bad = server
        .get(&format!("{changes}?before=nope"), Some(&bob))
        .await;
    assert_eq!(bad.status(), StatusCode::NOT_FOUND);
    assert!(!bytes(bad).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_reach_spaces_as_their_access_allows() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "viewer" }),
    )
    .await;
    let token = server
        .directory
        .create_agent_token(ADMIN, "claude")
        .unwrap();
    let mut agent = McpClient::connect(&server, token.token).await;

    let mine = json!({ "path": "notes", "title": "Notes", "body": "comet tail" });
    let (failed, created) = agent.call("kb_create_note", mine).await;
    assert!(!failed, "{created}");
    let shared = json!({ "path": "@team/plan", "title": "Plan", "body": "comet ice" });
    let (failed, created) = agent.call("kb_create_note", shared).await;
    assert!(!failed, "{created}");
    assert_eq!(created["path"], "@team/plan.md");
    let in_space = server.data.vault_root(&vault_id).join("plan.md");
    assert!(in_space.is_file());

    let (failed, hits) = agent
        .call("kb_search", json!({ "query": "comet", "space": "team" }))
        .await;
    assert!(!failed, "{hits}");
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["path"], "@team/plan.md");
    let (_, hits) = agent.call("kb_search", json!({ "query": "comet" })).await;
    assert_eq!(hits.as_array().unwrap().len(), 2);

    // Read-only: read, but every write is refused.
    let space = format!("{VAULTS}/{vault_id}");
    let access = |value: &str| json!({ "agentAccess": value });
    let response = server
        .call(
            Method::PATCH,
            &space,
            Some(&alice),
            Some(access("read_only")),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (failed, read) = agent.call("kb_read", json!({ "path": "@team/plan" })).await;
    assert!(!failed, "{read}");
    let other = json!({ "path": "@team/other", "title": "Other", "body": "" });
    let (failed, denied) = agent.call("kb_create_note", other.clone()).await;
    assert!(failed);
    assert_eq!(denied["code"], "POLICY_DENIED");

    // None: the space isn't served at all.
    let response = server
        .call(Method::PATCH, &space, Some(&alice), Some(access("none")))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (failed, _) = agent.call("kb_read", json!({ "path": "@team/plan" })).await;
    assert!(failed);
    let (failed, _) = agent
        .call("kb_search", json!({ "query": "comet", "space": "team" }))
        .await;
    assert!(failed);
    let (status, body) = refused(&server, Method::PATCH, &space, &alice, Some(access("all"))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Agent access is read_write, read_only or none."
    );

    // A viewer's agent only reads, whatever the space allows.
    server
        .call(
            Method::PATCH,
            &space,
            Some(&alice),
            Some(access("read_write")),
        )
        .await;
    let token = server
        .directory
        .create_agent_token("bob", "claude")
        .unwrap();
    let mut bobs = McpClient::connect(&server, token.token).await;
    let (failed, read) = bobs.call("kb_read", json!({ "path": "@team/plan" })).await;
    assert!(!failed, "{read}");
    let (failed, denied) = bobs.call("kb_create_note", other).await;
    assert!(failed);
    assert_eq!(denied["code"], "POLICY_DENIED");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_in_a_space_has_an_agent_for_it() {
    let server = TestServer::start(&[], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_guest(&server, "gina");
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "gina", "role": "editor" }),
    )
    .await;
    let token = server
        .directory
        .create_agent_token("gina", "claude")
        .unwrap();
    let mut agent = McpClient::connect(&server, token.token).await;
    let note = json!({ "path": "@team/hello", "title": "Hello", "body": "Hi." });
    let (failed, created) = agent.call("kb_create_note", note).await;
    assert!(!failed, "{created}");
    assert_eq!(created["path"], "@team/hello.md");
}

#[tokio::test]
async fn a_comment_operation_sent_after_removal_from_the_space_is_refused() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    add_member(
        &server,
        &alice,
        &vault_id,
        json!({ "user": "bob", "role": "editor" }),
    )
    .await;
    assert_eq!(
        push(
            &server,
            &alice,
            &vault_id,
            "plan.md",
            "# Plan\n\nShip it.\n"
        )
        .await,
        StatusCode::OK
    );
    let comments = format!("{VAULTS}/{vault_id}/comments?path=plan.md");
    let start = json!({ "op": "start", "anchor": "Ship", "text": "When?", "opId": "op-1" });
    let response = server
        .call(Method::POST, &comments, Some(&bob), Some(start.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = server
        .call(
            Method::DELETE,
            &format!("{VAULTS}/{vault_id}/members/bob"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (status, body) = refused(&server, Method::POST, &comments, &bob, Some(start)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}
