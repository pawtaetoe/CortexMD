// Shared spaces (docs/06 §2-§8, phase7-plan 7b): spaces and their members, roles on sync,
// presence, Recent Changes, and what agents reach.
mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{ADMIN, McpClient, RecordingMailer, TestServer, bytes, idle_worker, json};
use cortex_server::db::ServerDb;
use cortex_server::db::users::{self, NewUser};
use cortex_server::db::{shares, spaces};
use cortex_server::domain::events::{PresenceUser, ServerEvent};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use vault_core::{Actor, ActorKind, RevHash, Vault, VaultPath};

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

// The marker of `token`'s list, and whether the server knows `earlier`.
async fn marker(server: &TestServer, token: &str, earlier: &str) -> (String, bool) {
    let uri = format!("{VAULTS}?marker={earlier}");
    let list = json(server.get(&uri, Some(token)).await).await;
    let marker = list["marker"].as_str().unwrap().to_owned();
    (marker, list["marker_known"].as_bool().unwrap())
}

// A device asks before removing what the list lacks unless its marker is known, so whatever
// brings a space or shared page into a list needs a marker no older backup has.
#[tokio::test]
async fn whatever_may_join_a_list_makes_a_new_marker_and_the_earlier_ones_stay_known() {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.directory.user("bob").unwrap().id;
    let first = json(server.get(VAULTS, Some(&alice)).await).await;
    assert_eq!(first["marker_known"], false);
    let mut seen = vec![first["marker"].as_str().unwrap().to_owned()];
    assert_eq!(
        marker(&server, &alice, "feed").await,
        (seen[0].clone(), false)
    );

    let db = ServerDb::open(&server.data.server_db()).unwrap();
    let vault_id = create_space(&server, &alice, "Team").await;
    let mut joined = async |what: &str, joins: bool| {
        let last = seen.last().unwrap().clone();
        let (now, known) = marker(&server, &alice, &last).await;
        assert!(known, "{what}");
        assert_eq!(!seen.contains(&now), joins, "{what}");
        if joins {
            seen.push(now);
        }
    };
    joined("a new space", true).await;
    spaces::add_member(db.conn(), &vault_id, bob, "editor").unwrap();
    joined("a new member", true).await;
    spaces::remove_member(db.conn(), &vault_id, bob).unwrap();
    joined("a member removed", false).await;
    spaces::set_deleted(db.conn(), &vault_id, Some(1)).unwrap();
    joined("a space deleted", false).await;
    server.directory.restore_space("team").unwrap();
    joined("a space restored", true).await;
    shares::upsert(db.conn(), "0123456789ab", "v", bob, "view").unwrap();
    joined("a page shared", true).await;
    shares::set_active(db.conn(), "v", "0123456789ab", false).unwrap();
    joined("a share suspended", false).await;
    shares::set_active(db.conn(), "v", "0123456789ab", true).unwrap();
    joined("a share resumed", true).await;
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

// The rows before they joined are of a page moved, one deleted, and versions replaced.
#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_naming_a_version_hears_only_whether_the_log_lost_it() {
    let server = TestServer::start(&["bob", "dave"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let dave = server.paired_token("dave", "Phone").await;
    let vault_id = create_space(&server, &alice, "Team").await;
    let vault = server.vaults.get_or_open(&vault_id).await.unwrap();
    let changes = vault.service.run(|vault| {
        let actor = Actor::new(ADMIN, ActorKind::Sync);
        let path = |at: &str| VaultPath::parse(at).unwrap();
        let first = vault.sync_push(&path("pay.md"), b"secret\n", None, &actor);
        let hash = RevHash::of(b"secret\n");
        vault.sync_delete(&path("pay.md"), &hash, &actor).unwrap();
        vault
            .sync_push(&path("old.md"), b"moved\n", None, &actor)
            .unwrap();
        vault
            .sync_move(&path("old.md"), &path("new.md"), &actor)
            .unwrap();
        first.map(drop)
    });
    changes.await.unwrap().unwrap();
    let role = json!({ "user": "bob", "role": "viewer" });
    add_member(&server, &alice, &vault_id, role).await;

    let uri = format!("{VAULTS}/{vault_id}/sync/manifest?since=0");
    let unasked = json(server.get(&uri, Some(&bob)).await).await;
    let mut told = unasked.clone();
    told["base_lost"] = true.into();
    let last = unasked["seq"].as_i64().unwrap();
    let other = RevHash::of(b"never here");
    for seq in 1..=last + 1 {
        let asks = format!("{uri}&newest={seq}-{}", other.as_str());
        assert_eq!(
            json(server.get(&asks, Some(&bob)).await).await,
            told,
            "{seq}"
        );
        let stranger = server.get(&asks, Some(&dave)).await;
        assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
    }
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

const PLAN: &str = "plan.md";
const SECRET_NOTE: &str = "# Plan\n\nSecret sums.\n";

// Alice's space, with an editor and a viewer.
struct Team {
    server: TestServer,
    vault_id: String,
    owner: String,
    editor: String,
    viewer: String,
}

async fn team() -> Team {
    let server = TestServer::start(&["bob", "vera", "sam"], idle_worker()).await;
    let owner = server.paired_token(ADMIN, "Laptop").await;
    let vault_id = create_space(&server, &owner, "Team").await;
    for (user, role) in [("bob", "editor"), ("vera", "viewer")] {
        let member = json!({ "user": user, "role": role });
        add_member(&server, &owner, &vault_id, member).await;
    }
    let team = Team {
        editor: server.paired_token("bob", "Phone").await,
        viewer: server.paired_token("vera", "Phone").await,
        server,
        vault_id,
        owner,
    };
    // Long enough ago to be in the space before anything a test deletes.
    for user in ["bob", "vera"] {
        team.joined_at(user, 0);
    }
    team
}

impl Team {
    // Runs `work` on the space's vault thread.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Vault) -> T + Send + 'static,
    ) -> T {
        let vault = self.server.vaults.get_or_open(&self.vault_id).await;
        vault.unwrap().service.run(work).await.unwrap()
    }

    async fn commit(&self) {
        self.server.commit(&self.vault_id).await;
    }

    // Saves `text` to the page at `path`, new or not, and commits it.
    async fn committed(&self, path: &str, text: &str) {
        let (path, text) = (VaultPath::parse(path).unwrap(), text.to_owned());
        self.run(move |vault| {
            let current = vault.read(&path).ok().map(|(_, rev)| rev);
            let actor = Actor::new(ADMIN, ActorKind::Human);
            vault.save(&path, text.as_bytes(), current.as_ref(), &actor)
        })
        .await
        .unwrap();
        self.commit().await;
    }

    async fn delete(&self, path: &str) {
        let path = VaultPath::parse(path).unwrap();
        self.run(move |vault| {
            let rev = vault.read(&path).unwrap().1;
            vault.sync_delete(&path, &rev, &Actor::new("bob", ActorKind::Sync))
        })
        .await
        .unwrap();
    }

    async fn push_as_editor(&self, path: &str, text: &str) {
        assert_eq!(
            push(&self.server, &self.editor, &self.vault_id, path, text).await,
            StatusCode::OK
        );
    }

    // The commits the history route lists for `path` where the file was there, newest first.
    async fn commits(&self, token: &str, path: &str, query: &str) -> Vec<String> {
        let uri = format!("{VAULTS}/{}/history?path={path}{query}", self.vault_id);
        let response = self.server.get(&uri, Some(token)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let page = json(response).await;
        let entries = page["entries"].as_array().unwrap().iter();
        entries
            .filter(|entry| !entry["hash"].is_null())
            .map(|entry| entry["commit"].as_str().unwrap().to_owned())
            .collect()
    }

    // The text of `path` at `commit`, if the server gives it.
    async fn version(&self, token: &str, path: &str, commit: &str) -> Option<String> {
        let space = format!("{VAULTS}/{}", self.vault_id);
        let uri = format!("{space}/history/blob?path={path}&commit={commit}");
        let response = self.server.get(&uri, Some(token)).await;
        match response.status() {
            StatusCode::OK => Some(String::from_utf8(bytes(response).await).unwrap()),
            status => {
                assert_eq!(status, StatusCode::NOT_FOUND);
                None
            }
        }
    }

    // The commits Recent Changes lists for `path`, newest first.
    async fn changes(&self, token: &str, path: &str) -> Vec<String> {
        let uri = format!("{VAULTS}/{}/changes", self.vault_id);
        let changes = json(self.server.get(&uri, Some(token)).await).await;
        let changes = changes.as_array().unwrap().iter();
        changes
            .filter(|change| change["path"] == path)
            .map(|change| change["commit"].as_str().unwrap().to_owned())
            .collect()
    }

    // Asserts both members read only `texts` of `path`, newest first, by any route, and nothing
    // at the commits `old`, where the owner still reads each text.
    async fn assert_members_read(&self, path: &str, texts: &[&str], old: &[(String, &str)]) {
        for token in [&self.editor, &self.viewer] {
            let commits = self.commits(token, path, "").await;
            let mut read = Vec::new();
            for commit in &commits {
                read.push(self.version(token, path, commit).await.unwrap());
            }
            assert_eq!(read, texts, "{path}");
            assert_eq!(self.changes(token, path).await, commits, "{path}");
            for (commit, _) in old {
                // The start of a commit id names it too.
                for id in [commit.as_str(), &commit[..12]] {
                    assert_eq!(self.version(token, path, id).await, None, "{path}");
                }
                let older = self
                    .commits(token, path, &format!("&before={commit}"))
                    .await;
                assert_eq!(older, [""; 0], "{path}");
            }
        }
        let all = self.commits(&self.owner, path, "").await;
        let changes = self.changes(&self.owner, path).await;
        for (commit, text) in old {
            assert!(all.contains(commit), "{path}");
            assert!(changes.contains(commit), "{path}");
            assert_eq!(
                self.version(&self.owner, path, commit).await.as_deref(),
                Some(*text)
            );
        }
    }

    // The owner's newest commit of `path`.
    async fn newest(&self, path: &str) -> String {
        self.commits(&self.owner, path, "").await.remove(0)
    }
}

#[tokio::test]
async fn members_read_nothing_of_a_deleted_file_but_the_owner_reads_it_all() {
    let team = team().await;
    let image = ".attachments/plan.png";
    team.push_as_editor(image, "Secret chart").await;
    team.committed(PLAN, "# Plan\n").await;
    let first = team.newest(PLAN).await;
    team.committed(PLAN, SECRET_NOTE).await;
    let page = [(team.newest(PLAN).await, SECRET_NOTE), (first, "# Plan\n")];
    let file = [(team.newest(image).await, "Secret chart")];

    team.delete(PLAN).await;
    team.delete(image).await;
    team.assert_members_read(PLAN, &[], &page).await;
    team.assert_members_read(image, &[], &file).await;
    team.commit().await;
    team.assert_members_read(PLAN, &[], &page).await;
    team.assert_members_read(image, &[], &file).await;
}

#[tokio::test]
async fn members_read_nothing_of_a_page_another_app_removed_from_the_server() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = team.newest(PLAN).await;
    std::fs::remove_file(team.server.data.vault_root(&team.vault_id).join(PLAN)).unwrap();
    assert_eq!(team.commits(&team.viewer, PLAN, "").await, [""; 0]);
    assert_eq!(team.version(&team.viewer, PLAN, &old).await, None);
    assert_eq!(
        team.version(&team.owner, PLAN, &old).await.as_deref(),
        Some(SECRET_NOTE)
    );
}

// The file at `path` is deleted and made again by the editor; with `commit_deletion`, its
// deletion is committed before it is back.
async fn remake(path: &str, commit_deletion: bool) {
    let team = team().await;
    team.committed(path, SECRET_NOTE).await;
    let old = [(team.newest(path).await, SECRET_NOTE)];
    team.delete(path).await;
    if commit_deletion {
        team.commit().await;
    }
    team.push_as_editor(path, "# Mine\n").await;
    team.assert_members_read(path, &[], &old).await;

    team.commit().await;
    team.assert_members_read(path, &["# Mine\n"], &old).await;
    team.committed(path, "# Mine\n\nMore.\n").await;
    team.assert_members_read(path, &["# Mine\n\nMore.\n", "# Mine\n"], &old)
        .await;
}

#[tokio::test]
async fn a_member_never_reads_a_page_whose_deletion_was_committed_by_making_it_again() {
    remake(PLAN, true).await;
}

#[tokio::test]
async fn a_member_never_reads_a_page_deleted_and_made_again_between_commits() {
    remake(PLAN, false).await;
}

#[tokio::test]
async fn a_member_never_reads_a_deleted_attachment_through_one_of_the_same_name() {
    remake(".attachments/plan.png", false).await;
}

#[tokio::test]
async fn a_member_never_reads_a_page_moved_away_by_making_one_at_its_old_path() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = [(team.newest(PLAN).await, SECRET_NOTE)];
    let response = team
        .server
        .call(
            Method::POST,
            &format!("{VAULTS}/{}/sync/move", team.vault_id),
            Some(&team.owner),
            Some(json!({ "from": PLAN, "to": "moved.md" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    team.assert_members_read(PLAN, &[], &old).await;
    team.push_as_editor(PLAN, "# Mine\n").await;
    team.commit().await;

    team.assert_members_read(PLAN, &["# Mine\n"], &old).await;
    // At its new path the page's history starts with the move.
    team.assert_members_read("moved.md", &[SECRET_NOTE], &[])
        .await;
}

impl Team {
    async fn listed(&self, token: &str, query: &str) -> Vec<Value> {
        let uri = format!("{VAULTS}/{}/changes{query}", self.vault_id);
        let response = self.server.get(&uri, Some(token)).await;
        assert_eq!(response.status(), StatusCode::OK);
        json(response).await.as_array().unwrap().clone()
    }

    async fn binned(&self, path: &str) {
        let path = VaultPath::parse(path).unwrap();
        self.run(move |vault| {
            let rev = vault.read(&path).unwrap().1;
            vault.bin_page(&path, &rev, &Actor::new(ADMIN, ActorKind::Human))
        })
        .await
        .unwrap();
        self.commit().await;
    }

    fn joined_at(&self, user: &str, at: i64) {
        let user = self.server.directory.user(user).unwrap();
        let db = ServerDb::open(&self.server.data.server_db()).unwrap();
        let changed = db.conn().execute(
            "UPDATE members SET added_at = ?1 WHERE user_id = ?2",
            [at, user.id],
        );
        assert_eq!(changed.unwrap(), 1);
    }
}

#[tokio::test]
async fn members_see_that_a_page_was_deleted_and_nothing_else_of_it() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = [(team.newest(PLAN).await, SECRET_NOTE)];
    team.binned(PLAN).await;
    // Only pages' deletions are shown to members.
    let image = ".attachments/plan.png";
    team.push_as_editor(image, "Secret chart").await;
    team.commit().await;
    team.delete(image).await;
    team.commit().await;

    let all = team.listed(&team.owner, "").await;
    let paths: Vec<&Value> = all.iter().map(|change| &change["path"]).collect();
    assert_eq!(paths, [image, image, PLAN, PLAN]);
    let deletion = &all[2];
    let commit = deletion["commit"].as_str().unwrap();
    for token in [&team.editor, &team.viewer] {
        assert_eq!(
            team.listed(token, "?deletions=true").await,
            std::slice::from_ref(deletion)
        );
        // An app that doesn't ask couldn't tell it from a new page.
        assert_eq!(team.listed(token, "").await, [json!(null); 0]);
        assert_eq!(team.version(token, PLAN, commit).await, None);
        let older = format!("?deletions=true&before={commit}");
        assert_eq!(team.listed(token, &older).await, [json!(null); 0]);
    }
    team.assert_members_read(PLAN, &[], &old).await;
}

#[tokio::test]
async fn members_see_a_deletion_beside_the_page_made_in_its_place() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = [(team.newest(PLAN).await, SECRET_NOTE)];
    team.binned(PLAN).await;
    let deletion = team.listed(&team.owner, "").await[0].clone();
    team.push_as_editor(PLAN, "# Mine\n").await;
    team.commit().await;
    let made = team.newest(PLAN).await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["commit"], made.as_str());
    assert_eq!(listed[1], deletion);
    team.assert_members_read(PLAN, &["# Mine\n"], &old).await;
}

#[tokio::test]
async fn a_page_only_moved_is_not_shown_as_deleted_to_members() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let uri = format!("{VAULTS}/{}/sync/move", team.vault_id);
    let body = json!({ "from": PLAN, "to": "moved.md" });
    let moved = team
        .server
        .call(Method::POST, &uri, Some(&team.owner), Some(body))
        .await;
    assert_eq!(moved.status(), StatusCode::OK);
    team.commit().await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    let paths: Vec<&Value> = listed.iter().map(|change| &change["path"]).collect();
    assert_eq!(paths, ["moved.md"]);
}

fn human() -> Actor {
    Actor::new(ADMIN, ActorKind::Human)
}

// Commits and logged deletions are told apart by the second.
async fn next_second() {
    tokio::time::sleep(Duration::from_millis(1100)).await;
}

fn paths(listed: &[Value]) -> Vec<&str> {
    listed
        .iter()
        .map(|change| change["path"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_move_after_a_deletion_at_the_same_path_is_not_shown_as_another() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    team.binned(PLAN).await;
    let deletion = team.listed(&team.owner, "").await[0].clone();
    next_second().await;
    team.committed(PLAN, "# Again\n").await;
    team.run(|vault| {
        let (from, to) = (VaultPath::parse(PLAN), VaultPath::parse("moved.md"));
        vault.sync_move(&from.unwrap(), &to.unwrap(), &human())
    })
    .await
    .unwrap();
    team.commit().await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(paths(&listed), ["moved.md", PLAN]);
    assert_eq!(listed[1], deletion);
}

#[tokio::test]
async fn a_deletion_shows_though_a_move_from_its_path_came_in_the_same_second() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    team.run(|vault| {
        let page = VaultPath::parse(PLAN).unwrap();
        let away = VaultPath::parse("moved.md").unwrap();
        vault.sync_move(&page, &away, &human()).unwrap();
        let rev = vault.save(&page, b"# Again\n", None, &human()).unwrap();
        vault.bin_page(&page, &rev, &human()).unwrap();
    })
    .await;
    next_second().await;
    team.commit().await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(paths(&listed), ["moved.md", PLAN]);
}

#[tokio::test]
async fn new_capitals_in_an_accented_folder_are_not_shown_as_deletions() {
    let team = team().await;
    team.run(|vault| {
        for page in ["école.md", "école/été.md"] {
            let page = VaultPath::parse(page).unwrap();
            vault.save(&page, b"text\n", None, &human()).unwrap();
        }
    })
    .await;
    team.commit().await;
    // As apps up to 0.5.1 rename in case; the folder then follows its page.
    team.delete("école.md").await;
    team.push_as_editor("École.md", "text\n").await;
    team.commit().await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    let listed = paths(&listed);
    assert!(listed.contains(&"École/été.md"), "{listed:?}");
    // The old spelling would be there only as deleted.
    assert!(!listed.contains(&"école/été.md"), "{listed:?}");
}

// More files than a page of Recent Changes holds, each sorted before `PLAN`.
fn many(folder: &str, suffix: &str) -> Vec<VaultPath> {
    let path = |at| VaultPath::parse(&format!("{folder}/{at:02}{suffix}")).unwrap();
    (0..55).map(path).collect()
}

impl Team {
    async fn write_all(&self, paths: Vec<VaultPath>) {
        self.run(move |vault| {
            for path in &paths {
                vault.sync_push(path, b"text\n", None, &human()).unwrap();
            }
        })
        .await;
        self.commit().await;
    }

    async fn delete_all(&self, paths: Vec<VaultPath>) {
        self.run(move |vault| {
            for path in &paths {
                let rev = RevHash::of(b"text\n");
                vault.sync_delete(path, &rev, &human()).unwrap();
            }
        })
        .await;
        self.commit().await;
    }
}

#[tokio::test]
async fn a_deletion_shows_past_a_page_of_attachments_deleted_with_it() {
    let team = team().await;
    let mut files = many(".attachments", ".png");
    files.push(VaultPath::parse(PLAN).unwrap());
    team.write_all(files.clone()).await;
    team.delete_all(files).await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(paths(&listed), [PLAN]);
}

#[tokio::test]
async fn a_page_shows_past_a_page_of_earlier_ones_made_with_it() {
    let team = team().await;
    let remade = many("notes", ".md");
    let mut files = remade.clone();
    files.push(VaultPath::parse(PLAN).unwrap());
    team.write_all(files).await;
    team.delete_all(remade.clone()).await;
    team.write_all(remade).await;

    let newest = team.listed(&team.viewer, "").await;
    assert_eq!(newest.len(), 50);
    let older = format!("?before={}", newest[0]["commit"].as_str().unwrap());
    let listed = team.listed(&team.viewer, &older).await;
    assert_eq!(paths(&listed), [PLAN]);
}

#[tokio::test]
async fn a_member_who_joins_right_after_a_deletion_never_sees_it() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let page = VaultPath::parse(PLAN).unwrap();
    let rev = RevHash::of(SECRET_NOTE.as_bytes());
    team.run(move |vault| vault.sync_delete(&page, &rev, &human()))
        .await
        .unwrap();
    let member = json!({ "user": "sam", "role": "editor" });
    add_member(&team.server, &team.owner, &team.vault_id, member).await;
    let late = team.server.paired_token("sam", "Phone").await;
    team.commit().await;

    let listed = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(paths(&listed), [PLAN]);
    for query in ["", "?deletions=true", "?deletions=true&under=plan.md"] {
        let listed = team.listed(&late, query).await;
        assert_eq!(paths(&listed), [""; 0], "{query}");
    }
}

#[tokio::test]
async fn only_who_was_in_the_space_at_a_deletion_sees_it() {
    let team = team().await;
    let stranger = team.server.paired_token("sam", "Phone").await;
    team.committed(PLAN, SECRET_NOTE).await;
    team.binned(PLAN).await;
    let deletion = team.listed(&team.owner, "").await[0].clone();
    // The deletion is logged at or before its commit.
    let logged = team.run(|vault| vault.departures().unwrap()[PLAN][0].at);
    let logged = logged.await;
    assert!(logged <= deletion["at"].as_i64().unwrap());

    team.joined_at("vera", logged - 1);
    let seen = team.listed(&team.viewer, "?deletions=true").await;
    assert_eq!(seen, [deletion]);
    // Joined with or after the deletion, even if before Git recorded it.
    for at in [logged, logged + 1] {
        team.joined_at("vera", at);
        let seen = team.listed(&team.viewer, "?deletions=true").await;
        assert_eq!(seen, [json!(null); 0]);
    }

    let uri = format!("{VAULTS}/{}/changes?deletions=true", team.vault_id);
    let refused = team.server.get(&uri, Some(&stranger)).await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    let refused = team.server.get(&uri, None).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    let bob = format!("{VAULTS}/{}/members/bob", team.vault_id);
    let removed = team
        .server
        .call(Method::DELETE, &bob, Some(&team.owner), None)
        .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let refused = team.server.get(&uri, Some(&team.editor)).await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    // Back in the space, a former member sees only deletions from then on.
    let member = json!({ "user": "bob", "role": "editor" });
    add_member(&team.server, &team.owner, &team.vault_id, member).await;
    team.joined_at("bob", logged + 1);
    let seen = team.listed(&team.editor, "?deletions=true").await;
    assert_eq!(seen, [json!(null); 0]);
}

#[tokio::test]
async fn a_page_back_from_the_bin_starts_its_history_again_for_members() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = [(team.newest(PLAN).await, SECRET_NOTE)];
    team.run(|vault| {
        let actor = Actor::new(ADMIN, ActorKind::Human);
        let path = VaultPath::parse(PLAN).unwrap();
        let rev = vault.read(&path).unwrap().1;
        vault.bin_page(&path, &rev, &actor).unwrap();
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.restore_binned(batch, &actor).unwrap();
    })
    .await;
    team.assert_members_read(PLAN, &[], &old).await;
    team.commit().await;
    team.assert_members_read(PLAN, &[SECRET_NOTE], &old).await;
}

