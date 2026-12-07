// The admin's GitHub mirror: only their agents reach it, and the worker keeps it current.
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{ADMIN, McpClient, TestServer, idle_worker};
use cortex_server::domain::github::ServerGitHub;
use cortex_server::domain::github_worker::{GitHubWorker, GitHubWorkerContext};
use cortex_server::domain::mirror_thread::MirrorThread;
use github_sync::{FixtureApi, Mirror, RepoName};
use serde_json::{Value, json};
use vault_core::ActorKind;

const PROJECT: &str = "---\ntitle: Demo\n---\n- [[gh:o/r#1]]\n";

fn o_r() -> RepoName {
    RepoName::parse("o/r").unwrap()
}

// Queues the exchanges of one refresh of `o/r`, recorded in `github-sync`.
fn push_refresh(api: &FixtureApi) {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../github-sync/tests/fixtures");
    for name in ["repo_meta", "issues_first", "items_first"] {
        let json = fs::read_to_string(fixtures.join(format!("{name}.json"))).unwrap();
        api.push_json(&json).unwrap();
    }
}

async fn mirror(db: &Path, api: Option<FixtureApi>) -> MirrorThread {
    let db = db.to_path_buf();
    MirrorThread::start(move || {
        let api = api.map(|api| Box::new(api) as Box<dyn github_sync::GitHubApi>);
        Mirror::open(&db, api)
    })
    .await
    .unwrap()
}

// A mirror holding `o/r` as first refreshed, open #1 "First" among them.
async fn refreshed(db: &Path) -> MirrorThread {
    let api = FixtureApi::new();
    push_refresh(&api);
    let mirror = mirror(db, Some(api)).await;
    let report = mirror.run(|mirror| mirror.refresh(&[o_r()])).await.unwrap();
    assert!(report.unwrap().failed.is_empty());
    mirror
}

async fn agent<'a>(server: &'a TestServer, user: &str) -> McpClient<'a> {
    let token = server.directory.create_agent_token(user, "claude").unwrap();
    McpClient::connect(server, token.token).await
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_admins_agents_reach_the_mirror() {
    let dir = tempfile::tempdir().unwrap();
    let github = ServerGitHub::new(
        ADMIN,
        refreshed(&dir.path().join("github.db")).await,
        vec![o_r()],
    );
    let server = TestServer::start_with(&["bob"], idle_worker(), Some(Arc::new(github))).await;
    server
        .write("projects/demo.md", PROJECT.as_bytes(), ActorKind::Human)
        .await;

    let mut admin = agent(&server, ADMIN).await;
    let (failed, list) = admin
        .call_text("gh_list_issues", json!({ "repo": "o/r" }))
        .await;
    assert!(!failed, "{list}");
    assert!(list.starts_with("#1 [open] First (bug)"), "{list}");
    let (failed, briefing) = admin
        .call_text("kb_briefing", json!({ "project": "demo" }))
        .await;
    assert!(!failed, "{briefing}");
    assert!(
        briefing.ends_with("\n## GitHub Issues\n- o/r#1 [open] First\n"),
        "{briefing}"
    );
    let comment = json!({ "ref": "o/r#1", "body": "On it." });
    let (failed, queued) = admin.call("gh_comment", comment.clone()).await;
    assert!(!failed, "{queued}");
    assert_eq!(queued["status"], "pending");

    // Another user's agents get no mirror at all.
    let mut bob = agent(&server, "bob").await;
    let (failed, refused) = bob.call("gh_list_issues", json!({ "repo": "o/r" })).await;
    assert!(failed);
    assert_eq!(refused["code"], "NOT_FOUND");
    let (failed, refused): (bool, Value) = bob.call("gh_comment", comment).await;
    assert!(failed);
    assert_eq!(refused["code"], "NOT_FOUND");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_worker_refreshes_the_repositories_notes_reference() {
    let server = TestServer::start(&[], idle_worker()).await;
    server
        .write("projects/demo.md", PROJECT.as_bytes(), ActorKind::Human)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("github.db");
    let api = FixtureApi::new();
    push_refresh(&api);
    let vault = server.vaults.get(&server.admin.vault_id).unwrap();
    let worker = GitHubWorker::start(GitHubWorkerContext {
        mirror: mirror(&db, Some(api.clone())).await,
        vault: Arc::clone(&vault.service),
        owner: ADMIN.to_owned(),
        allowlist: Vec::new(),
        every: Duration::from_secs(3600),
    });

    // The first round runs at once; a reader on its own connection sees it land.
    let reader = mirror(&db, None).await;
    let mut repos = Vec::new();
    for _ in 0..100 {
        repos = reader.run(|mirror| mirror.repos().unwrap()).await.unwrap();
        if !repos.is_empty() && api.pending() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    worker.stop().await;
    assert_eq!(repos, [o_r()]);
    assert_eq!(api.pending(), 0);
}
