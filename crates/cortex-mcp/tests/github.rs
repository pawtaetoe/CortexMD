// The gh_* tools and briefing issue lines, over a temp mirror fed by recorded GitHub answers.
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use cortex_mcp::{
    AgentIdentity, Clock, CortexMcp, GitHubHost, LocalMinute, MirrorFuture, MirrorTask,
    MirrorUnavailable, SharedVault,
};
use github_sync::{FixtureApi, Mirror, RepoName};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use vault_core::{Actor, ActorKind, TextExtractor, Vault, VaultPath};

const DUPLEX_BYTES: usize = 64 * 1024;
const PROJECT: &str = "---\ntitle: Demo\n---\n- [[gh:o/r#1]]\n- [[gh:o/r#99]]\n- [[gh:x/y#3]]\n";

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> LocalMinute {
        LocalMinute {
            date: "2026-12-07".to_owned(),
            time: "09:05".to_owned(),
        }
    }
}

// A mirror on Tokio's blocking pool, recording the repositories offered for fetching.
struct TestMirror {
    mirror: Arc<Mutex<Mirror>>,
    allowlist: Vec<RepoName>,
    fetches: bool,
    offered: Mutex<Vec<RepoName>>,
}

impl GitHubHost for TestMirror {
    fn has_mirror(&self) -> bool {
        true
    }

    fn allowlist(&self) -> Vec<RepoName> {
        self.allowlist.clone()
    }

    fn run(&self, task: MirrorTask) -> MirrorFuture<'_> {
        let mirror = Arc::clone(&self.mirror);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                task(&mut mirror.lock().unwrap_or_else(PoisonError::into_inner));
            })
            .await
            .map_err(|_| MirrorUnavailable)
        })
    }

    fn fetch_on_demand(&self, unmirrored: &[RepoName]) -> Vec<RepoName> {
        if !self.fetches {
            return Vec::new();
        }
        let mut offered = self.offered.lock().unwrap();
        offered.extend_from_slice(unmirrored);
        unmirrored.to_vec()
    }
}

// How the mirror starts.
#[derive(Clone, Copy, PartialEq)]
enum Seed {
    // `o/r` refreshed: open #1 "First" (bug, Todo on Roadmap), closed #2 "Second" (docs).
    Refreshed,
    // As `Refreshed`, but the token may not move project items.
    NoStatusMoves,
    Empty,
}

fn repo(text: &str) -> RepoName {
    RepoName::parse(text).unwrap()
}

// Queues `github-sync`'s recorded exchanges `<name>.json`, with `replace` applied.
fn push(api: &FixtureApi, name: &str, replace: (&str, &str)) {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../github-sync/tests/fixtures/{name}.json"));
    let json = fs::read_to_string(file)
        .unwrap()
        .replace(replace.0, replace.1);
    api.push_json(&json).unwrap();
}

fn push_refresh(api: &FixtureApi, replace: (&str, &str)) {
    for name in ["repo_meta", "issues_first", "items_first"] {
        push(api, name, replace);
    }
}

struct Harness {
    _dir: TempDir,
    client: RunningService<RoleClient, ()>,
    host: Option<Arc<TestMirror>>,
    api: FixtureApi,
}

// A reply's error flag and text.
struct Reply {
    is_error: bool,
    text: String,
}

impl Reply {
    fn ok(&self) -> Value {
        assert!(!self.is_error, "{}", self.text);
        serde_json::from_str(&self.text).unwrap()
    }

    fn error(&self) -> Value {
        assert!(self.is_error, "expected an error: {}", self.text);
        serde_json::from_str(&self.text).unwrap()
    }
}

