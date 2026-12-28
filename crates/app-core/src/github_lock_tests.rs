// Every human write to GitHub passes the read-only lock first (github-lock plan): refused on
// a read-only repository, and past the lock on an editable one, where it fails later for
// want of a token or a mirror.

use std::collections::BTreeMap;
use std::sync::Arc;

use github_sync::{
    Enforcement, HookContentType, Keep, NewLineComment, NewPull, RepoChanges, Role, SecretScope,
};
use serde_json::json;
use vault_core::ErrorCode;

use crate::commands::{CommandError, CommandResult};
use crate::github_commands::EditInput;
use crate::github_live_pulls::PullEditInput;
use crate::{App, AppPaths, EventSink, Platform, StartOptions, Stores};

const REPO: &str = "o/r";
const ISSUE: &str = "o/r#1";
const LOCKED: &str = "o/r is read-only. Unlock it to make changes.";

struct NoWindow;

impl EventSink for NoWindow {
    fn emit(&self, _event: &str, _payload: serde_json::Value) {}
}

fn s(text: &str) -> String {
    text.to_owned()
}

fn scope() -> SecretScope {
    serde_json::from_value(json!({ "kind": "actions", "environment": null })).unwrap()
}

fn line_comment() -> NewLineComment {
    NewLineComment {
        path: s("a.rs"),
        line: 1,
        side: s("RIGHT"),
        start_line: None,
        start_side: None,
        body: s("Why?"),
    }
}

// The refusal, if a write was refused for its lock.
fn refusal<T>(result: CommandResult<T>) -> Option<String> {
    let error: CommandError = result.err()?;
    (error.code() == ErrorCode::ReadOnly).then(|| error.message().unwrap_or_default().to_owned())
}

// Each gated write by name, with whether the lock refused it and in what words.
async fn every_write(app: &App) -> Vec<(&'static str, Option<String>)> {
    let edit = || -> EditInput { serde_json::from_value(json!({ "title": "New" })).unwrap() };
    let pull_edit = || PullEditInput {
        title: Some(s("New")),
        ..PullEditInput::default()
    };
    let new_pull = || NewPull {
        base: s("main"),
        head: s("feature"),
        title: s("Add it"),
        body: String::new(),
        draft: false,
    };
    vec![
        (
            "create_issue",
            refusal(app.github_create_issue(s(REPO), s("T"), s("B")).await),
        ),
        (
            "edit_issue",
            refusal(app.github_edit_issue(s(ISSUE), edit(), s("2026")).await),
        ),
        (
            "comment",
            refusal(app.github_comment(s(ISSUE), s("Hi")).await),
        ),
        (
            "set_status",
            refusal(app.github_set_status(s(ISSUE), s("P"), None).await),
        ),
        (
            "comment_on_pull",
            refusal(app.github_comment_on_pull(s(ISSUE), s("Hi")).await),
        ),
        ("rerun_run", refusal(app.github_rerun_run(s(REPO), 1).await)),
        (
            "rerun_failed_jobs",
            refusal(app.github_rerun_failed_jobs(s(REPO), 1).await),
        ),
        (
            "cancel_run",
            refusal(app.github_cancel_run(s(REPO), 1).await),
        ),
        (
            "create_pull",
            refusal(app.github_create_pull(s(REPO), new_pull()).await),
        ),
        (
            "edit_pull",
            refusal(app.github_edit_pull(s(ISSUE), pull_edit()).await),
        ),
        (
            "merge_pull",
            refusal(
                app.github_merge_pull(s(ISSUE), s("merge"), s("abc"), None, None, false)
                    .await,
            ),
        ),
        (
            "review_pull",
            refusal(
                app.github_review_pull(
                    0,
                    s(ISSUE),
                    s("abc"),
                    s("APPROVE"),
                    String::new(),
                    Vec::new(),
                )
                .await,
            ),
        ),
        (
            "line_comment",
            refusal(
                app.github_line_comment(0, s(ISSUE), s("abc"), line_comment())
                    .await,
            ),
        ),
        (
            "reply_line_comment",
            refusal(
                app.github_reply_line_comment(0, s(ISSUE), 1, s("Yes"))
                    .await,
            ),
        ),
        (
            "create_branch",
            refusal(app.github_create_branch(s(REPO), s("b"), s("main")).await),
        ),
        (
            "delete_branch",
            refusal(app.github_delete_branch(s(REPO), s("b")).await),
        ),
        (
            "admin_set_secret",
            refusal(
                app.github_admin_set_secret(s(REPO), scope(), s("K"), s("v"))
                    .await,
            ),
        ),
        (
            "admin_delete_secret",
            refusal(
                app.github_admin_delete_secret(s(REPO), scope(), s("K"))
                    .await,
            ),
        ),
        (
            "admin_set_variable",
            refusal(
                app.github_admin_set_variable(s(REPO), None, s("K"), s("v"))
                    .await,
            ),
        ),
        (
            "admin_delete_variable",
            refusal(
                app.github_admin_delete_variable(s(REPO), None, s("K"))
                    .await,
            ),
        ),
        (
            "admin_invite",
            refusal(app.github_admin_invite(s(REPO), s("ada"), Role::Read).await),
        ),
        (
            "admin_set_role",
            refusal(
                app.github_admin_set_role(s(REPO), s("ada"), Role::Write)
                    .await,
            ),
        ),
        (
            "admin_remove_collaborator",
            refusal(
                app.github_admin_remove_collaborator(s(REPO), s("ada"))
                    .await,
            ),
        ),
        (
            "admin_cancel_invitation",
            refusal(app.github_admin_cancel_invitation(s(REPO), 1).await),
        ),
        (
            "admin_set_enforcement",
            refusal(
                app.github_admin_set_enforcement(s(REPO), 1, Enforcement::Active)
                    .await,
            ),
        ),
        (
            "admin_protect_default",
            refusal(app.github_admin_protect_default(s(REPO), true, true).await),
        ),
        (
            "admin_rerun_failed",
            refusal(app.github_admin_rerun_failed(s(REPO), 1).await),
        ),
        (
            "admin_cancel_run",
            refusal(app.github_admin_cancel_run(s(REPO), 1).await),
        ),
        (
            "admin_dispatch",
            refusal(
                app.github_admin_dispatch(s(REPO), 1, s("main"), BTreeMap::new())
                    .await,
            ),
        ),
        (
            "admin_add_hook",
            refusal(
                app.github_admin_add_hook(
                    s(REPO),
                    s("https://example.test/hook"),
                    HookContentType::Json,
                    None,
                    vec![s("push")],
                )
                .await,
            ),
        ),
        (
            "admin_delete_hook",
            refusal(app.github_admin_delete_hook(s(REPO), 1).await),
        ),
        (
            "admin_ping_hook",
            refusal(app.github_admin_ping_hook(s(REPO), 1).await),
        ),
        (
            "admin_redeliver",
            refusal(app.github_admin_redeliver(s(REPO), 1, 2).await),
        ),
        (
            "admin_add_deploy_key",
            refusal(
                app.github_admin_add_deploy_key(s(REPO), s("CI"), s("ssh-ed25519 AAAA"), true)
                    .await,
            ),
        ),
        (
            "admin_delete_deploy_key",
            refusal(app.github_admin_delete_deploy_key(s(REPO), 1).await),
        ),
        (
            "admin_update_repo",
            refusal(
                app.github_admin_update_repo(s(REPO), RepoChanges::default())
                    .await,
            ),
        ),
        (
            "admin_set_topics",
            refusal(app.github_admin_set_topics(s(REPO), vec![s("notes")]).await),
        ),
        (
            "admin_archive",
            refusal(app.github_admin_archive(s(REPO)).await),
        ),
    ]
}