#[tokio::test]
async fn members_read_every_version_of_a_page_that_was_never_missing() {
    let team = team().await;
    let texts = ["# Three\n", "# Two\n", "# One\n"];
    for text in texts.iter().rev() {
        team.committed(PLAN, text).await;
        // Another page coming and going changes nothing for this one.
        team.committed("other.md", text).await;
        team.delete("other.md").await;
    }
    // Neither does an edit not committed yet.
    team.run(|vault| {
        let path = VaultPath::parse(PLAN).unwrap();
        let rev = vault.read(&path).unwrap().1;
        let actor = Actor::new(ADMIN, ActorKind::Human);
        vault.save(&path, b"# Four\n", Some(&rev), &actor)
    })
    .await
    .unwrap();

    team.assert_members_read(PLAN, &texts, &[]).await;
    let all = team.commits(&team.owner, PLAN, "").await;
    assert_eq!(team.commits(&team.viewer, PLAN, "").await, all);
    let before = format!("&before={}", all[0]);
    assert_eq!(team.commits(&team.viewer, PLAN, &before).await, all[1..]);
}

#[tokio::test]
async fn a_deleted_pages_history_follows_the_spaces_ownership() {
    let mut team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let old = [(team.newest(PLAN).await, SECRET_NOTE)];
    team.delete(PLAN).await;
    team.commit().await;
    team.assert_members_read(PLAN, &[], &old).await;

    let response = team
        .server
        .call(
            Method::POST,
            &format!("{VAULTS}/{}/transfer", team.vault_id),
            Some(&team.owner),
            Some(json!({ "user": "bob" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    std::mem::swap(&mut team.owner, &mut team.editor);
    team.assert_members_read(PLAN, &[], &old).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_members_agent_never_finds_a_deleted_pages_text() {
    let team = team().await;
    team.committed(PLAN, SECRET_NOTE).await;
    let token = team
        .server
        .directory
        .create_agent_token("bob", "claude")
        .unwrap();
    let mut agent = McpClient::connect(&team.server, token.token).await;
    let query = json!({ "query": "sums", "space": "team" });
    let (_, found) = agent.call("kb_search", query.clone()).await;
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");

    team.delete(PLAN).await;
    let (_, found) = agent.call("kb_search", query.clone()).await;
    assert_eq!(found, json!([]));
    let (failed, _) = agent.call("kb_read", json!({ "path": "@team/plan" })).await;
    assert!(failed);
    team.push_as_editor(PLAN, "# Mine\n").await;
    let (_, found) = agent.call("kb_search", query).await;
    assert_eq!(found, json!([]));
    let (failed, read) = agent.call("kb_read", json!({ "path": "@team/plan" })).await;
    assert!(!failed && !read.to_string().contains("Secret"), "{read}");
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
