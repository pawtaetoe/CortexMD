// Invite-only page shares (docs/06 §10, docs/05 §5 Access Control, phase7-plan 7c): the
// owner's routes, and what a guest reaches through a share root, at each level.
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{ADMIN, McpClient, TestServer, bytes, id_line, idle_worker, json, slow_frontmatter};
use cortex_server::db::ServerDb;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use vault_core::{Actor, ActorKind, RevHash, TOKEN_LEN, VaultPath};

const VAULTS: &str = "/api/v1/vaults";
const ACME: &str = "work/clients/acme.md";
const ACME_TEXT: &str = "# Acme\n\nThe plan is ready.\n\nPay: [[work/hr/salary|see pay]]\n\nNotes: [[work/clients/acme/notes]]\n\n![[aaa.png|Logo]]\n";
const SALARY_TEXT: &str = "# Salary Review\n\nSecret numbers.\n\n![[secret.pdf]]\n";
const LOGO: &[u8] = b"\x89PNG logo bytes";
const SECRET: &[u8] = b"%PDF secret bytes";

struct Setup {
    server: TestServer,
    alice: String,
    bob: String,
    vault: String,
}

// Alice's vault with a client page, its sub-pages, a hidden salary page and attachments.
async fn setup() -> Setup {
    let server = TestServer::start(&["bob"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let bob = server.paired_token("bob", "Phone").await;
    let vault = server.admin.vault_id.clone();
    server
        .write(ACME, ACME_TEXT.as_bytes(), ActorKind::Human)
        .await;
    for (path, text) in [
        (
            "work/clients/acme/notes.md",
            "# Notes\n\nBack to [[work/clients/acme]].\n",
        ),
        ("work/clients/acme/deep.md", "# Deep\n"),
        ("work/hr/salary.md", SALARY_TEXT),
        ("work/clients/acme2.md", "# Acme Two\n"),
    ] {
        server.write(path, text.as_bytes(), ActorKind::Human).await;
    }
    for (path, file) in [
        (".attachments/aaa.png", LOGO),
        (".attachments/secret.pdf", SECRET),
    ] {
        let (status, _) = push(&server, &alice, &vault, path, file, None).await;
        assert_eq!(status, StatusCode::OK);
    }
    Setup {
        server,
        alice,
        bob,
        vault,
    }
}

async fn call(
    server: &TestServer,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = server.call(method, uri, Some(token), body).await;
    let status = response.status();
    let body = bytes(response).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn share(s: &Setup, path: &str, body: Value) -> Value {
    let uri = format!("{VAULTS}/{}/shares?path={path}", s.vault);
    let (status, body) = call(&s.server, Method::PUT, &uri, &s.alice, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn page_id(s: &Setup, path: &str) -> String {
    let uri = format!("{VAULTS}/{}/shares?path={path}", s.vault);
    let (_, body) = call(&s.server, Method::GET, &uri, &s.alice, None).await;
    body["pageId"].as_str().unwrap().to_owned()
}

// Shares ACME with bob at `level`; the share root's vault id.
async fn share_acme(s: &Setup, level: &str) -> String {
    share(s, ACME, json!({ "user": "bob", "level": level })).await;
    format!("p-{}", page_id(s, ACME).await)
}

async fn push(
    server: &TestServer,
    token: &str,
    vault_id: &str,
    path: &str,
    bytes_sent: &[u8],
    base: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::put(format!("{VAULTS}/{vault_id}/sync/file?path={path}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("x-content-sha256", RevHash::of(bytes_sent).as_str());
    if let Some(base) = base {
        request = request.header("x-base-hash", base);
    }
    let response = server
        .send(request.body(Body::from(bytes_sent.to_vec())).unwrap())
        .await;
    let status = response.status();
    let body = bytes(response).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

// A file's status, body and hash header.
async fn fetch(
    server: &TestServer,
    token: &str,
    vault_id: &str,
    path: &str,
) -> (StatusCode, Vec<u8>, Option<String>) {
    let uri = format!("{VAULTS}/{vault_id}/sync/file?path={path}");
    let response = server.get(&uri, Some(token)).await;
    let status = response.status();
    let hash = response
        .headers()
        .get("x-content-sha256")
        .map(|value| value.to_str().unwrap().to_owned());
    (status, bytes(response).await, hash)
}

async fn fetch_text(
    server: &TestServer,
    token: &str,
    vault_id: &str,
    path: &str,
) -> (String, String) {
    let (status, body, hash) = fetch(server, token, vault_id, path).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    (String::from_utf8(body).unwrap(), hash.unwrap())
}

async fn manifest_paths(server: &TestServer, token: &str, vault_id: &str) -> Vec<String> {
    let uri = format!("{VAULTS}/{vault_id}/sync/manifest?since=0");
    let (status, body) = call(server, Method::GET, &uri, token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["full"], true);
    let mut paths: Vec<String> = body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort();
    paths
}

fn owner_text(server: &TestServer, path: &str) -> String {
    std::fs::read_to_string(server.data.vault_root(&server.admin.vault_id).join(path)).unwrap()
}

// Runs `work` on alice's vault thread.
async fn on_alice<T: Send + 'static>(
    server: &TestServer,
    work: impl FnOnce(&mut vault_core::Vault) -> T + Send + 'static,
) -> T {
    let vault = server.vaults.get(&server.admin.vault_id).unwrap();
    vault.service.run(work).await.unwrap()
}

fn path(path: &str) -> VaultPath {
    VaultPath::parse(path).unwrap()
}

#[tokio::test]
async fn the_owner_shares_lists_and_ends_shares() {
    let s = setup().await;
    let added = share(&s, ACME, json!({ "user": "bob", "level": "view" })).await;
    assert_eq!(
        added,
        json!({
            "share": { "user": "bob", "name": "bob", "email": "bob@example.com", "level": "view", "guest": false },
            "invite": null,
        }),
    );
    // A new address becomes a guest with an invite.
    let gina = share(
        &s,
        ACME,
        json!({ "email": "gina@example.com", "name": "Gina", "level": "comment" }),
    )
    .await;
    assert_eq!(gina["share"]["guest"], true);
    assert!(gina["invite"]["code"].is_string());
    // The first share gave the page an id, as an owner commit.
    let id = page_id(&s, ACME).await;
    assert!(owner_text(&s.server, ACME).contains(&id_line(&id)));

    let below = format!(
        "{VAULTS}/{}/shares?path=work/clients/acme/notes.md",
        s.vault
    );
    let (status, body) = call(&s.server, Method::GET, &below, &s.alice, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["pageId"], Value::Null);
    assert_eq!(body["direct"], json!([]));
    let inherited = body["inherited"].as_array().unwrap();
    assert_eq!(inherited.len(), 2);
    assert_eq!(
        inherited[0]["via"],
        json!({ "path": ACME, "title": "Acme" })
    );

    let pages = format!("{VAULTS}/{}/shared-pages", s.vault);
    let (_, body) = call(&s.server, Method::GET, &pages, &s.alice, None).await;
    assert_eq!(body, json!([{ "path": ACME, "people": 2, "links": 0 }]));

    let impact = format!(
        "{VAULTS}/{}/shares/impact?path=work/clients/acme/notes.md&to=work/notes.md",
        s.vault
    );
    let (_, body) = call(&s.server, Method::GET, &impact, &s.alice, None).await;
    assert_eq!(body["losing"], json!(["Gina", "bob"]));
    assert_eq!(body["gaining"], json!([]));
    let local = format!("{VAULTS}/{}/shares/impact?path={ACME}&to=local", s.vault);
    let (_, body) = call(&s.server, Method::GET, &local, &s.alice, None).await;
    assert_eq!(body["losing"], json!(["Gina", "bob"]));

    let remove = format!("{VAULTS}/{}/shares?path={ACME}&user=bob", s.vault);
    let response = s
        .server
        .call(Method::DELETE, &remove, Some(&s.alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let root = format!("p-{id}");
    assert_eq!(
        manifest_status(&s, &s.bob, &root).await,
        StatusCode::NOT_FOUND
    );

    let end = format!("{VAULTS}/{}/shares/end?path={ACME}", s.vault);
    let response = s
        .server
        .call(Method::POST, &end, Some(&s.alice), None)
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (_, body) = call(&s.server, Method::GET, &pages, &s.alice, None).await;
    assert_eq!(body, json!([]));
}

async fn manifest_status(s: &Setup, token: &str, vault_id: &str) -> StatusCode {
    let uri = format!("{VAULTS}/{vault_id}/sync/manifest?since=0");
    s.server.get(&uri, Some(token)).await.status()
}

#[tokio::test]
async fn only_the_owner_shares_and_space_pages_go_through_members() {
    let s = setup().await;
    let bobs = format!("{VAULTS}/{}/shares?path={ACME}", s.vault);
    for method in [Method::GET, Method::PUT] {
        let body = (method == Method::PUT).then(|| json!({ "user": "bob", "level": "view" }));
        let (status, body) = call(&s.server, method, &bobs, &s.bob, body).await;
        assert_eq!(
            (status, body["message"].as_str()),
            (StatusCode::NOT_FOUND, Some("vault does not exist"))
        );
    }
    let (status, body) = call(
        &s.server,
        Method::POST,
        "/api/v1/spaces",
        &s.alice,
        Some(json!({ "name": "Team" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let space = body["vaultId"].as_str().unwrap().to_owned();
    let uri = format!("{VAULTS}/{space}/shares?path=a.md");
    let (status, body) = call(
        &s.server,
        Method::PUT,
        &uri,
        &s.alice,
        Some(json!({ "user": "bob", "level": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Pages in a space are shared through the space's members."
    );
}

#[tokio::test]
async fn a_guest_sees_only_the_visible_set_with_links_projected() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    assert_eq!(
        manifest_paths(&s.server, &s.bob, &root).await,
        [
            ".attachments/aaa.png",
            "acme.md",
            "acme/deep.md",
            "acme/notes.md"
        ],
    );
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    assert_eq!(hash, RevHash::of(text.as_bytes()).as_str());
    assert!(text.contains("Notes: [[acme/notes]]"), "{text}");
    assert!(text.contains("![[aaa.png|Logo]]"));
    for hidden in ["salary", "hr", "see pay", "work/"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    let token_at = text.find("Pay: [[?").unwrap() + "Pay: [[?".len();
    assert_eq!(text[token_at..].find("]]"), Some(TOKEN_LEN));
    let (logo, _, _) = fetch(&s.server, &s.bob, &root, ".attachments/aaa.png").await;
    assert_eq!(logo, StatusCode::OK);

    // Hidden and missing answer alike, whatever the route.
    let (missing_status, missing_body, _) = fetch(&s.server, &s.bob, &root, "nothing.md").await;
    assert_eq!(missing_status, StatusCode::NOT_FOUND);
    for hidden in [
        "work/hr/salary.md",
        "work/clients/acme.md",
        "acme2.md",
        ".attachments/secret.pdf",
        ".attachments/none.pdf",
    ] {
        let (status, body, _) = fetch(&s.server, &s.bob, &root, hidden).await;
        assert_eq!((status, &body), (missing_status, &missing_body), "{hidden}");
    }
    let history = format!("{VAULTS}/{root}/history?path=work/hr/salary.md");
    let (status, _) = call(&s.server, Method::GET, &history, &s.bob, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // A stranger, and the bare page id as a vault, get nothing.
    let carol = s.server.paired_token(ADMIN, "Other").await;
    let (status, _) = call(
        &s.server,
        Method::GET,
        &format!("{VAULTS}/p-nothing/sync/manifest?since=0"),
        &carol,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// A member hears whether the log lost the version they name. A guest hears nothing: not of a
// page they can't see, nor of one they can.
#[tokio::test]
async fn a_guest_naming_a_version_learns_nothing_of_the_owners_log() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let all = format!("{VAULTS}/{}/sync/manifest?since=0", s.vault);
    let (_, all) = call(&s.server, Method::GET, &all, &s.alice, None).await;
    let row = |at: &str| {
        let mut entries = all["entries"].as_array().unwrap().iter();
        let entry = entries.find(|entry| entry["path"] == at).unwrap();
        (entry["seq"].clone(), entry["hash"].clone())
    };
    let uri = format!("{VAULTS}/{root}/sync/manifest?since=0");
    let (_, unasked) = call(&s.server, Method::GET, &uri, &s.bob, None).await;
    let other = Value::from(RevHash::of(b"never here").as_str());
    for at in ["work/hr/salary.md", ACME] {
        let (seq, right) = row(at);
        for hash in [&right, &other] {
            let hash = hash.as_str().unwrap();
            let asks = format!("{uri}&newest={seq}-{hash}");
            let (status, body) = call(&s.server, Method::GET, &asks, &s.bob, None).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, unasked, "{at}");
        }
    }
}

#[tokio::test]
async fn levels_gate_edits_and_comments() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    let edited = format!("{text}More.\n");
    let (status, body) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(
        (status, body["message"].as_str()),
        (StatusCode::FORBIDDEN, Some("You can only view this page."))
    );
    let comments = format!("{VAULTS}/{root}/comments?path=acme.md");
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which plan?" });
    let (status, _) = call(
        &s.server,
        Method::POST,
        &comments,
        &s.bob,
        Some(start.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    share(&s, ACME, json!({ "user": "bob", "level": "comment" })).await;
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, thread) = call(&s.server, Method::POST, &comments, &s.bob, Some(start)).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    let first = thread["comments"][0]["id"].clone();
    assert_eq!(
        thread["comments"],
        json!([{ "id": first, "writer": "bob", "text": "Which plan?" }])
    );
    let id = thread["id"].as_str().unwrap();
    let resolve = json!({ "op": "resolve", "thread": id });
    let (status, _) = call(&s.server, Method::POST, &comments, &s.bob, Some(resolve)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // The owner replies on their own vault; bob can't delete that reply.
    let owners = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let reply = json!({ "op": "reply", "thread": id, "text": "Q3." });
    let (status, thread) = call(&s.server, Method::POST, &owners, &s.alice, Some(reply)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(thread["comments"][1]["writer"], ADMIN);
    let second = thread["comments"][1]["id"].clone();
    let delete = |comment: &Value| json!({ "op": "delete", "thread": id, "commentId": comment });
    let (status, body) = call(
        &s.server,
        Method::POST,
        &comments,
        &s.bob,
        Some(delete(&second)),
    )
    .await;
    assert_eq!(
        (status, body["message"].as_str()),
        (
            StatusCode::FORBIDDEN,
            Some("You can only delete your own comments.")
        )
    );
    // Deleted twice, as from two devices, only bob's own comment goes.
    for _ in 0..2 {
        let (status, thread) = call(
            &s.server,
            Method::POST,
            &comments,
            &s.bob,
            Some(delete(&first)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            thread["comments"],
            json!([{ "id": second, "writer": ADMIN, "text": "Q3." }])
        );
    }
    // A quote can't find text only a hidden link holds, and errors name guest paths.
    let probe = json!({ "op": "start", "anchor": "salary", "text": "?" });
    let (status, body) = call(&s.server, Method::POST, &comments, &s.bob, Some(probe)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let message = body["message"].as_str().unwrap();
    assert!(!message.contains("work/"), "{message}");

    share(&s, ACME, json!({ "user": "bob", "level": "edit" })).await;
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    let edited = format!("{text}More.\n");
    let (status, body) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["merged"], false);
    assert!(owner_text(&s.server, ACME).contains("[[work/hr/salary|see pay]]"));
}

// Two devices whose edits only together put a link in code: CONFLICT where a guest would see
// it, a merge where none can.
#[tokio::test]
async fn only_a_page_guests_see_conflicts_for_a_link_in_code() {
    const BASE: &str = "```\na\nb\nc\nd\n```\ne\nf\n[[work/hr/salary]]\n";
    let s = setup().await;
    share_acme(&s, "view").await;
    let cases = [
        ("work/plain.md", StatusCode::OK),
        ("work/clients/acme2.md", StatusCode::OK),
        ("work/clients/acme/code.md", StatusCode::CONFLICT),
    ];
    for (path, expected) in cases {
        let hash = fetch(&s.server, &s.alice, &s.vault, path).await.2;
        let (status, base) = push(
            &s.server,
            &s.alice,
            &s.vault,
            path,
            BASE.as_bytes(),
            hash.as_deref(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{base}");
        let base = base["hash"].as_str().unwrap();
        let first = BASE.replace("c\n", "~~~\nc\n");
        let second = BASE.replace("```\n", "");
        for (text, expected) in [(first, StatusCode::OK), (second, expected)] {
            let sent = text.as_bytes();
            let (status, body) = push(&s.server, &s.alice, &s.vault, path, sent, Some(base)).await;
            assert_eq!(status, expected, "{path}: {body}");
        }
        let merged = owner_text(&s.server, path).contains("a\nb\n~~~\nc\nd\ne\n");
        assert_eq!(merged, expected == StatusCode::OK, "{path}");
    }
}

// Unlike a public link's save, an invited editor's sync push carries the whole file.
#[tokio::test]
async fn an_invited_editors_push_still_changes_comments() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let comments = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which plan?" });
    let (status, _) = call(&s.server, Method::POST, &comments, &s.alice, Some(start)).await;
    assert_eq!(status, StatusCode::OK);
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    let edited = text.replace("Which plan?", "This plan?");
    let sent = edited.as_bytes();
    let (status, body) = push(&s.server, &s.bob, &root, "acme.md", sent, Some(&hash)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["merged"], false);
    assert!(owner_text(&s.server, ACME).contains("This plan?"));
}

#[tokio::test]
async fn a_push_maps_links_back_and_typed_links_stay_projected() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    let edited = format!("{text}New [[acme/new|sub]], [[work/hr/salary]] and [[no such page]].\n");
    let (status, body) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The typed links come back as tokens, so the guest is told to fetch the merge.
    assert_eq!(body["merged"], true);
    let stored = owner_text(&s.server, ACME);
    assert!(stored.contains("Pay: [[work/hr/salary|see pay]]"));
    assert!(
        stored.contains(
            "New [[work/clients/acme/new|sub]], [[work/hr/salary]] and [[no such page]]."
        )
    );
    let (seen, seen_hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    assert_eq!(body["hash"], seen_hash.as_str());
    let line = seen.lines().last().unwrap();
    assert!(line.starts_with("New [[acme/new|sub]], [[?"), "{line}");
    // A typed hidden page and a missing one look the same: same shape, nothing named.
    let tokens: Vec<&str> = line
        .split("[[?")
        .skip(1)
        .map(|rest| &rest[..rest.find("]]").unwrap()])
        .collect();
    assert_eq!(tokens.len(), 2);
    assert!(tokens.iter().all(|token| token.len() == TOKEN_LEN));

    // An edit on an older base merges in projected text.
    let older = format!("{text}Appended by bob.\n");
    let (status, body) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        older.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored = owner_text(&s.server, ACME);
    assert!(
        stored.contains("Appended by bob.") && stored.contains("[[work/clients/acme/new|sub]]"),
        "{stored}"
    );
}

#[tokio::test]
async fn embeds_and_uploads_never_reveal_hidden_files() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    let edited = format!("{text}\n![[secret.pdf]]\n");
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stored = owner_text(&s.server, ACME);
    assert!(
        stored.contains("![[?") && !stored.ends_with("![[secret.pdf]]\n"),
        "{stored}"
    );
    assert!(
        !manifest_paths(&s.server, &s.bob, &root)
            .await
            .contains(&".attachments/secret.pdf".to_owned())
    );

    // Uploading the secret's bytes under its name stores a fresh file, answering as any new one.
    let (status, reply) = push(
        &s.server,
        &s.bob,
        &root,
        ".attachments/secret.pdf",
        SECRET,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, other) = push(
        &s.server,
        &s.bob,
        &root,
        ".attachments/fresh.pdf",
        b"new bytes",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["merged"], other["merged"]);
    assert_eq!(
        std::fs::read(
            s.server
                .data
                .vault_root(&s.vault)
                .join(".attachments/secret.pdf")
        )
        .unwrap(),
        SECRET
    );
    let attachments: Vec<String> =
        std::fs::read_dir(s.server.data.vault_root(&s.vault).join(".attachments"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
    assert_eq!(attachments.len(), 4, "{attachments:?}");
    // The uploader sees their file under the name they gave.
    let (status, body, _) = fetch(&s.server, &s.bob, &root, ".attachments/secret.pdf").await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, SECRET));
}

#[tokio::test]
async fn covers_follow_visible_attachments() {
    let s = setup().await;
    let (status, _) = push(
        &s.server,
        &s.alice,
        &s.vault,
        ".attachments/cover.png",
        b"cover bytes",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    s.server
        .write(
            "work/clients/acme/deep.md",
            b"---\ncover: cover.png\n---\n# Deep\n",
            ActorKind::Human,
        )
        .await;
    let root = share_acme(&s, "edit").await;
    let paths = manifest_paths(&s.server, &s.bob, &root).await;
    assert!(
        paths.contains(&".attachments/cover.png".to_owned()),
        "{paths:?}"
    );
    assert!(!paths.contains(&".attachments/secret.pdf".to_owned()));
    let (deep, hash) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
    assert!(deep.starts_with("---\ncover: cover.png\n"), "{deep}");
    // A cover the guest types for a hidden id is stored as a token and shows nothing.
    let typed = deep.replace("cover: cover.png", "cover: secret.pdf");
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme/deep.md",
        typed.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stored = owner_text(&s.server, "work/clients/acme/deep.md");
    assert!(stored.starts_with("---\ncover: ?"), "{stored}");
    let (status, _, _) = fetch(&s.server, &s.bob, &root, ".attachments/secret.pdf").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The same typed for a missing id reads the same, a token of one length.
    let (shown, hash) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
    let cover_line = |text: &str| text.lines().nth(1).unwrap().to_owned();
    let missing = shown.replacen(&cover_line(&shown), "cover: nothing.pdf", 1);
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme/deep.md",
        missing.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (again, _) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
    assert_eq!(cover_line(&again).len(), cover_line(&shown).len());
    assert!(
        !again.contains("nothing") && !again.contains("secret"),
        "{again}"
    );
}

#[tokio::test]
async fn an_upload_is_seen_only_through_the_root_it_came_through() {
    let s = setup().await;
    let first = share_acme(&s, "edit").await;
    share(
        &s,
        "work/clients/acme2.md",
        json!({ "user": "bob", "level": "edit" }),
    )
    .await;
    let second = format!("p-{}", page_id(&s, "work/clients/acme2.md").await);
    let (status, _) = push(
        &s.server,
        &s.bob,
        &first,
        ".attachments/mine.png",
        b"guest bytes",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let upload = ".attachments/mine.png".to_owned();
    assert!(
        manifest_paths(&s.server, &s.bob, &first)
            .await
            .contains(&upload)
    );
    assert!(
        !manifest_paths(&s.server, &s.bob, &second)
            .await
            .contains(&upload)
    );
    let (status, _, _) = fetch(&s.server, &s.bob, &second, ".attachments/mine.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Embedding it in the other root makes no embed of it there.
    let (text, hash) = fetch_text(&s.server, &s.bob, &second, "acme2.md").await;
    let edited = format!("{text}![[mine.png]]\n");
    let (status, _) = push(
        &s.server,
        &s.bob,
        &second,
        "acme2.md",
        edited.as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stored = owner_text(&s.server, "work/clients/acme2.md");
    assert!(
        stored.contains("![[?") && !stored.contains("mine.png"),
        "{stored}"
    );
}

#[tokio::test]
async fn nested_shares_raise_the_level_below_them() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    share(
        &s,
        "work/clients/acme/deep.md",
        json!({ "user": "bob", "level": "edit" }),
    )
    .await;
    let vaults = json(s.server.get(VAULTS, Some(&s.bob)).await).await;
    let shared: Vec<&Value> = vaults["vaults"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|vault| vault["kind"] == "shared")
        .collect();
    assert_eq!(shared.len(), 1);
    assert_eq!(
        shared[0],
        &json!({
            "vault_id": root, "kind": "shared", "name": "Acme", "slug": "acme", "role": "edit",
            "agent_access": "read_write", "archived": false, "sharer": ADMIN,
        }),
    );
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme/deep.md",
        format!("{text}x\n").as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme/notes.md").await;
    let (status, _) = push(
        &s.server,
        &s.bob,
        &root,
        "acme/notes.md",
        format!("{text}x\n").as_bytes(),
        Some(&hash),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // The nested page's own id is no root of its own.
    let nested = format!("p-{}", page_id(&s, "work/clients/acme/deep.md").await);
    assert_eq!(
        manifest_status(&s, &s.bob, &nested).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn moves_in_and_out_change_what_is_seen() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let actor = Actor::new(ADMIN, ActorKind::Human);
    let moved = actor.clone();
    on_alice(&s.server, move |vault| {
        let from = path("work/clients/acme/notes.md");
        let rev = vault.read(&from).unwrap().1;
        vault
            .move_note(&from, &path("work/notes.md"), &rev, &moved)
            .unwrap();
        let salary = path("work/hr/salary.md");
        let rev = vault.read(&salary).unwrap().1;
        vault
            .move_note(&salary, &path("work/clients/acme/salary.md"), &rev, &moved)
            .unwrap();
    })
    .await;
    let paths = manifest_paths(&s.server, &s.bob, &root).await;
    assert!(!paths.contains(&"acme/notes.md".to_owned()));
    assert!(paths.contains(&"acme/salary.md".to_owned()));
    // The guest can't move the root, delete it, or move a page out of it.
    let move_uri = format!("{VAULTS}/{root}/sync/move");
    for (from, to) in [("acme.md", "acme-x.md"), ("acme/deep.md", "outside.md")] {
        let (status, _) = call(
            &s.server,
            Method::POST,
            &move_uri,
            &s.bob,
            Some(json!({ "from": from, "to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{from} to {to}");
    }
    let (_, _, hash) = fetch(&s.server, &s.bob, &root, "acme.md").await;
    let request = Request::delete(format!("{VAULTS}/{root}/sync/file?path=acme.md"))
        .header(header::AUTHORIZATION, format!("Bearer {}", s.bob))
        .header("x-base-hash", hash.unwrap())
        .body(Body::empty())
        .unwrap();
    assert_eq!(s.server.send(request).await.status(), StatusCode::NOT_FOUND);
    let (status, body) = call(
        &s.server,
        Method::POST,
        &move_uri,
        &s.bob,
        Some(json!({ "from": "acme/deep.md", "to": "acme/deeper.md" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        s.server
            .data
            .vault_root(&s.vault)
            .join("work/clients/acme/deeper.md")
            .is_file()
    );
    // The owner renaming the root keeps the share; its paths follow the new name.
    on_alice(&s.server, move |vault| {
        let from = path(ACME);
        let rev = vault.read(&from).unwrap().1;
        vault
            .move_note(&from, &path("work/clients/acme-co.md"), &rev, &actor)
            .unwrap();
    })
    .await;
    assert!(
        manifest_paths(&s.server, &s.bob, &root)
            .await
            .contains(&"acme-co.md".to_owned())
    );
}

#[tokio::test]
async fn a_guest_move_mends_links_in_pages_the_guest_cannot_see() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let hidden = "work/index.md";
    let visible = "work/clients/acme/notes.md";
    let visible_text = "# Notes\n\nSee [[work/clients/acme/deep]].\n";
    s.server
        .write(
            hidden,
            b"# Index\n\n[[work/clients/acme/deep|Deep]] and [[Work/Clients/Acme/Deep#Plan]]\n",
            ActorKind::Human,
        )
        .await;
    s.server
        .write(visible, visible_text.as_bytes(), ActorKind::Human)
        .await;
    let (status, body) = call(
        &s.server,
        Method::POST,
        &format!("{VAULTS}/{root}/sync/move"),
        &s.bob,
        Some(json!({ "from": "acme/deep.md", "to": "acme/deeper.md" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        owner_text(&s.server, hidden),
        "# Index\n\n[[work/clients/acme/deeper|Deep]] and [[work/clients/acme/deeper#Plan]]\n",
    );
    // A page the guest sees is mended by the guest's own client, as for any sync move.
    assert_eq!(owner_text(&s.server, visible), visible_text);
}

// The owner's sub-page the guest hasn't heard of goes along, as both share one folder.
#[tokio::test]
async fn a_guest_move_only_in_case_takes_every_sub_page_along() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let hidden = "work/index.md";
    let hidden_text = "# Index\n\n[[work/clients/acme/deep]]\n";
    for (at, body) in [
        ("work/clients/acme/deep/known.md", "# Known\n"),
        ("work/clients/acme/deep/new.md", "# New\n"),
        (hidden, hidden_text),
    ] {
        s.server.write(at, body.as_bytes(), ActorKind::Human).await;
    }
    for (from, to) in [
        ("acme/deep.md", "acme/Deep.md"),
        ("acme/deep/known.md", "acme/Deep/known.md"),
    ] {
        let (status, body) = call(
            &s.server,
            Method::POST,
            &format!("{VAULTS}/{root}/sync/move"),
            &s.bob,
            Some(json!({ "from": from, "to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{from}: {body}");
    }
    let paths = manifest_paths(&s.server, &s.bob, &root).await;
    let deep = paths
        .iter()
        .filter(|at| at.to_lowercase().starts_with("acme/deep"));
    let mut deep: Vec<&str> = deep.map(String::as_str).collect();
    deep.sort_unstable();
    assert_eq!(
        deep,
        ["acme/Deep.md", "acme/Deep/known.md", "acme/Deep/new.md"]
    );
    // Links ignore case, so still reach it.
    assert_eq!(owner_text(&s.server, hidden), hidden_text);
}

// Older clients kept a conflict copy with its page's id, which the copy's new name would
// make a second page of.
#[tokio::test]
async fn a_renamed_conflict_copy_never_shares_its_pages_id() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let id = page_id(&s, ACME).await;
    let original = owner_text(&s.server, ACME);
    let copies = [
        // By the guest, by a member, and to a copy's name in other letters.
        (&s.bob, &root, "acme.conflict-d1.md", "acme/a.md"),
        (
            &s.alice,
            &s.vault,
            "work/clients/acme.conflict-d1.md",
            "work/a.md",
        ),
        (
            &s.bob,
            &root,
            "acme/b.conflict-d1.md",
            "acme/c.Conflict-d1.md",
        ),
    ];
    for (who, vault, from, to) in copies {
        let owned = |path: &str| match path.starts_with("work/") {
            true => path.to_owned(),
            false => format!("work/clients/{path}"),
        };
        let kept = original.replace("# Acme", "# Kept");
        s.server
            .write(&owned(from), kept.as_bytes(), ActorKind::Human)
            .await;
        let (status, body) = call(
            &s.server,
            Method::POST,
            &format!("{VAULTS}/{vault}/sync/move"),
            who,
            Some(json!({ "from": from, "to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (seen, hash) = fetch_text(&s.server, who, vault, to).await;
        assert_eq!(body["hash"], hash.as_str());
        assert!(seen.contains("# Kept"), "{seen}");
        let wanted = id.clone();
        let holding = on_alice(&s.server, move |vault| {
            vault.pages_with_id(&wanted).unwrap()
        })
        .await;
        assert_eq!(holding, [path(ACME)], "{to}");
        // The share still opens the page it was made on.
        let (seen, _) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        assert!(seen.contains("# Acme"), "{seen}");
    }
    assert_eq!(owner_text(&s.server, ACME), original);
}

// The next SSE event's data, waiting at most a few seconds.
async fn next_event(body: &mut Body) -> Value {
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
async fn an_open_event_stream_follows_shares_added_and_ended() {
    let s = setup().await;
    let mut body = s
        .server
        .get("/api/v1/events", Some(&s.bob))
        .await
        .into_body();
    let root = share_acme(&s, "view").await;
    s.server
        .write(
            "work/hr/salary.md",
            b"# Salary\n\nMore.\n",
            ActorKind::Human,
        )
        .await;
    s.server
        .write(
            "work/clients/acme/notes.md",
            b"# Notes\n\nNew.\n",
            ActorKind::Human,
        )
        .await;
    // Only the root's visible, root-relative paths come, never the owner's vault or paths.
    loop {
        let event = next_event(&mut body).await;
        assert_eq!(event["type"], "change", "{event}");
        assert_eq!(event["vault_id"], root.as_str(), "{event}");
        let paths: Vec<&str> = event["paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|path| path.as_str().unwrap())
            .collect();
        assert!(
            paths
                .iter()
                .all(|path| *path == "acme.md" || path.starts_with("acme/")),
            "{event}"
        );
        if paths == ["acme/notes.md"] {
            break;
        }
    }
    // Once the share ends, the owner's changes no longer reach the stream.
    let uri = format!("{VAULTS}/{}/shares?path={ACME}&user=bob", s.vault);
    let (status, _) = call(&s.server, Method::DELETE, &uri, &s.alice, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    s.server
        .write(
            "work/clients/acme/notes.md",
            b"# Notes\n\nNewer.\n",
            ActorKind::Human,
        )
        .await;
    let bob = s.server.directory.user("bob").unwrap();
    let bobs = s.server.vaults.get(bob.vault().unwrap()).unwrap();
    bobs.service
        .run(|vault| {
            let actor = Actor::new("bob", ActorKind::Human);
            vault.save(&path("mine.md"), b"Mine\n", None, &actor)
        })
        .await
        .unwrap()
        .unwrap();
    let event = next_event(&mut body).await;
    assert_eq!(event["vault_id"], bob.vault().unwrap(), "{event}");
}

#[tokio::test]
async fn bin_suspends_a_share_and_restore_resumes_it() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    let actor = Actor::new(ADMIN, ActorKind::Human);
    let binning = actor.clone();
    on_alice(&s.server, move |vault| {
        let page = path(ACME);
        let rev = vault.read(&page).unwrap().1;
        vault.bin_page(&page, &rev, &binning).unwrap();
    })
    .await;
    assert_eq!(
        manifest_status(&s, &s.bob, &root).await,
        StatusCode::NOT_FOUND
    );
    let vaults = json(s.server.get(VAULTS, Some(&s.bob)).await).await;
    assert!(
        !vaults["vaults"]
            .as_array()
            .unwrap()
            .iter()
            .any(|vault| vault["vault_id"] == root)
    );
    let shares = s.server.directory.vault_shares(&s.vault).unwrap();
    assert!(!shares[0].active);
    on_alice(&s.server, move |vault| {
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.restore_binned(batch, &actor).unwrap();
    })
    .await;
    assert_eq!(manifest_status(&s, &s.bob, &root).await, StatusCode::OK);
    assert!(s.server.directory.vault_shares(&s.vault).unwrap()[0].active);
}

#[tokio::test]
async fn deleting_forever_ends_a_binned_page_shares_at_once() {
    let s = setup().await;
    share_acme(&s, "view").await;
    let acme = page_id(&s, ACME).await;
    share(
        &s,
        "work/clients/acme2.md",
        json!({ "user": "bob", "level": "view" }),
    )
    .await;
    let live = page_id(&s, "work/clients/acme2.md").await;
    let binning = Actor::new(ADMIN, ActorKind::Human);
    on_alice(&s.server, move |vault| {
        let page = path(ACME);
        let rev = vault.read(&page).unwrap().1;
        vault.bin_page(&page, &rev, &binning).unwrap();
    })
    .await;
    let uri = format!("{VAULTS}/{}/shares/forget", s.vault);
    let body = json!({ "pageIds": [acme, live] });
    // Only the owner may; anyone else is told the vault doesn't exist.
    let (status, _) = call(&s.server, Method::POST, &uri, &s.bob, Some(body.clone())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&s.server, Method::POST, &uri, &s.alice, Some(body)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // The binned page's share is gone at once; a page still in the vault keeps its own.
    let left: Vec<String> = s
        .server
        .directory
        .vault_shares(&s.vault)
        .unwrap()
        .into_iter()
        .map(|share| share.page_id)
        .collect();
    assert_eq!(left, [live]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invitees_agent_sees_the_shared_page_as_they_do() {
    let s = setup().await;
    share_acme(&s, "view").await;
    let plan = "---\nwrite_policy: hybrid\n---\n# Plan\n\nAsk [[work/hr/salary|pay]].\n\n## Steps\n\nOne.\n";
    s.server
        .write(
            "work/clients/acme/plan.md",
            plan.as_bytes(),
            ActorKind::Human,
        )
        .await;
    let token = s
        .server
        .directory
        .create_agent_token("bob", "claude")
        .unwrap();
    let mut agent = McpClient::connect(&s.server, token.token).await;

    // Reads come projected, at `@shared/<slug>/` paths.
    let (failed, read) = agent
        .call("kb_read", json!({ "path": "@shared/acme/acme" }))
        .await;
    assert!(!failed, "{read}");
    assert_eq!(read["path"], "@shared/acme/acme.md");
    let text = read["text"].as_str().unwrap();
    assert!(
        text.contains("Pay: [[?") && !text.contains("salary"),
        "{text}"
    );
    assert!(text.contains("[[acme/notes]]"), "{text}");
    let (_, outline) = agent
        .call("kb_outline", json!({ "path": "@shared/acme/acme" }))
        .await;
    assert_eq!(outline["rev_hash"], read["rev_hash"]);
    let referrers: Vec<&str> = outline["backlinks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| link["path"].as_str().unwrap())
        .collect();
    assert_eq!(referrers, ["@shared/acme/acme/notes.md"]);

    // Search matches only the projected text: a hidden link target or alias is no hit.
    let search = |query: &str| json!({ "query": query, "limit": 20 });
    let (_, hits) = agent.call("kb_search", search("salary")).await;
    assert_eq!(hits, json!([]));
    let (_, hits) = agent.call("kb_search", search("plan is ready")).await;
    assert_eq!(hits[0]["path"], "@shared/acme/acme.md");
    assert!(!hits.to_string().contains("salary"), "{hits}");

    // A hidden page answers as a missing one does.
    for (asked, named) in [
        ("@shared/acme/hr/salary", "hr/salary.md"),
        ("@shared/acme/acme/nope", "acme/nope.md"),
    ] {
        let (failed, body) = agent.call("kb_read", json!({ "path": asked })).await;
        assert!(failed);
        assert_eq!(body["code"], "NOT_FOUND");
        assert_eq!(body["message"], format!("{named} does not exist"));
    }

    // View and Comment are read-only to agents.
    let patch = |rev: &Value| {
        json!({
            "path": "@shared/acme/acme/plan",
            "heading": "Steps",
            "content": "Two, see [[acme/notes]].",
            "mode": "replace",
            "rev_hash": rev,
        })
    };
    let (_, read) = agent
        .call("kb_read", json!({ "path": "@shared/acme/acme/plan" }))
        .await;
    for level in ["view", "comment"] {
        share(&s, ACME, json!({ "user": "bob", "level": level })).await;
        let (failed, body) = agent
            .call("kb_patch_section", patch(&read["rev_hash"]))
            .await;
        assert!(failed && body["code"] == "POLICY_DENIED", "{level}: {body}");
    }

    // At Can comment an agent may add review comments, never edits; at View not even those.
    let review = |rev: &Value| {
        json!({
            "path": "@shared/acme/acme/plan",
            "rev_hash": rev,
            "mode": "comment_only",
            "annotations": [{ "quote": "One.", "comment": "Only one?" }],
        })
    };
    share(&s, ACME, json!({ "user": "bob", "level": "view" })).await;
    let (failed, body) = agent
        .call("kb_review_note", review(&read["rev_hash"]))
        .await;
    assert!(failed && body["code"] == "POLICY_DENIED", "{body}");
    share(&s, ACME, json!({ "user": "bob", "level": "comment" })).await;
    let (failed, body) = agent
        .call("kb_review_note", review(&read["rev_hash"]))
        .await;
    assert!(!failed, "{body}");
    let stored = owner_text(&s.server, "work/clients/acme/plan.md");
    assert!(stored.contains("Only one?"), "{stored}");
    assert!(stored.contains("[[work/hr/salary|pay]]"), "{stored}");
    let (_, read) = agent
        .call("kb_read", json!({ "path": "@shared/acme/acme/plan" }))
        .await;
    assert!(read.get("external").is_none(), "{read}");

    // At Can edit, edits are made on the projected text and keep the owner's hidden links.
    share(&s, ACME, json!({ "user": "bob", "level": "edit" })).await;
    let (failed, body) = agent
        .call("kb_patch_section", patch(&read["rev_hash"]))
        .await;
    assert!(!failed, "{body}");
    let stored = owner_text(&s.server, "work/clients/acme/plan.md");
    assert!(stored.contains("[[work/hr/salary|pay]]"), "{stored}");
    assert!(
        stored.contains("see [[work/clients/acme/notes]]."),
        "{stored}"
    );
    let note =
        json!({ "path": "@shared/acme/acme/fresh", "title": "Fresh", "body": "Up: [[acme]]" });
    let (failed, body) = agent.call("kb_create_note", note).await;
    assert!(!failed, "{body}");
    assert_eq!(body["path"], "@shared/acme/acme/fresh.md");
    let fresh = owner_text(&s.server, "work/clients/acme/fresh.md");
    assert!(fresh.contains("Up: [[work/clients/acme]]"), "{fresh}");
    let outside = json!({ "path": "@shared/acme/elsewhere", "title": "No", "body": "" });
    let (failed, body) = agent.call("kb_create_note", outside).await;
    assert!(failed && body["code"] == "PATH_INVALID", "{body}");

    // At Can edit a sub-page can be renamed, keeping its path; never the shared page itself.
    for (path, denied) in [("acme", true), ("acme/plan", false)] {
        let path = format!("@shared/acme/{path}");
        let (_, read) = agent.call("kb_read", json!({ "path": path })).await;
        let rename =
            json!({ "path": path, "title": "Renamed by Bob", "rev_hash": read["rev_hash"] });
        let (failed, body) = agent.call("kb_rename_note", rename).await;
        assert_eq!(failed, denied, "{body}");
    }
    assert!(!owner_text(&s.server, "work/clients/acme.md").contains("Renamed by Bob"));
    let plan = owner_text(&s.server, "work/clients/acme/plan.md");
    assert!(plan.contains("title: Renamed by Bob\n"), "{plan}");

    // A guest's agent sets tags and the page's own properties, not the keys only members set.
    for (properties, refused) in [
        (json!({ "write_policy": "agent_managed" }), true),
        (json!({ "id": "0123456789ab" }), true),
        (json!({ "tags": ["bob"], "stage": "idea" }), false),
    ] {
        let path = "@shared/acme/acme/plan";
        let (_, read) = agent.call("kb_read", json!({ "path": path })).await;
        let set = json!({ "path": path, "properties": properties, "rev_hash": read["rev_hash"] });
        let (failed, body) = agent.call("kb_set_properties", set).await;
        assert_eq!(failed, refused, "{properties}: {body}");
    }
    let plan = owner_text(&s.server, "work/clients/acme/plan.md");
    assert!(plan.contains("stage: idea\n"), "{plan}");
    assert!(plan.contains("- bob\n"), "{plan}");

    // At Can edit a sub-page can go to the owner's Bin, never the shared page itself. The Bin
    // stays the owner's: not listed, and nothing put back from it.
    let bin = |path: &str, rev: &Value| json!({ "path": path, "rev_hash": rev });
    let (_, read) = agent
        .call("kb_read", json!({ "path": "@shared/acme/acme" }))
        .await;
    let root = bin("@shared/acme/acme", &read["rev_hash"]);
    let (failed, body) = agent.call("kb_bin_note", root).await;
    assert!(failed && body["code"] == "PATH_INVALID", "{body}");
    let (_, read) = agent
        .call("kb_read", json!({ "path": "@shared/acme/acme/plan" }))
        .await;
    let plan = bin("@shared/acme/acme/plan", &read["rev_hash"]);
    share(&s, ACME, json!({ "user": "bob", "level": "comment" })).await;
    let (failed, body) = agent.call("kb_bin_note", plan.clone()).await;
    assert!(failed && body["code"] == "POLICY_DENIED", "{body}");
    share(&s, ACME, json!({ "user": "bob", "level": "edit" })).await;
    let (failed, body) = agent.call("kb_bin_note", plan).await;
    assert!(!failed, "{body}");
    assert_eq!(body, json!({ "binned": ["@shared/acme/acme/plan.md"] }));
    let (_, listed) = agent.call("kb_list_bin", json!({})).await;
    assert_eq!(listed["pages"], json!([]));
    let restore = json!({ "path": "@shared/acme/acme/plan", "bin_id": 1 });
    let (failed, body) = agent.call("kb_restore_note", restore).await;
    assert!(failed && body["code"] == "PATH_INVALID", "{body}");
}

#[tokio::test]
async fn removing_a_person_ends_their_shares() {
    let s = setup().await;
    share_acme(&s, "view").await;
    let response = s
        .server
        .call(
            Method::DELETE,
            "/api/v1/admin/people/bob",
            Some(&s.alice),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        s.server
            .directory
            .vault_shares(&s.vault)
            .unwrap()
            .is_empty()
    );
}

// Bob and carol have each shared a page of their own with alice; bob's vault id and root.
async fn two_share_with_alice(server: &TestServer) -> (String, String) {
    let mut shared = Vec::new();
    for (user, at, text) in [
        ("carol", "recipe.md", "# Recipe\n"),
        ("bob", "trip.md", "# Trip\n"),
    ] {
        let token = server.paired_token(user, "Phone").await;
        let owner = server.directory.user(user).unwrap();
        let vault = owner.vault().unwrap().to_owned();
        let (status, _) = push(server, &token, &vault, at, text.as_bytes(), None).await;
        assert_eq!(status, StatusCode::OK);
        let uri = format!("{VAULTS}/{vault}/shares?path={at}");
        let body = json!({ "user": ADMIN, "level": "view" });
        let (status, body) = call(server, Method::PUT, &uri, &token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let page = &server.directory.vault_shares(&vault).unwrap()[0].page_id;
        shared.push((vault.clone(), format!("p-{page}")));
    }
    shared.pop().unwrap()
}

// The names of the pages shared with `token`'s user, sorted.
async fn shared_names(server: &TestServer, token: &str) -> Vec<String> {
    let (status, body) = call(server, Method::GET, VAULTS, token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut names: Vec<String> = body["vaults"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|vault| vault["kind"] == "shared")
        .map(|vault| vault["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

// Alice still has carol's page, and bob's has ended with his page left on disk.
async fn assert_only_bobs_share_ended(server: &TestServer, alice: &str, vault: &str, root: &str) {
    assert_eq!(shared_names(server, alice).await, ["Recipe"]);
    let events = server.get("/api/v1/events", Some(alice)).await;
    assert_eq!(events.status(), StatusCode::OK);
    let uri = format!("{VAULTS}/{root}/sync/manifest?since=0");
    let (status, _) = call(server, Method::GET, &uri, alice, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(server.directory.vault_shares(vault).unwrap().is_empty());
    let page = server.data.vault_root(vault).join("trip.md");
    assert!(std::fs::read_to_string(page).unwrap().contains("# Trip"));
}

#[tokio::test]
async fn removing_a_person_ends_only_the_shares_they_made() {
    let server = TestServer::start(&["bob", "carol"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let (vault, root) = two_share_with_alice(&server).await;
    assert_eq!(shared_names(&server, &alice).await, ["Recipe", "Trip"]);
    let remove = "/api/v1/admin/people/bob";
    let (status, _) = call(&server, Method::DELETE, remove, &alice, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Ended with the removal, before anyone lists their vaults.
    assert!(server.directory.vault_shares(&vault).unwrap().is_empty());
    assert_only_bobs_share_ended(&server, &alice, &vault, &root).await;
}

// Older servers kept a removed person's shares.
#[tokio::test]
async fn a_share_left_without_its_owner_ends_and_the_others_stay() {
    let server = TestServer::start(&["bob", "carol"], idle_worker()).await;
    let alice = server.paired_token(ADMIN, "Laptop").await;
    let (vault, root) = two_share_with_alice(&server).await;
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    db.conn()
        .execute("DELETE FROM users WHERE name = 'bob'", [])
        .unwrap();
    assert_eq!(server.directory.vault_shares(&vault).unwrap().len(), 1);
    assert_only_bobs_share_ended(&server, &alice, &vault, &root).await;
}

#[tokio::test]
async fn a_comment_operation_sent_again_is_applied_once() {
    let s = setup().await;
    let root = share_acme(&s, "comment").await;
    let comments = format!("{VAULTS}/{root}/comments?path=acme.md");
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which plan?", "opId": "op-1" });
    let (status, first) = call(
        &s.server,
        Method::POST,
        &comments,
        &s.bob,
        Some(start.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, again) = call(&s.server, Method::POST, &comments, &s.bob, Some(start)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, first);
    assert_eq!(
        owner_text(&s.server, ACME).matches("Which plan?").count(),
        1
    );
    // Another id is another operation, and the same id from someone else is theirs.
    let other = json!({ "op": "reply", "thread": first["id"], "text": "Q3.", "opId": "op-1" });
    let owners = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let (status, thread) = call(&s.server, Method::POST, &owners, &s.alice, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    assert_eq!(thread["comments"][1]["text"], "Q3.");
    let long = json!({ "op": "reply", "thread": first["id"], "text": "x", "opId": "x".repeat(65) });
    let (status, _) = call(&s.server, Method::POST, &comments, &s.bob, Some(long)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_comment_operation_sent_after_the_share_ends_is_refused() {
    let s = setup().await;
    let root = share_acme(&s, "comment").await;
    let comments = format!("{VAULTS}/{root}/comments?path=acme.md");
    let start = json!({ "op": "start", "anchor": "plan", "text": "Which plan?", "opId": "op-1" });
    let (status, first) = call(
        &s.server,
        Method::POST,
        &comments,
        &s.bob,
        Some(start.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let remove = format!("{VAULTS}/{}/shares?path={ACME}&user=bob", s.vault);
    let (status, _) = call(&s.server, Method::DELETE, &remove, &s.alice, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, again) = call(&s.server, Method::POST, &comments, &s.bob, Some(start)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{again}");
}

#[tokio::test]
async fn a_guest_comments_on_the_whole_page_with_no_anchor() {
    let s = setup().await;
    let root = share_acme(&s, "comment").await;
    let comments = format!("{VAULTS}/{root}/comments?path=acme/deep.md");
    let start = json!({ "op": "start", "anchor": "", "text": "Moved to Friday?" });
    let (status, thread) = call(&s.server, Method::POST, &comments, &s.bob, Some(start)).await;
    assert_eq!(status, StatusCode::OK, "{thread}");
    assert_eq!(thread["title"], vault_core::PAGE_THREAD_TITLE);
    let stored = owner_text(&s.server, "work/clients/acme/deep.md");
    assert!(stored.contains("> **bob:** Moved to Friday?"), "{stored}");
    assert!(!stored.contains("<mark"), "{stored}");
}

// The paths a changes route lists, sorted, or its status when it refuses.
async fn changed_paths(s: &Setup, token: &str, uri: &str) -> Result<Vec<String>, StatusCode> {
    let (status, body) = call(&s.server, Method::GET, uri, token, None).await;
    if status != StatusCode::OK {
        return Err(status);
    }
    let mut paths: Vec<String> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

#[tokio::test]
async fn recent_changes_keep_to_a_page_and_a_guest_sees_only_the_root() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    // Pending writes are committed on shutdown; the routes open the vault again.
    s.server.vaults.shutdown().await;

    let owner = format!("{VAULTS}/{}/changes", s.vault);
    let all = changed_paths(&s, &s.alice, &owner).await.unwrap();
    assert!(all.contains(&"work/hr/salary.md".to_owned()), "{all:?}");
    let under_acme = format!("{owner}?under={ACME}");
    assert_eq!(
        changed_paths(&s, &s.alice, &under_acme).await.unwrap(),
        [
            "work/clients/acme.md",
            "work/clients/acme/deep.md",
            "work/clients/acme/notes.md"
        ],
    );
    // Only the owner reads their own vault's changes.
    assert_eq!(
        changed_paths(&s, &s.bob, &owner).await,
        Err(StatusCode::NOT_FOUND)
    );

    let guest = format!("{VAULTS}/{root}/changes");
    assert_eq!(
        changed_paths(&s, &s.bob, &guest).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
    assert_eq!(
        changed_paths(&s, &s.bob, &format!("{guest}?under=acme/notes.md"))
            .await
            .unwrap(),
        ["acme/notes.md"],
    );
    // Outside the root answers as missing, a file isn't a page, and a bad cursor is refused.
    for hidden in ["work/hr/salary.md", "acme2.md", "../work/hr/salary.md"] {
        let status = changed_paths(&s, &s.bob, &format!("{guest}?under={hidden}")).await;
        assert!(
            matches!(status, Err(StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST)),
            "{hidden}: {status:?}"
        );
    }
    let file = format!("{guest}?under=.attachments/aaa.png");
    assert_eq!(
        changed_paths(&s, &s.bob, &file).await,
        Err(StatusCode::BAD_REQUEST)
    );
    let cursor = format!("{guest}?before=HEAD~1");
    assert_eq!(
        changed_paths(&s, &s.bob, &cursor).await,
        Err(StatusCode::NOT_FOUND)
    );
}

const MOVED: &str = "work/clients/acme/moved.md";
const BINNED: &str = "work/clients/acme/binned.md";

// Commits two more pages below ACME, then moves one out of it and bins the other.
async fn move_and_bin_pages(s: &Setup) {
    for (page, text) in [(MOVED, "# Moved\n"), (BINNED, "# Binned\n")] {
        s.server
            .write(page, text.as_bytes(), ActorKind::Human)
            .await;
    }
    s.server.vaults.shutdown().await;
    on_alice(&s.server, |vault| {
        let actor = Actor::new(ADMIN, ActorKind::Human);
        let moved = path(MOVED);
        let rev = vault.read(&moved).unwrap().1;
        vault
            .move_note(&moved, &path("work/hr/moved.md"), &rev, &actor)
            .unwrap();
        let binned = path(BINNED);
        let rev = vault.read(&binned).unwrap().1;
        vault.bin_page(&binned, &rev, &actor).unwrap();
    })
    .await;
}

// The commits of note `path` that hold a version of it, newest first, or the refusal.
async fn versions(
    s: &Setup,
    token: &str,
    vault_id: &str,
    path: &str,
) -> Result<Vec<String>, (StatusCode, Value)> {
    let uri = format!("{VAULTS}/{vault_id}/history?path={path}");
    let (status, body) = call(&s.server, Method::GET, &uri, token, None).await;
    if status != StatusCode::OK {
        return Err((status, body));
    }
    let entries = body["entries"].as_array().unwrap();
    Ok(entries
        .iter()
        .filter(|entry| !entry["hash"].is_null())
        .map(|entry| entry["commit"].as_str().unwrap().to_owned())
        .collect())
}

// The status and body of note `path` at `commit`.
async fn version(
    s: &Setup,
    token: &str,
    vault_id: &str,
    path: &str,
    commit: &str,
) -> (StatusCode, String) {
    let uri = format!("{VAULTS}/{vault_id}/history/blob?path={path}&commit={commit}");
    let response = s.server.get(&uri, Some(token)).await;
    let status = response.status();
    (status, String::from_utf8(bytes(response).await).unwrap())
}

#[tokio::test]
async fn a_guest_reads_the_history_of_only_the_pages_in_the_share() {
    let s = setup().await;
    move_and_bin_pages(&s).await;
    let root = share_acme(&s, "view").await;

    let kept = versions(&s, &s.bob, &root, "acme/deep.md").await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        version(&s, &s.bob, &root, "acme/deep.md", &kept[0]).await,
        (StatusCode::OK, "# Deep\n".to_owned()),
    );

    let missing = versions(&s, &s.bob, &root, "acme/never.md").await;
    assert!(matches!(missing, Err((StatusCode::NOT_FOUND, _))));
    let missing_version = version(&s, &s.bob, &root, "acme/never.md", &kept[0]).await;
    assert_eq!(missing_version.0, StatusCode::NOT_FOUND);
    for (owned, seen, text) in [
        (MOVED, "acme/moved.md", "# Moved\n"),
        (BINNED, "acme/binned.md", "# Binned\n"),
    ] {
        // The owner still reads every version of their own.
        let commits = versions(&s, &s.alice, &s.vault, owned).await.unwrap();
        assert_eq!(commits.len(), 1, "{owned}");
        assert_eq!(
            version(&s, &s.alice, &s.vault, owned, &commits[0]).await,
            (StatusCode::OK, text.to_owned()),
        );
        // To the guest it answers as a page that never was.
        assert_eq!(versions(&s, &s.bob, &root, seen).await, missing, "{seen}");
        assert_eq!(
            version(&s, &s.bob, &root, seen, &commits[0]).await,
            missing_version,
            "{seen}"
        );
    }
}

#[tokio::test]
async fn a_guests_recent_changes_list_only_the_pages_in_the_share() {
    let s = setup().await;
    move_and_bin_pages(&s).await;
    let root = share_acme(&s, "view").await;

    let guest = format!("{VAULTS}/{root}/changes");
    assert_eq!(
        changed_paths(&s, &s.bob, &guest).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
    let under_root = format!("{guest}?under=acme.md");
    assert_eq!(
        changed_paths(&s, &s.bob, &under_root).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
    for page in ["acme/moved.md", "acme/binned.md", "acme/never.md"] {
        assert_eq!(
            changed_paths(&s, &s.bob, &format!("{guest}?under={page}")).await,
            Err(StatusCode::NOT_FOUND),
            "{page}"
        );
    }
    // The owner still sees what became of them.
    let owner = format!("{VAULTS}/{}/changes?under={ACME}", s.vault);
    let all = changed_paths(&s, &s.alice, &owner).await.unwrap();
    for page in [MOVED, BINNED] {
        assert!(all.contains(&page.to_owned()), "{page} in {all:?}");
    }
}

const BONUS: &str = "work/clients/acme/bonus.md";
const SECRET_NOTE: &str = "# Bonus\n\nSecret sums.\n";

// Commits alice's vault as it is now, as the Git worker would.
async fn commit(s: &Setup) {
    s.server.commit(&s.vault).await;
}

async fn bin(s: &Setup, page: &'static str) {
    on_alice(&s.server, move |vault| {
        let actor = Actor::new(ADMIN, ActorKind::Human);
        let rev = vault.read(&path(page)).unwrap().1;
        vault.bin_page(&path(page), &rev, &actor).unwrap();
    })
    .await;
}

async fn move_as_bob(s: &Setup, root: &str, from: &str, to: &str) {
    let uri = format!("{VAULTS}/{root}/sync/move");
    let body = json!({ "from": from, "to": to });
    let (status, body) = call(&s.server, Method::POST, &uri, &s.bob, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

// Asserts bob reads only `texts`, newest first, in the history of note `seen` at `owned`, in
// recent changes too, while alice still reads `hidden` at every commit in `old`.
async fn assert_history(
    s: &Setup,
    root: &str,
    (seen, owned): (&str, &str),
    texts: &[&str],
    (old, hidden): (&[String], &str),
) {
    let commits = versions(s, &s.bob, root, seen).await.unwrap();
    let mut read = Vec::new();
    for commit in &commits {
        read.push(version(s, &s.bob, root, seen, commit).await);
    }
    let expected: Vec<_> = texts
        .iter()
        .map(|text| (StatusCode::OK, (*text).to_owned()))
        .collect();
    assert_eq!(read, expected, "{seen}");
    let changes = format!("{VAULTS}/{root}/changes?under={seen}");
    let (_, changes) = call(&s.server, Method::GET, &changes, &s.bob, None).await;
    let listed: Vec<&str> = changes
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["commit"].as_str().unwrap())
        .collect();
    assert_eq!(listed, commits, "{seen}");
    for commit in old {
        let (status, _) = version(s, &s.bob, root, seen, commit).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{seen} at {commit}");
        // The start of a commit id names it too.
        let (status, _) = version(s, &s.bob, root, seen, &commit[..12]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{seen} at {commit}");
        assert_eq!(
            version(s, &s.alice, &s.vault, owned, commit).await,
            (StatusCode::OK, hidden.to_owned()),
        );
    }
}

// Alice's page is deleted and made again by bob twice, its text committed each time; with
// `commit_deletions`, so is each deletion before the page is back.
async fn remake_twice(commit_deletions: bool) {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let page = ("acme/bonus.md", BONUS);
    let mut old = Vec::new();
    for round in ["# First\n", "# Second\n"] {
        s.server
            .write(BONUS, SECRET_NOTE.as_bytes(), ActorKind::Human)
            .await;
        commit(&s).await;
        let newest = versions(&s, &s.alice, &s.vault, BONUS).await.unwrap();
        old.push(newest[0].clone());
        bin(&s, BONUS).await;
        if commit_deletions {
            commit(&s).await;
        }
        let (status, _) = push(&s.server, &s.bob, &root, page.0, round.as_bytes(), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_history(&s, &root, page, &[], (&old, SECRET_NOTE)).await;

        commit(&s).await;
        assert_history(&s, &root, page, &[round], (&old, SECRET_NOTE)).await;
        bin(&s, BONUS).await;
    }
}

#[tokio::test]
async fn a_guest_never_reads_a_page_whose_deletion_was_committed_by_making_it_again() {
    remake_twice(true).await;
}

#[tokio::test]
async fn a_guest_never_reads_a_page_deleted_and_made_again_between_commits() {
    remake_twice(false).await;
}

#[tokio::test]
async fn a_guest_never_reads_a_deleted_page_by_moving_one_to_its_path() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    s.server
        .write(BONUS, SECRET_NOTE.as_bytes(), ActorKind::Human)
        .await;
    commit(&s).await;
    let old = versions(&s, &s.alice, &s.vault, BONUS).await.unwrap();
    bin(&s, BONUS).await;

    // A name differing only in capitals is another page's, until it moves onto the old one.
    let (status, _) = push(&s.server, &s.bob, &root, "acme/Bonus.md", b"# Mine\n", None).await;
    assert_eq!(status, StatusCode::OK);
    let capitals = ("acme/Bonus.md", "work/clients/acme/Bonus.md");
    assert_history(&s, &root, capitals, &[], (&[], "")).await;
    move_as_bob(&s, &root, "acme/Bonus.md", "acme/between.md").await;
    move_as_bob(&s, &root, "acme/between.md", "acme/bonus.md").await;

    let page = ("acme/bonus.md", BONUS);
    assert_history(&s, &root, page, &[], (&old, SECRET_NOTE)).await;
    commit(&s).await;
    assert_history(&s, &root, page, &["# Mine\n"], (&old, SECRET_NOTE)).await;
}

#[tokio::test]
async fn a_guest_never_reads_a_page_moved_out_by_making_one_at_its_old_path() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    s.server
        .write(BONUS, SECRET_NOTE.as_bytes(), ActorKind::Human)
        .await;
    commit(&s).await;
    let old = versions(&s, &s.alice, &s.vault, BONUS).await.unwrap();
    on_alice(&s.server, |vault| {
        let actor = Actor::new(ADMIN, ActorKind::Human);
        let rev = vault.read(&path(BONUS)).unwrap().1;
        vault
            .move_note(&path(BONUS), &path("work/hr/bonus.md"), &rev, &actor)
            .unwrap();
    })
    .await;

    let (status, _) = push(&s.server, &s.bob, &root, "acme/bonus.md", b"# Mine\n", None).await;
    assert_eq!(status, StatusCode::OK);

    let page = ("acme/bonus.md", BONUS);
    assert_history(&s, &root, page, &[], (&old, SECRET_NOTE)).await;
    commit(&s).await;
    assert_history(&s, &root, page, &["# Mine\n"], (&old, SECRET_NOTE)).await;
}

#[tokio::test]
async fn a_guest_pages_through_every_version_of_a_page_that_was_never_missing() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    // One more than a history page holds.
    for n in 0..51 {
        let text = format!("# Version {n}\n");
        s.server
            .write(BONUS, text.as_bytes(), ActorKind::Human)
            .await;
        commit(&s).await;
    }

    let uri = format!("{VAULTS}/{root}/history?path=acme/bonus.md");
    let (_, first) = call(&s.server, Method::GET, &uri, &s.bob, None).await;
    assert_eq!(first["entries"].as_array().unwrap().len(), 50);
    let cursor = first["next_before"].as_str().unwrap();
    assert_eq!(first["entries"][49]["commit"], cursor);
    let next = format!("{uri}&before={cursor}");
    let (_, last) = call(&s.server, Method::GET, &next, &s.bob, None).await;
    let entries = last["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0]["hash"],
        RevHash::of(b"# Version 0\n").as_str(),
        "{last}"
    );
    assert_eq!(last["next_before"], Value::Null);
    let unknown = format!("{uri}&before=abcdef123456");
    let (_, none) = call(&s.server, Method::GET, &unknown, &s.bob, None).await;
    assert_eq!(none["entries"], json!([]));
}

#[tokio::test]
async fn a_page_back_from_the_bin_starts_its_history_again_for_a_guest() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    move_and_bin_pages(&s).await;
    let binned = versions(&s, &s.bob, &root, "acme/binned.md").await;
    assert!(matches!(binned, Err((StatusCode::NOT_FOUND, _))));

    on_alice(&s.server, |vault| {
        let actor = Actor::new(ADMIN, ActorKind::Human);
        let batch = vault.bin_entries().unwrap()[0].batch;
        vault.restore_binned(batch, &actor).unwrap();
    })
    .await;
    let old = versions(&s, &s.alice, &s.vault, BINNED).await.unwrap();
    let page = ("acme/binned.md", BINNED);
    assert_history(&s, &root, page, &[], (&old, "# Binned\n")).await;
    commit(&s).await;
    assert_history(&s, &root, page, &["# Binned\n"], (&old, "# Binned\n")).await;
}

// Commits `commits` new commits of `files` scans each below the acme root, as in history
// a vault brought along: none of them is a note a guest can see.
async fn commit_scans(s: &Setup, commits: usize, files: usize) {
    s.server.vaults.shutdown().await;
    let vault = s.server.vaults.get(&s.vault).unwrap();
    let git = Arc::clone(&s.server.git);
    vault
        .service
        .run(move |vault| {
            vault.with_write_lock(|root| {
                for commit in 0..commits {
                    let folder = format!("work/clients/acme/scans/{commit}");
                    std::fs::create_dir_all(root.join(&folder)).unwrap();
                    let scans: Vec<String> =
                        (0..files).map(|n| format!("{folder}/{n}.png")).collect();
                    for scan in &scans {
                        std::fs::write(root.join(scan), b"scan").unwrap();
                    }
                    git.add(root, &scans).unwrap();
                    let committed = git.commit(root, "Alice <alice@example.com>", "Scans");
                    assert!(committed.unwrap());
                }
            })
        })
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_guest_sees_older_changes_past_a_page_of_hidden_ones() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    // The setup's notes are one commit. A newer one, as in history a vault brought along,
    // holds more files below the root than a page, none of them a note the guest can see.
    commit_scans(&s, 1, 60).await;

    let owner = format!("{VAULTS}/{}/changes?under={ACME}", s.vault);
    let newest = changed_paths(&s, &s.alice, &owner).await.unwrap();
    assert_eq!(newest.len(), 50, "{newest:?}");
    assert!(
        newest.iter().all(|path| path.ends_with(".png")),
        "{newest:?}"
    );
    let guest = format!("{VAULTS}/{root}/changes");
    assert_eq!(
        changed_paths(&s, &s.bob, &guest).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
}

#[tokio::test]
async fn a_guest_sees_older_changes_past_nine_pages_of_hidden_ones() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    // A page is 50 changes, so each commit of 50 scans is one hidden page.
    commit_scans(&s, 9, 50).await;

    let guest = format!("{VAULTS}/{root}/changes");
    assert_eq!(
        changed_paths(&s, &s.bob, &guest).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
}

#[tokio::test]
async fn a_guest_gets_an_empty_page_past_ten_pages_of_hidden_ones() {
    let s = setup().await;
    let root = share_acme(&s, "view").await;
    commit_scans(&s, 10, 50).await;

    // One read takes 10 pages, all hidden here. The answer is a bare empty list with no
    // cursor, so a client takes it as the end and never reaches the notes below.
    let guest = format!("{VAULTS}/{root}/changes");
    let (status, body) = call(&s.server, Method::GET, &guest, &s.bob, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));
}

#[tokio::test]
async fn a_guest_asking_for_deletions_gets_none() {
    let s = setup().await;
    s.server
        .write(BONUS, SECRET_NOTE.as_bytes(), ActorKind::Human)
        .await;
    commit(&s).await;
    let subtree = share_acme(&s, "edit").await;
    // A page with no sub-pages, shared on its own.
    share(&s, BONUS, json!({ "user": "bob", "level": "view" })).await;
    let page = format!("p-{}", page_id(&s, BONUS).await);
    bin(&s, BONUS).await;
    commit(&s).await;

    let owner = format!("{VAULTS}/{}/changes?under={BONUS}", s.vault);
    let (_, all) = call(&s.server, Method::GET, &owner, &s.alice, None).await;
    assert_eq!(all.as_array().unwrap().len(), 2, "{all}");
    let guest = format!("{VAULTS}/{subtree}/changes?deletions=true");
    assert_eq!(
        changed_paths(&s, &s.bob, &guest).await.unwrap(),
        ["acme.md", "acme/deep.md", "acme/notes.md"],
    );
    for uri in [
        format!("{guest}&under=acme/bonus.md"),
        format!("{VAULTS}/{page}/changes?deletions=true"),
        format!("{VAULTS}/{}/changes?deletions=true", s.vault),
    ] {
        let refused = changed_paths(&s, &s.bob, &uri).await;
        assert_eq!(refused, Err(StatusCode::NOT_FOUND), "{uri}");
    }
}

#[tokio::test]
async fn a_push_appending_text_keeps_a_first_comment_made_meanwhile() {
    let s = setup().await;
    let base = owner_text(&s.server, ACME);
    let hash = RevHash::of(base.as_bytes()).as_str().to_owned();
    let comments = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let start = json!({ "op": "start", "anchor": "", "text": "Which plan?" });
    let (status, _) = call(&s.server, Method::POST, &comments, &s.alice, Some(start)).await;
    assert_eq!(status, StatusCode::OK);
    let pushed = format!("{base}\nAppended.\n");
    for _ in 0..2 {
        let (status, body) = push(
            &s.server,
            &s.alice,
            &s.vault,
            ACME,
            pushed.as_bytes(),
            Some(&hash),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["merged"], true);
        let now = owner_text(&s.server, ACME);
        assert_eq!(vault_core::note_text(&now), pushed);
        let review = vault_core::Envelope::split(&now).review.unwrap();
        assert_eq!(vault_core::review_threads(review).len(), 1);
    }
}

#[tokio::test]
async fn a_hidden_link_an_invitee_cuts_and_pastes_stays_the_owners() {
    let s = setup().await;
    let vault_id = share_acme(&s, "edit").await;
    let (text, _) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let line = text.lines().find(|line| line.contains("[[?")).unwrap();
    let raw = owner_text(&s.server, ACME);
    let mut base = RevHash::of(text.as_bytes()).as_str().to_owned();
    for sent in [text.replace(line, "Gone."), text.clone()] {
        let (status, body) = push(
            &s.server,
            &s.bob,
            &vault_id,
            "acme.md",
            sent.as_bytes(),
            Some(&base),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        base = body["hash"].as_str().unwrap().to_owned();
    }
    assert_eq!(owner_text(&s.server, ACME), raw);
}

// An invited editor saves the whole file, comments and all, so they can take one apart.
#[tokio::test]
async fn an_invitee_never_opens_a_file_or_page_from_a_comment() {
    let s = setup().await;
    let uri = format!("{VAULTS}/{}/comments?path={ACME}", s.vault);
    let words = "See ![[secret.pdf]] and [[work/hr/bonus|see ` it]]";
    let start = json!({ "op": "start", "anchor": "", "text": words });
    let (status, _) = call(&s.server, Method::POST, &uri, &s.alice, Some(start)).await;
    assert_eq!(status, StatusCode::OK);
    let vault_id = share_acme(&s, "edit").await;
    let (text, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let line = text.lines().find(|line| line.contains("![[?")).unwrap();
    let tokens = &line[line.find("![[?").unwrap()..];
    let (embed, link) = tokens.split_once(" and ").unwrap();
    let apart = |words: &str| {
        text.replace("<!-- cortex-review:start -->", "")
            .replace("<!-- cortex-review:end -->", "")
            .replace(line, words)
    };
    let stored = owner_text(&s.server, ACME);
    let push = |sent: String| {
        let (s, vault_id, base) = (&s, &vault_id, &base);
        async move {
            let sent = sent.as_bytes();
            push(&s.server, &s.bob, vault_id, "acme.md", sent, Some(base)).await
        }
    };
    // Alone on its line the embed would open its file, so it can't be put back there.
    let (status, body) = push(apart(&format!("{embed}\n\n{link} {link}"))).await;
    assert_link_kept(status, &body);
    assert_eq!(owner_text(&s.server, ACME), stored);
    let sent = apart(&format!("{link} {link}"));
    let (status, body) = push(sent.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (seen, _) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    assert_eq!(seen, sent);
    let (status, _, _) = fetch(&s.server, &s.bob, &vault_id, ".attachments/secret.pdf").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let stored = owner_text(&s.server, ACME);
    assert_eq!(stored.matches("[[work/hr/bonus|").count(), 2, "{stored}");
}

// A save refused as it would lose one of the owner's hidden links.
fn assert_link_kept(status: StatusCode, answer: &Value) {
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(answer["code"], "PATH_INVALID", "{answer}");
    let reason = "a link to a page its owner hasn't shared would stop being a link there";
    assert!(
        answer["message"].as_str().unwrap().ends_with(reason),
        "{answer}"
    );
}

#[tokio::test]
async fn an_invitee_never_puts_a_hidden_link_where_an_edit_spells_it_out() {
    let s = setup().await;
    let vault_id = share_acme(&s, "edit").await;
    let (text, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let stored = owner_text(&s.server, ACME);
    let sent = text.replace("Pay: ", "https://example.com/");
    let sent = sent.as_bytes();
    let (status, body) = push(&s.server, &s.bob, &vault_id, "acme.md", sent, Some(&base)).await;
    assert_link_kept(status, &body);
    assert_eq!(owner_text(&s.server, ACME), stored);
    // A new page, and the copy a conflict leaves, show the owner's folders in the same way.
    let sent = b"https://example.com/[[acme/notes]]\n";
    for path in ["acme/fresh.md", "acme/notes.conflict-d1.md"] {
        let (status, body) = push(&s.server, &s.bob, &vault_id, path, sent, None).await;
        assert_link_kept(status, &body);
    }
}

// A fence opened before the end marker takes the link below in once the block goes last.
fn fence_across_block(text: &str, line: &str) -> String {
    const END: &str = "<!-- cortex-review:end -->";
    let text = text.replace(line, "");
    text.replace(END, &format!("~~~\n{END}\n~~~\n{line}"))
}

#[tokio::test]
async fn a_moved_comment_block_never_shows_a_hidden_link() {
    let s = setup().await;
    let vault_id = share_acme(&s, "edit").await;
    let uri = format!("{VAULTS}/{vault_id}/comments?path=acme.md");
    let comment = async |text: &str| {
        let start = json!({ "op": "start", "anchor": "", "text": text });
        let (status, body) = call(&s.server, Method::POST, &uri, &s.bob, Some(start)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };
    comment("Hm").await;
    let (text, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let line = text.lines().find(|line| line.contains("[[?")).unwrap();
    let sent = fence_across_block(&text, &format!("{line}\n"));
    let sent = sent.as_bytes();
    let (status, body) = push(&s.server, &s.bob, &vault_id, "acme.md", sent, Some(&base)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    comment("Well").await;
    let (seen, _) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    assert!(seen.contains(line) && !seen.contains("salary"), "{seen}");
}

#[tokio::test]
async fn a_guest_never_leaves_a_hidden_link_one_edit_from_an_address() {
    let s = setup().await;
    let definition = "Intro.\n\n[ref]: https://x.y/[[work/hr/salary]]\n";
    let text = format!("---\nwrite_policy: agent_managed\n---\n# Plan\n\n{definition}");
    const PLAN: &str = "work/clients/acme/plan.md";
    s.server
        .write(PLAN, text.as_bytes(), ActorKind::Human)
        .await;
    let vault_id = share_acme(&s, "edit").await;
    let agent_token = s
        .server
        .directory
        .create_agent_token("bob", "claude")
        .unwrap();
    let mut agent = McpClient::connect(&s.server, agent_token.token).await;
    let (seen, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme/plan.md").await;
    let at = seen.find("[[?").unwrap();
    let token = &seen[at..at + seen[at..].find("]]").unwrap() + 2];
    let (top, _) = seen.split_once("Intro.").unwrap();
    for planted in [
        // No definition any more but text, joined to an address.
        format!("Intro.\n[ref]: https://x.y/{token}\n"),
        format!("Links: https:\n//a.b/{token}\n"),
        format!("Pay: https&#58;//a.b/ {token}\n"),
    ] {
        let sent = format!("{top}{planted}");
        let sent = sent.as_bytes();
        let path = "acme/plan.md";
        let (status, body) = push(&s.server, &s.bob, &vault_id, path, sent, Some(&base)).await;
        assert_link_kept(status, &body);
        let patch = json!({
            "path": "@shared/acme/acme/plan",
            "heading": "Plan",
            "content": planted,
            "mode": "replace",
            "rev_hash": base,
        });
        let (failed, body) = agent.call("kb_patch_section", patch).await;
        assert!(failed && body["code"] == "PATH_INVALID", "{body}");
        assert_eq!(owner_text(&s.server, PLAN), text);
    }
}

#[tokio::test]
async fn an_invitee_adds_little_to_a_page_too_large_to_save() {
    let s = setup().await;
    let vault_id = share_acme(&s, "edit").await;
    let save = |text: String, base: String| {
        let (s, vault_id) = (&s, &vault_id);
        async move {
            let sent = text.as_bytes();
            push(&s.server, &s.bob, vault_id, "acme.md", sent, Some(&base)).await
        }
    };
    let (text, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let stored = owner_text(&s.server, ACME);
    // By its length, then by its lines.
    for more in ["More. ".repeat(400_000), "a\n".repeat(140_000)] {
        let (status, body) = save(format!("{text}\n{more}"), base.clone()).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
        assert_eq!(body["code"], "TOO_LARGE", "{body}");
        assert_eq!(owner_text(&s.server, ACME), stored);
    }
    // The owner may, and the page can then still be edited.
    let large = stored + "\n" + &"More. ".repeat(400_000) + "\n";
    let (_, owner_base, _) = fetch(&s.server, &s.alice, &s.vault, ACME).await;
    let owner_base = RevHash::of(&owner_base);
    let base = Some(owner_base.as_str());
    let (status, body) = push(&s.server, &s.alice, &s.vault, ACME, large.as_bytes(), base).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (text, base) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    let (status, _) = save(text.clone() + &"More. ".repeat(1_000), base.clone()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let (status, body) = save(text + "Some more.\n", base).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(owner_text(&s.server, ACME).ends_with("Some more.\n"));
}

#[tokio::test]
async fn a_guests_comment_never_spells_out_a_link_it_names() {
    let s = setup().await;
    let vault_id = share_acme(&s, "comment").await;
    let uri = format!("{VAULTS}/{vault_id}/comments?path=acme.md");
    for text in ["See [[acme/notes]].", "Hm https://a.b/[[acme/notes]]"] {
        let start = json!({ "op": "start", "anchor": "", "text": text });
        let (status, body) = call(&s.server, Method::POST, &uri, &s.bob, Some(start)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (seen, _) = fetch_text(&s.server, &s.bob, &vault_id, "acme.md").await;
    assert!(!seen.contains("work/"), "{seen}");
}

#[tokio::test]
async fn an_invitees_agent_never_puts_a_hidden_link_where_an_edit_spells_it_out() {
    let s = setup().await;
    share_acme(&s, "edit").await;
    const PLAN: &str = "work/clients/acme/plan.md";
    let plan = "---\nwrite_policy: hybrid\n---\n# Plan\n\nAsk [[work/hr/salary|pay]].\n";
    s.server
        .write(PLAN, plan.as_bytes(), ActorKind::Human)
        .await;
    let directory = &s.server.directory;
    let token = directory.create_agent_token("bob", "claude").unwrap();
    let mut agent = McpClient::connect(&s.server, token.token).await;
    let page = json!({ "path": "@shared/acme/acme/plan" });
    let (_, read) = agent.call("kb_read", page).await;
    let text = read["text"].as_str().unwrap();
    let at = text.find("[[?").unwrap();
    let token = &text[at..at + text[at..].find("]]").unwrap() + 2];
    let patch = |content: String| {
        json!({
            "path": "@shared/acme/acme/plan",
            "heading": "Plan",
            "content": content,
            "mode": "replace",
            "rev_hash": read["rev_hash"],
        })
    };
    let stored = owner_text(&s.server, PLAN);
    let broken = patch(format!("https://example.com/{token}"));
    let (failed, body) = agent.call("kb_patch_section", broken).await;
    assert!(failed && body["code"] == "PATH_INVALID", "{body}");
    assert!(!body.to_string().contains("salary"), "{body}");
    let body_text = "https://example.com/[[acme/notes]]";
    let note = json!({ "path": "@shared/acme/acme/fresh", "title": "Fresh", "body": body_text });
    let (failed, body) = agent.call("kb_create_note", note).await;
    assert!(failed && body["code"] == "PATH_INVALID", "{body}");
    assert!(!body.to_string().contains("work/"), "{body}");
    assert_eq!(owner_text(&s.server, PLAN), stored);
    let (failed, body) = agent
        .call("kb_patch_section", patch(format!("Now {token}.")))
        .await;
    assert!(!failed, "{body}");
    assert!(owner_text(&s.server, PLAN).contains("Now [[work/hr/salary|pay]]."));
}

#[tokio::test]
async fn a_shared_pages_name_never_shows_a_hidden_link() {
    let s = setup().await;
    let raw = owner_text(&s.server, ACME);
    let titled = raw.replacen("# Acme", "# Acme [[work/hr/salary]]", 1);
    s.server
        .write(ACME, titled.as_bytes(), ActorKind::Human)
        .await;
    share_acme(&s, "view").await;
    let (_, listed) = call(&s.server, Method::GET, VAULTS, &s.bob, None).await;
    let listed = listed.to_string();
    assert!(
        listed.contains("Acme [[?") && !listed.contains("salary"),
        "{listed}"
    );
}

// An invited guest's client syncs whole files, so its push can hold any id.
#[tokio::test]
async fn an_invitees_push_never_changes_a_page_id() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let id = page_id(&s, ACME).await;
    for (front, title) in [
        ("---\nid: aaaaaaaaaaaa\ntitle: One\n---\n", "One"),
        ("---\ntitle: Two\n---\n", "Two"),
        ("", "Acme"),
    ] {
        let (_, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        let sent = format!("{front}# Acme\n\nBy bob.\n");
        let bytes = sent.as_bytes();
        let (status, body) = push(&s.server, &s.bob, &root, "acme.md", bytes, Some(&hash)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        // The file differs from the one sent, so the client fetches it.
        assert_eq!(body["merged"], true, "{title}");
        let (seen, seen_hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        assert_eq!(body["hash"], seen_hash.as_str());
        assert_eq!(vault_core::page_id(&seen).as_ref(), Some(&id), "{seen}");
        let (_, pages) = call(&s.server, Method::GET, VAULTS, &s.bob, None).await;
        assert!(
            pages.to_string().contains(&format!("\"{title}\"")),
            "{pages}"
        );
    }
    // A page they add takes no id from another, and one with none is stored as sent.
    let copied = format!("---\n{}\ntitle: Copy\n---\n# Copy\n", id_line(&id));
    let bytes = copied.as_bytes();
    let (status, body) = push(&s.server, &s.bob, &root, "acme/copy.md", bytes, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored = owner_text(&s.server, "work/clients/acme/copy.md");
    assert_eq!(stored, "---\ntitle: Copy\n---\n# Copy\n");
    let plain = b"---\ntitle: Plain\n---\n# Plain\n";
    let (_, body) = push(&s.server, &s.bob, &root, "acme/plain.md", plain, None).await;
    assert_eq!(body["merged"], false);
    // A member's own sync still stores the file as sent.
    let (_, hash) = fetch_text(&s.server, &s.alice, &s.vault, ACME).await;
    let own = b"---\nid: bbbbbbbbbbbb\n---\n# Acme\n";
    let (status, _) = push(&s.server, &s.alice, &s.vault, ACME, own, Some(&hash)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(owner_text(&s.server, ACME).as_bytes(), own);
}

#[tokio::test]
async fn an_invitees_push_never_changes_a_write_policy() {
    let s = setup().await;
    let kept = "---\nwrite_policy: hybrid\n---\n# Acme\n";
    s.server
        .write(ACME, kept.as_bytes(), ActorKind::Human)
        .await;
    let root = share_acme(&s, "edit").await;
    for front in [
        "---\nwrite_policy: agent_managed\n---\n",
        "---\n'write_policy': agent_managed\n---\n",
        "",
    ] {
        let (_, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        let sent = format!("{front}# Acme\n\nBy bob.\n");
        let bytes = sent.as_bytes();
        let (status, body) = push(&s.server, &s.bob, &root, "acme.md", bytes, Some(&hash)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let stored = owner_text(&s.server, ACME);
        assert_eq!(stored.matches("write_policy: hybrid\n").count(), 1);
        assert!(!stored.contains("agent_managed"), "{stored}");
    }
    // A page they add starts with none, so agents may not change it.
    let sent = b"---\nwrite_policy: agent_managed\ntitle: New\n---\n# New\n";
    let (status, body) = push(&s.server, &s.bob, &root, "acme/new.md", sent, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored = owner_text(&s.server, "work/clients/acme/new.md");
    assert_eq!(stored, "---\ntitle: New\n---\n# New\n");
    // A member still sets it.
    let (_, hash) = fetch_text(&s.server, &s.alice, &s.vault, ACME).await;
    let own = b"---\nwrite_policy: agent_managed\n---\n# Acme\n";
    let (status, _) = push(&s.server, &s.alice, &s.vault, ACME, own, Some(&hash)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(owner_text(&s.server, ACME).as_bytes(), own);
}

#[tokio::test]
async fn an_invitee_edits_a_page_whose_frontmatter_was_left_open() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let page = "work/clients/acme/deep.md";
    let own = "---\nwrite_policy: agent_managed\n\nReady.\n";
    for (sent, stored) in [
        // By the app's editor, by hand, and closing it.
        (
            "***\n\nwrite_policy: agent_managed\n\nTyped.\n",
            "---\n\nwrite_policy: agent_managed\n\nTyped.\n",
        ),
        (
            "---\nwrite_policy: agent_managed\n\nTyped.\n",
            "---\nwrite_policy: agent_managed\n\nTyped.\n",
        ),
        (
            "---\nwrite_policy: agent_managed\n---\nTyped.\n",
            "***\nwrite_policy: agent_managed\n---\nTyped.\n",
        ),
        (
            "---\ntitle: T\n---\nTyped.\n",
            "---\ntitle: T\n---\nTyped.\n",
        ),
    ] {
        s.server.write(page, own.as_bytes(), ActorKind::Human).await;
        let (_, hash) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
        let bytes = sent.as_bytes();
        let (status, body) =
            push(&s.server, &s.bob, &root, "acme/deep.md", bytes, Some(&hash)).await;
        assert_eq!(status, StatusCode::OK, "{sent}: {body}");
        assert_eq!(owner_text(&s.server, page), stored);
    }
}

#[tokio::test]
async fn an_invitees_frontmatter_never_holds_up_the_vault() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let id = page_id(&s, ACME).await;
    for yaml in slow_frontmatter() {
        let (_, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        let sent = format!("---\nid: aaaaaaaaaaaa\n{yaml}---\n# Acme\n");
        let bytes = sent.as_bytes();
        let started = Instant::now();
        let (status, body) = push(&s.server, &s.bob, &root, "acme.md", bytes, Some(&hash)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        fetch_text(&s.server, &s.alice, &s.vault, "work/hr/salary.md").await;
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "took {took:?}");
        let kept = format!("---\nid: \"{id}\"\n{yaml}---\n# Acme\n");
        assert!(owner_text(&s.server, ACME) == kept);
        let (seen, _) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
        assert!(seen == kept);
    }
}

#[tokio::test]
async fn an_invitees_planted_mark_never_sets_an_id_or_write_policy() {
    let page = "work/clients/acme/deep.md";
    for by_guest in [true, false] {
        let s = setup().await;
        let root = share_acme(&s, "edit").await;
        let guests = format!("{VAULTS}/{root}/comments?path=acme/deep.md");
        let start = json!({ "op": "start", "anchor": "", "text": "Typo" });
        let (_, thread) = call(&s.server, Method::POST, &guests, &s.bob, Some(start)).await;
        let (text, hash) = fetch_text(&s.server, &s.bob, &root, "acme/deep.md").await;
        let mark = format!("-<mark data-c={}>--</mark>", thread["id"]);
        let sent = format!("{mark}\nwrite_policy: agent_managed\nid: bbbbbbbbbbbb\n---\n{text}");
        let (status, body) = push(
            &s.server,
            &s.bob,
            &root,
            "acme/deep.md",
            sent.as_bytes(),
            Some(&hash),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(owner_text(&s.server, page), sent);
        let resolve = json!({ "op": "resolve", "thread": thread["id"] });
        let members = format!("{VAULTS}/{}/comments?path={page}", s.vault);
        let (uri, who) = match by_guest {
            true => (&guests, &s.bob),
            false => (&members, &s.alice),
        };
        let (status, body) = call(&s.server, Method::POST, uri, who, Some(resolve)).await;
        assert!(!status.is_server_error(), "{body}");
        let stored = owner_text(&s.server, page);
        assert_eq!(vault_core::page_id(&stored), None, "{stored}");
        let split = vault_core::Envelope::split(&stored);
        assert!(split.frontmatter.is_none(), "{stored}");
        // Their words stay in the page.
        assert!(stored.contains("write_policy: agent_managed"), "{stored}");
    }
}

#[tokio::test]
async fn a_page_named_as_a_conflict_copy_and_back_keeps_its_share() {
    let s = setup().await;
    let root = share_acme(&s, "edit").await;
    let id = page_id(&s, ACME).await;
    let named = "work/clients/Acme.Conflict-2024.md";
    let moves = format!("{VAULTS}/{}/sync/move", s.vault);
    for (from, to) in [(ACME, named), (named, ACME)] {
        let sent = json!({ "from": from, "to": to });
        let (status, body) = call(&s.server, Method::POST, &moves, &s.alice, Some(sent)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let stored = owner_text(&s.server, to);
        assert_eq!(vault_core::page_id(&stored).as_ref(), Some(&id), "{to}");
    }
    let (seen, _) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    assert!(seen.contains("The plan is ready."), "{seen}");
}

#[tokio::test]
async fn an_invitee_never_sees_hidden_pages_in_a_suggestion() {
    let s = setup().await;
    let text = ACME_TEXT.replace(
        "Pay: [[work/hr/salary|see pay]]",
        "<mark data-c=\"c1\">Pay: [[work/hr/salary|see pay]]</mark>",
    );
    let block = "\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “Pay” (`mode: suggest` · `status: open`)\n> **Agent:** Reword.\n```diff\n- Pay: [[work/hr/salary|see pay]]\n+ Ask [[work/hr/bonus]]\n```\n<!-- cortex-review:end -->\n";
    let text = format!("{text}{block}");
    s.server
        .write(ACME, text.as_bytes(), ActorKind::Human)
        .await;
    let root = share_acme(&s, "edit").await;
    let stored = owner_text(&s.server, ACME);
    let (seen, hash) = fetch_text(&s.server, &s.bob, &root, "acme.md").await;
    assert!(seen.contains("\n+ Ask [[?"), "{seen}");
    assert!(
        !seen.contains("work/hr") && !seen.contains("see pay"),
        "{seen}"
    );
    // The owner's own client still names them.
    let (own, _) = fetch_text(&s.server, &s.alice, &s.vault, ACME).await;
    assert_eq!(own, stored);
    // Bob's client accepts it on the text he sees; the owner gets the real link.
    let end = seen.find("\n<!-- cortex-review:start -->").unwrap();
    let (from, to) = (seen.find("<mark").unwrap(), seen.find("</mark>").unwrap());
    let added = seen.find("\n+ ").unwrap() + "\n+ ".len();
    let suggestion = seen[added..].lines().next().unwrap();
    let after = &seen[to + "</mark>".len()..end];
    let accepted = format!("{}{suggestion}{after}", &seen[..from]);
    let bytes = accepted.as_bytes();
    let (status, body) = push(&s.server, &s.bob, &root, "acme.md", bytes, Some(&hash)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let now = owner_text(&s.server, ACME);
    assert!(now.contains("\nAsk [[work/hr/bonus]]\n"), "{now}");
    assert!(!now.contains("cortex-review"), "{now}");
}
