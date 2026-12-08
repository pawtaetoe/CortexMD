mod common;

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use common::{ADMIN, TestServer};
use cortex_server::db::{ServerDb, backup_remotes};
use cortex_server::domain::events::ServerEvent;
use cortex_server::domain::git_worker::WorkerSettings;
use vault_core::ActorKind;

fn quick() -> WorkerSettings {
    WorkerSettings {
        debounce: Duration::from_millis(300),
        max_wait: Duration::from_secs(3600),
        retry_first: Duration::from_millis(200),
        retry_max: Duration::from_millis(400),
        push_timeout: Duration::from_secs(20),
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

// Commit subjects and authors, newest first.
fn log(repo: &Path) -> Vec<String> {
    git(repo, &["log", "--format=%an|%s", "--all"])
        .lines()
        .map(str::to_owned)
        .collect()
}

// Waits until `done` holds, polling for a few seconds.
async fn eventually(mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never happened");
}

// Points the admin's vault at `url` without the CLI's SSH-only check.
fn set_remote(server: &TestServer, url: &str) {
    let db = ServerDb::open(&server.data.server_db()).unwrap();
    backup_remotes::set(db.conn(), &server.admin.vault_id, url).unwrap();
}

#[tokio::test]
async fn writes_are_committed_after_the_quiet_time_as_their_author() {
    let server = TestServer::start(&[], quick()).await;
    let root = server.data.vault_root(&server.admin.vault_id);
    let big = vec![0_u8; 25 * 1024 * 1024 + 1];
    std::fs::create_dir_all(root.join(".attachments")).unwrap();
    std::fs::write(root.join(".attachments/0123456789abcdef.bin"), big).unwrap();
    server.agent_creates("from-agent", "Hello.\n").await;
    server.write("mine.md", b"Mine\n", ActorKind::Human).await;
    eventually(|| log(&root).len() == 2).await;
    let log = log(&root);
    assert!(
        log.contains(&"alice's agent|Update from-agent.md".to_owned()),
        "{log:?}"
    );
    assert!(log.contains(&"alice|Update mine.md".to_owned()), "{log:?}");
    let tracked = git(&root, &["ls-files"]);
    assert_eq!(tracked, "from-agent.md\nmine.md\n");
    let email = git(&root, &["log", "-1", "--format=%ae"]);
    assert_eq!(email.trim(), "alice@example.com");
    server.vaults.shutdown().await;
}

#[tokio::test]
async fn steady_writes_are_committed_by_the_max_wait() {
    let mut settings = quick();
    settings.debounce = Duration::from_secs(3600);
    settings.max_wait = Duration::from_millis(500);
    let server = TestServer::start(&[], settings).await;
    let root = server.data.vault_root(&server.admin.vault_id);
    // A write every 100 ms never leaves the hour of quiet the debounce waits for.
    for n in 0..50 {
        server
            .write(
                "busy.md",
                format!("Edit {n}\n").as_bytes(),
                ActorKind::Human,
            )
            .await;
        if !log(&root).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(log(&root), vec!["alice|Update busy.md".to_owned()]);
    server.vaults.shutdown().await;
}

#[tokio::test]
async fn pending_writes_are_committed_on_shutdown() {
    let mut settings = quick();
    settings.debounce = Duration::from_secs(3600);
    let server = TestServer::start(&[], settings).await;
    let root = server.data.vault_root(&server.admin.vault_id);
    server.write("late.md", b"Late\n", ActorKind::Human).await;
    server.vaults.shutdown().await;
    assert_eq!(log(&root), vec!["alice|Update late.md".to_owned()]);
}

#[tokio::test]
async fn commits_are_pushed_to_the_backup_remote() {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    let server = TestServer::start(&[], quick()).await;
    set_remote(&server, remote.path().to_str().unwrap());
    server.write("plan.md", b"Plan\n", ActorKind::Human).await;
    eventually(|| git(remote.path(), &["log", "--format=%s", "main"]) == "Update plan.md\n").await;
    server.vaults.shutdown().await;
}

#[tokio::test]
async fn a_failing_push_warns_until_one_succeeds() {
    let remote = tempfile::tempdir().unwrap();
    let bare = remote.path().join("backup.git");
    let server = TestServer::start(&[], quick()).await;
    let mut heard = server.events.subscribe();
    set_remote(&server, bare.to_str().unwrap());
    server.write("plan.md", b"Plan\n", ActorKind::Human).await;

    let failing = loop {
        let event = tokio::time::timeout(Duration::from_secs(10), heard.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event, ServerEvent::BackupFailing { .. }) {
            break event;
        }
    };
    assert_eq!(failing.vault_id(), server.admin.vault_id);
    assert_eq!(
        server
            .events
            .warnings_for(std::slice::from_ref(&server.admin.vault_id)),
        vec![failing],
    );

    git(remote.path(), &["init", "-q", "--bare", "backup.git"]);
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), heard.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event, ServerEvent::BackupOk { .. }) {
            break;
        }
    }
    assert!(
        server
            .events
            .warnings_for(std::slice::from_ref(&server.admin.vault_id))
            .is_empty()
    );
    assert_eq!(
        git(&bare, &["log", "--format=%an", "main"]),
        format!("{ADMIN}\n")
    );
    server.vaults.shutdown().await;
}