#[test]
fn every_human_write_is_refused_while_read_only_and_passes_once_editable() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        data_dir: dir.path().join("data"),
        cache_dir: dir.path().join("cache"),
        home: Some(dir.path().to_path_buf()),
        default_vault: dir.path().join("CortexMD"),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let stores = Stores::in_files(&dir.path().join("data"));
    let app = App::start_with(
        paths,
        (Platform::Mobile, stores),
        Arc::new(NoWindow),
        runtime.handle().clone(),
        StartOptions::default(),
    )
    .unwrap();

    runtime.block_on(async {
        // No token, so no login: o/r starts read-only.
        for (name, refused) in every_write(&app).await {
            assert_eq!(refused.as_deref(), Some(LOCKED), "{name}");
        }
        // Settling an edit queued earlier stays open.
        let resolved = app.github_resolve(s("op"), Keep::Theirs).await;
        assert_eq!(refusal(resolved), None);

        let state = app.github_unlock(s(REPO)).await.unwrap();
        assert!(state.editable);
        for (name, refused) in every_write(&app).await {
            assert_eq!(refused, None, "{name}");
        }

        app.github_lock(s(REPO)).await.unwrap();
        let refused = refusal(app.github_comment(s(ISSUE), s("Hi")).await);
        assert_eq!(refused.as_deref(), Some(LOCKED));

        let state = app.github_set_always_editable(s(REPO), true).await.unwrap();
        assert!(state.editable);
        for (name, refused) in every_write(&app).await {
            assert_eq!(refused, None, "{name}");
        }
        let listed = app.github_lock_state(vec![s(REPO)]).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].editable);

        // Words of another sign-in are refused before a token is looked for.
        for (sign_in, code) in [(0, ErrorCode::NotFound), (1, ErrorCode::PolicyDenied)] {
            let review =
                app.github_review_pull(sign_in, s(ISSUE), s("abc"), s("COMMENT"), s("Hi"), vec![]);
            assert_eq!(review.await.unwrap_err().code(), code);
            let comment = app.github_line_comment(sign_in, s(ISSUE), s("abc"), line_comment());
            assert_eq!(comment.await.unwrap_err().code(), code);
            let reply = app.github_reply_line_comment(sign_in, s(ISSUE), 1, s("Yes"));
            assert_eq!(reply.await.unwrap_err().code(), code);
        }
    });
}