// A vault holding projects/demo.md, served with a mirror unless `seed` is `None`.
async fn connect(seed: Option<Seed>, allowlist: &[&str], fetches: bool) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    let mut vault =
        Vault::open_with(&root, TextExtractor::Disabled, &dir.path().join("cache")).unwrap();
    let human = Actor::new("me", ActorKind::Human);
    let project = VaultPath::parse("projects/demo.md").unwrap();
    vault
        .save(&project, PROJECT.as_bytes(), None, &human)
        .unwrap();
    let identity = AgentIdentity {
        user: "me".to_owned(),
        device_id: "laptop".to_owned(),
    };
    let mut server = CortexMcp::new(
        Arc::new(SharedVault::new(vault)),
        identity,
        Arc::new(FixedClock),
    );
    let api = FixtureApi::new();
    let host = seed.map(|seed| {
        let db = dir.path().join("github.db");
        let mut mirror = Mirror::open(&db, Some(Box::new(api.clone()))).unwrap();
        match seed {
            Seed::Refreshed => push_refresh(&api, ("", "")),
            Seed::NoStatusMoves => push_refresh(
                &api,
                ("\"viewerCanUpdate\": true", "\"viewerCanUpdate\": false"),
            ),
            Seed::Empty => {}
        }
        if seed != Seed::Empty {
            let report = mirror.refresh(&[repo("o/r")]).unwrap();
            assert!(report.failed.is_empty(), "{report:?}");
        }
        Arc::new(TestMirror {
            mirror: Arc::new(Mutex::new(mirror)),
            allowlist: allowlist.iter().map(|name| repo(name)).collect(),
            fetches,
            offered: Mutex::new(Vec::new()),
        })
    });
    if let Some(host) = &host {
        server = server.with_github(Arc::clone(host) as Arc<dyn GitHubHost>);
    }
    let (server_side, client_side) = tokio::io::duplex(DUPLEX_BYTES);
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_side).await {
            let _ = running.waiting().await;
        }
    });
    Harness {
        _dir: dir,
        client: ().serve(client_side).await.unwrap(),
        host,
        api,
    }
}

impl Harness {
    async fn call(&self, tool: &str, arguments: Value) -> Reply {
        let arguments = arguments.as_object().unwrap().clone();
        let params = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
        let result = self.client.call_tool(params).await.unwrap();
        let text = result
            .content
            .first()
            .and_then(|content| content.as_text())
            .map(|text| text.text.clone())
            .unwrap_or_default();
        Reply {
            is_error: result.is_error == Some(true),
            text,
        }
    }

    async fn briefing(&self) -> String {
        let reply = self.call("kb_briefing", json!({ "project": "demo" })).await;
        assert!(!reply.is_error, "{}", reply.text);
        reply.text
    }
}

#[tokio::test]
async fn list_and_read_show_mirrored_issues_and_queued_ops() {
    let harness = connect(Some(Seed::Refreshed), &["o/r"], false).await;
    let all = harness
        .call("gh_list_issues", json!({ "repo": "o/r", "state": "all" }))
        .await;
    assert!(!all.is_error, "{}", all.text);
    assert_eq!(
        all.text,
        "#2 [closed] Second (docs) · updated 2026-12-02T09:00:00Z\n#1 [open] First (bug) · updated 2026-12-01T10:00:00Z",
    );
    let open = harness
        .call("gh_list_issues", json!({ "repo": "o/r" }))
        .await;
    assert_eq!(
        open.text,
        "#1 [open] First (bug) · updated 2026-12-01T10:00:00Z"
    );
    let unknown = harness
        .call("gh_list_issues", json!({ "repo": "x/y" }))
        .await;
    assert_eq!(unknown.error()["code"], "NOT_FOUND");

    let comment = json!({ "ref": "o/r#1", "body": "On it." });
    let queued = harness.call("gh_comment", comment).await.ok();
    assert_eq!(queued["status"], "pending");
    assert_eq!(queued["ref"], "o/r#1");

    let open = harness
        .call("gh_list_issues", json!({ "repo": "o/r" }))
        .await;
    assert!(
        open.text.starts_with("#1 [open] First (bug)"),
        "{}",
        open.text
    );
    assert!(open.text.ends_with(" · pending"), "{}", open.text);

    let read = harness
        .call("gh_read_issue", json!({ "ref": "o/r#1" }))
        .await
        .ok();
    assert_eq!(read["title"], "First");
    assert_eq!(read["state"], "open");
    assert_eq!(read["labels"], json!(["bug"]));
    assert_eq!(read["assignees"], json!(["o"]));
    assert_eq!(read["body"], "One");
    assert_eq!(read["statuses"][0]["project"], "Roadmap");
    assert_eq!(read["statuses"][0]["status"], "Todo");
    assert_eq!(read["comments"][0]["body"], "Looks right");
    assert_eq!(read["comments"][1]["body"], "On it.");
    assert_eq!(read["comments"][1]["pending"], true);
    assert_eq!(read["ops"].as_array().unwrap().len(), 1);
    assert_eq!(read["ops"][0]["op_id"], queued["op_id"]);
    assert_eq!(read["ops"][0]["kind"], "comment");
    assert_eq!(read["ops"][0]["status"], "pending");
    assert_eq!(read["ops"][0]["origin"], "agent");
    // Nothing reached GitHub.
    assert_eq!(harness.api.pending(), 0);
    assert_eq!(harness.api.requests().len(), 4);
}

#[tokio::test]
async fn reading_an_issue_leaves_out_a_refused_op() {
    let harness = connect(Some(Seed::Refreshed), &["o/r"], false).await;
    let comment = json!({ "ref": "o/r#1", "body": "On it." });
    harness.call("gh_comment", comment).await.ok();
    let refused = json!([{
        "method": "POST", "path": "/repos/o/r/issues/1/comments",
        "response": { "status": 403, "body": { "message": "Resource not accessible" } },
    }]);
    harness.api.push_json(&refused.to_string()).unwrap();
    let mirror = Arc::clone(&harness.host.as_ref().unwrap().mirror);
    let report = tokio::task::spawn_blocking(move || mirror.lock().unwrap().replay(i64::MAX / 2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(report.failed.len(), 1);

    let read = harness
        .call("gh_read_issue", json!({ "ref": "o/r#1" }))
        .await
        .ok();
    assert!(read["ops"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn create_returns_a_local_ref_pending_until_sent() {
    let harness = connect(Some(Seed::Refreshed), &["O/R"], false).await;
    let create = json!({ "repo": "o/r", "title": "Third", "body": "Three", "labels": ["bug"] });
    let queued = harness.call("gh_create_issue", create).await.ok();
    assert_eq!(queued["status"], "pending");
    let local = queued["ref"].as_str().unwrap();
    assert!(local.starts_with("o/r#local-"), "{local}");

    let read = harness
        .call("gh_read_issue", json!({ "ref": local }))
        .await
        .ok();
    assert_eq!(read["title"], "Third");
    assert_eq!(read["ops"][0]["kind"], "create_issue");
    assert_eq!(read["ops"][0]["status"], "pending");

    let untitled = json!({ "repo": "o/r", "title": " ", "body": "" });
    let refused = harness.call("gh_create_issue", untitled).await;
    assert_eq!(refused.error()["code"], "PATH_INVALID");
}

#[tokio::test]
async fn an_update_from_an_old_read_is_stale_and_a_current_one_queues() {
    let harness = connect(Some(Seed::Refreshed), &["o/r"], false).await;
    let stale = json!({
        "ref": "o/r#1",
        "base_updated_at": "2026-11-30T09:00:00Z",
        "state": "closed",
    });
    let refused = harness.call("gh_update_issue", stale).await.error();
    assert_eq!(refused["code"], "STALE_REV");
    assert_eq!(refused["current_updated_at"], "2026-12-01T10:00:00Z");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("gh_read_issue")
    );

    let current = json!({
        "ref": "o/r#1",
        "base_updated_at": "2026-12-01T10:00:00Z",
        "state": "closed",
    });
    let queued = harness.call("gh_update_issue", current).await.ok();
    assert_eq!(queued["status"], "pending");
    assert_eq!(queued["ref"], "o/r#1");

    let missing =
        json!({ "ref": "o/r#99", "base_updated_at": "2026-12-01T10:00:00Z", "title": "X" });
    let refused = harness.call("gh_update_issue", missing).await.error();
    assert_eq!(refused["code"], "NOT_FOUND");
    let malformed = json!({ "ref": "o/r", "base_updated_at": "x", "title": "X" });
    let refused = harness.call("gh_update_issue", malformed).await.error();
    assert_eq!(refused["code"], "PATH_INVALID");
}

#[tokio::test]
async fn every_write_outside_the_allowlist_is_refused_and_reads_still_work() {
    let harness = connect(Some(Seed::Refreshed), &["o/other"], false).await;
    let writes = [
        (
            "gh_create_issue",
            json!({ "repo": "o/r", "title": "T", "body": "" }),
        ),
        (
            "gh_update_issue",
            json!({ "ref": "o/r#1", "base_updated_at": "2026-12-01T10:00:00Z", "title": "T" }),
        ),
        ("gh_comment", json!({ "ref": "o/r#1", "body": "Hi" })),
        (
            "gh_set_status",
            json!({ "ref": "o/r#1", "project": "Roadmap", "status": "Done" }),
        ),
    ];
    for (tool, arguments) in writes {
        let refused = harness.call(tool, arguments).await.error();
        assert_eq!(refused["code"], "REPO_NOT_ALLOWED", "{tool}");
        assert_eq!(refused["repo"], "o/r", "{tool}");
    }
    let read = harness
        .call("gh_read_issue", json!({ "ref": "o/r#1" }))
        .await;
    assert!(read.ok()["ops"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn set_status_needs_a_token_that_moves_project_items() {
    let move_to_done = json!({ "ref": "o/r#1", "project": "roadmap", "status": "done" });
    let off = connect(Some(Seed::NoStatusMoves), &["o/r"], false).await;
    let refused = off
        .call("gh_set_status", move_to_done.clone())
        .await
        .error();
    assert_eq!(refused["code"], "POLICY_DENIED");

    let on = connect(Some(Seed::Refreshed), &["o/r"], false).await;
    let queued = on.call("gh_set_status", move_to_done).await.ok();
    assert_eq!(queued["status"], "pending");
    let read = on
        .call("gh_read_issue", json!({ "ref": "o/r#1" }))
        .await
        .ok();
    assert_eq!(read["ops"][0]["kind"], "set_field");
    let unknown = json!({ "ref": "o/r#1", "project": "Nope", "status": "Done" });
    assert_eq!(
        on.call("gh_set_status", unknown).await.error()["code"],
        "NOT_FOUND"
    );
}

#[tokio::test]
async fn a_briefing_adds_a_line_per_issue_and_bare_refs_it_lacks() {
    let harness = connect(Some(Seed::Refreshed), &[], false).await;
    let briefing = harness.briefing().await;
    assert!(
        briefing.ends_with("\n## GitHub Issues\n- o/r#1 [open] First\n- o/r#99\n- x/y#3\n"),
        "{briefing}",
    );
    assert!(briefing.starts_with("# Demo\n"), "{briefing}");
}

#[tokio::test]
async fn without_a_mirror_briefings_show_bare_refs_and_gh_tools_are_off() {
    let harness = connect(None, &[], false).await;
    let briefing = harness.briefing().await;
    assert!(
        briefing.ends_with("\n## GitHub Issues\n- o/r#1\n- o/r#99\n- x/y#3\n"),
        "{briefing}",
    );
    let off = harness
        .call("gh_list_issues", json!({ "repo": "o/r" }))
        .await;
    assert_eq!(off.error()["code"], "NOT_FOUND");
    let off = harness
        .call("gh_comment", json!({ "ref": "o/r#1", "body": "Hi" }))
        .await;
    assert_eq!(off.error()["code"], "NOT_FOUND");
}

#[tokio::test]
async fn a_briefing_fetches_unmirrored_repositories_the_host_offers() {
    let harness = connect(Some(Seed::Empty), &[], true).await;
    push_refresh(&harness.api, ("", ""));
    // GitHub doesn't know `x/y`; that fails it alone, not the briefing.
    let missing = r#"[{ "method": "POST", "path": "/graphql",
        "body_contains": ["query RepoMeta", "\"name\":\"y\",\"owner\":\"x\""],
        "response": { "status": 404, "body": { "message": "Not Found" } } }]"#;
    harness.api.push_json(missing).unwrap();
    let briefing = harness.briefing().await;
    assert!(
        briefing.ends_with("\n## GitHub Issues\n- o/r#1 [open] First\n- o/r#99\n- x/y#3\n"),
        "{briefing}",
    );
    let offered = harness
        .host
        .as_ref()
        .unwrap()
        .offered
        .lock()
        .unwrap()
        .clone();
    assert_eq!(offered, [repo("o/r"), repo("x/y")]);
    assert_eq!(harness.api.pending(), 0);
}
