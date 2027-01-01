// Calls every tool through an rmcp client on a temporary vault.
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use cortex_mcp::{
    AgentIdentity, Clock, CortexMcp, LocalMinute, SharedVault, StreamableHttpServerConfig,
    streamable_http_service,
};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use vault_core::{Actor, ActorKind, RevHash, TextExtractor, Vault, VaultPath};

const DUPLEX_BYTES: usize = 64 * 1024;

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> LocalMinute {
        LocalMinute {
            date: "2026-12-07".to_owned(),
            time: "09:05".to_owned(),
        }
    }
}

// A vault seeded by a human, served to a connected client.
struct Harness {
    _dir: TempDir,
    root: PathBuf,
    client: RunningService<RoleClient, ()>,
}

// What a tool call returned: whether it is an error, and its text.
struct Reply {
    is_error: bool,
    text: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
    }

    fn ok(&self) -> Value {
        assert!(!self.is_error, "{}", self.text);
        self.json()
    }

    fn error_code(&self) -> String {
        assert!(self.is_error, "expected an error: {}", self.text);
        self.json()["code"].as_str().unwrap().to_owned()
    }
}

// Each (path, text) is saved by a human before the server starts.
fn server(notes: &[(&str, &str)]) -> (TempDir, PathBuf, CortexMcp) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    let cache = dir.path().join("index-cache");
    let mut vault = Vault::open_with(&root, TextExtractor::Disabled, &cache).unwrap();
    let human = Actor::new("me", ActorKind::Human);
    for (path, text) in notes {
        let path = VaultPath::parse(path).unwrap();
        vault.save(&path, text.as_bytes(), None, &human).unwrap();
    }
    let identity = AgentIdentity {
        user: "me".to_owned(),
        device_id: "laptop".to_owned(),
    };
    let server = CortexMcp::new(
        Arc::new(SharedVault::new(vault)),
        identity,
        Arc::new(FixedClock),
    );
    (dir, root, server)
}

async fn connect(notes: &[(&str, &str)]) -> Harness {
    let (dir, root, server) = server(notes);
    let (server_side, client_side) = tokio::io::duplex(DUPLEX_BYTES);
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_side).await {
            let _ = running.waiting().await;
        }
    });
    let client = ().serve(client_side).await.unwrap();
    Harness {
        _dir: dir,
        root,
        client,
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

    fn file(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    fn rev(&self, path: &str) -> String {
        RevHash::of(&fs::read(self.root.join(path)).unwrap())
            .as_str()
            .to_owned()
    }

    // Saves `text` as another app would, so the agent's rev goes stale.
    fn edit_outside(&self, path: &str, text: &str) {
        fs::write(self.root.join(path), text).unwrap();
    }
}

fn note(policy: &str, body: &str) -> String {
    format!("---\ntitle: Note\nwrite_policy: {policy}\n---\n{body}")
}

#[tokio::test]
async fn every_tool_is_listed() {
    let harness = connect(&[]).await;
    let tools = harness.client.list_all_tools().await.unwrap();
    let mut names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            "cal_create_event",
            "cal_list",
            "cal_move_event",
            "cal_set_task_done",
            "gh_comment",
            "gh_create_issue",
            "gh_list_issues",
            "gh_read_issue",
            "gh_set_status",
            "gh_update_issue",
            "kb_bin_note",
            "kb_briefing",
            "kb_capture",
            "kb_create_note",
            "kb_folder_view",
            "kb_list_bin",
            "kb_log_session",
            "kb_move_note",
            "kb_outline",
            "kb_patch_section",
            "kb_read",
            "kb_rename_note",
            "kb_replace_text",
            "kb_restore_note",
            "kb_review_note",
            "kb_search",
            "kb_set_properties",
            "kb_tasks",
        ],
    );
}

#[tokio::test]
async fn review_note_marks_quotes_and_follows_mode_rev_and_policy() {
    let essay = note(
        "review_only",
        "Consensus needs a quorum. A quorum is a majority. Every quorum overlaps.\n",
    );
    let locked = note("human_locked", "Private quorum.\n");
    let harness = connect(&[("essay.md", &essay), ("locked.md", &locked)]).await;
    let rev = harness.rev("essay.md");
    let review = |rev: &str, mode: &str, annotations: Value| json!({ "path": "essay", "rev_hash": rev, "mode": mode, "annotations": annotations });

    let reviewed = harness
        .call(
            "kb_review_note",
            review(
                &rev,
                "suggest",
                json!([
                    { "quote": "needs a quorum", "comment": "Which kind?", "suggestion": "needs a majority quorum" },
                    { "quote": "is a majority", "comment": "Of what?" },
                ]),
            ),
        )
        .await
        .ok();
    assert_eq!(reviewed["path"], "essay.md");
    assert_eq!(reviewed["comments"], json!(["c1", "c2"]));
    assert_eq!(reviewed["rev_hash"], harness.rev("essay.md"));
    let text = harness.file("essay.md");
    assert!(text.contains("Consensus <mark data-c=\"c1\">needs a quorum</mark>."));
    assert!(text.contains("```diff\n- needs a quorum\n+ needs a majority quorum\n```\n"));
    let searched = harness
        .call("kb_search", json!({ "query": "consensus" }))
        .await
        .ok();
    assert_eq!(searched[0]["open_reviews"], 2);

    let current = harness.rev("essay.md");
    let ambiguous = harness
        .call(
            "kb_review_note",
            review(
                &current,
                "comment_only",
                json!([{ "quote": "quorum", "comment": "x" }]),
            ),
        )
        .await;
    assert_eq!(ambiguous.error_code(), "AMBIGUOUS_QUOTE");
    assert_eq!(ambiguous.json()["quote"], "quorum");
    assert_eq!(ambiguous.json()["matches"], 2);

    let suggestion_in_comment_mode =
        json!([{ "quote": "Consensus", "comment": "x", "suggestion": "y" }]);
    let refused = harness
        .call(
            "kb_review_note",
            review(&current, "comment_only", suggestion_in_comment_mode),
        )
        .await;
    assert_eq!(refused.error_code(), "PATH_INVALID");

    let stale = harness
        .call(
            "kb_review_note",
            review(
                &rev,
                "comment_only",
                json!([{ "quote": "Consensus", "comment": "x" }]),
            ),
        )
        .await;
    assert_eq!(stale.error_code(), "STALE_REV");
    assert_eq!(stale.json()["current_rev_hash"], current);

    let locked_rev = harness.rev("locked.md");
    let denied = harness
        .call(
            "kb_review_note",
            json!({ "path": "locked", "rev_hash": locked_rev, "mode": "comment_only", "annotations": [{ "quote": "Private", "comment": "x" }] }),
        )
        .await;
    assert_eq!(denied.error_code(), "POLICY_DENIED");
    assert_eq!(denied.json()["write_policy"], "human_locked");
    assert_eq!(harness.file("locked.md"), locked);
}

#[tokio::test]
async fn outline_and_read_show_structure_lines_and_rev() {
    let plan = note("hybrid", "# Plan\n\n## Goals\n\n- Ship\n");
    let harness = connect(&[("plan.md", &plan), ("ref.md", "See [[plan]]\n")]).await;

    let outline = harness
        .call("kb_outline", json!({ "path": "plan" }))
        .await
        .ok();
    assert_eq!(outline["rev_hash"], harness.rev("plan.md"));
    assert_eq!(
        outline["headings"],
        json!([
            { "level": 1, "text": "Plan", "line": 5 },
            { "level": 2, "text": "Goals", "line": 7 },
        ]),
    );
    assert_eq!(
        outline["backlinks"],
        json!([{ "path": "ref.md", "title": "ref", "line": 1, "snippet": "See [[plan]]" }]),
    );

    let read = harness
        .call(
            "kb_read",
            json!({ "path": "plan.md", "start_line": 7, "end_line": 9 }),
        )
        .await
        .ok();
    assert_eq!(read["text"], "## Goals\n\n- Ship\n");
    assert_eq!(read["total_lines"], 9);
    assert_eq!(read["frontmatter"]["write_policy"], "hybrid");

    for tool in ["kb_outline", "kb_read"] {
        let missing = harness.call(tool, json!({ "path": "gone" })).await;
        assert_eq!(missing.error_code(), "NOT_FOUND", "{tool}");
    }
    let invalid = harness
        .call("kb_read", json!({ "path": "../escape" }))
        .await;
    assert_eq!(invalid.error_code(), "PATH_INVALID");
}

#[tokio::test]
async fn outline_lists_unlinked_mentions_only_when_asked() {
    let plan = "---\ntitle: Road plan\n---\nGoals.\n";
    let ideas = "Ideas.\n\nWe follow the Road Plan. `road plan` in code.\n";
    let linking = "Links to [[plan|the road plan]], the Road Plan.\n";
    let harness = connect(&[
        ("plan.md", plan),
        ("ideas.md", ideas),
        ("linking.md", linking),
    ])
    .await;

    let plain = harness
        .call("kb_outline", json!({ "path": "plan" }))
        .await
        .ok();
    assert!(plain.get("unlinked").is_none());

    let outline = harness
        .call("kb_outline", json!({ "path": "plan", "unlinked": true }))
        .await
        .ok();
    assert_eq!(
        outline["unlinked"],
        json!([{
            "path": "ideas.md",
            "title": "ideas",
            "rev_hash": harness.rev("ideas.md"),
            "mentions": [{ "line": 3, "sentence": "We follow the Road Plan." }],
            "more_mentions": 0,
        }]),
    );
    assert_eq!(outline["unlinked_next"], Value::Null);
}

#[tokio::test]
async fn search_filters_and_returns_what_an_edit_needs() {
    let essay = "---\ntitle: Raft essay\ntype: essay\nstatus: draft\nwrite_policy: review_only\n---\nConsensus line one.\nConsensus line two.\nConsensus line three.\n";
    let plan =
        "---\ntitle: Plan\ntype: project\nstatus: active\nwrite_policy: hybrid\n---\nConsensus.\n";
    let harness = connect(&[("essay.md", essay), ("plan.md", plan)]).await;

    let hits = harness
        .call(
            "kb_search",
            json!({ "query": "consensus", "type": "essay" }),
        )
        .await
        .ok();
    let hits = hits.as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["path"], "essay.md");
    assert_eq!(hits[0]["write_policy"], "review_only");
    assert_eq!(hits[0]["rev_hash"], harness.rev("essay.md"));
    assert!(hits[0]["snippet"].as_str().unwrap().lines().count() <= 2);

    let active = harness
        .call(
            "kb_search",
            json!({ "query": "consensus", "status": "active" }),
        )
        .await
        .ok();
    assert_eq!(active[0]["path"], "plan.md");
    let none = harness
        .call("kb_search", json!({ "query": "absent" }))
        .await
        .ok();
    assert_eq!(none, json!([]));
}

#[tokio::test]
async fn create_note_writes_agent_frontmatter_once() {
    let harness = connect(&[]).await;
    let args = json!({ "path": "ideas/raft", "title": "Raft", "body": "Body.", "tags": ["db"] });
    let created = harness.call("kb_create_note", args.clone()).await.ok();
    assert_eq!(created["path"], "ideas/raft.md");
    assert_eq!(created["rev_hash"], harness.rev("ideas/raft.md"));
    let text = harness.file("ideas/raft.md");
    assert!(text.contains("author: agent\n") && text.contains("write_policy: hybrid\n"));

    let again = harness.call("kb_create_note", args).await;
    assert_eq!(again.error_code(), "ALREADY_EXISTS");
    let bad = json!({ "path": "Ideas/Raft", "title": "Raft", "body": "" });
    assert_eq!(
        harness.call("kb_create_note", bad).await.error_code(),
        "PATH_INVALID"
    );
}

#[tokio::test]
async fn capture_appends_to_the_local_days_inbox() {
    let harness = connect(&[]).await;
    let captured = harness
        .call("kb_capture", json!({ "text": "Call the bank" }))
        .await
        .ok();
    assert_eq!(captured["path"], "inbox/2026-12-07.md");
    assert!(
        harness
            .file("inbox/2026-12-07.md")
            .ends_with("- 09:05 Call the bank\n")
    );
}

#[tokio::test]
async fn an_empty_capture_is_refused() {
    let harness = connect(&[]).await;
    let refused = harness.call("kb_capture", json!({ "text": "  \n " })).await;
    assert_eq!(refused.error_code(), "PATH_INVALID");
    assert!(!harness.root.join("inbox/2026-12-07.md").exists());
}

#[tokio::test]
async fn concurrent_captures_are_serialized_and_none_is_lost() {
    let harness = Arc::new(connect(&[]).await);
    let calls = (0..8).map(|index| {
        let harness = Arc::clone(&harness);
        tokio::spawn(async move {
            harness
                .call("kb_capture", json!({ "text": format!("Item {index}") }))
                .await
                .ok();
        })
    });
    for call in calls.collect::<Vec<_>>() {
        call.await.unwrap();
    }
    let inbox = harness.file("inbox/2026-12-07.md");
    for index in 0..8 {
        assert!(
            inbox.contains(&format!("- 09:05 Item {index}\n")),
            "{inbox}"
        );
    }
}

#[tokio::test]
async fn patch_section_follows_rev_and_policy() {
    let body = "## Notes\n\nOld.\n\n## Decisions\n\n- One\n";
    let hybrid = note("hybrid", body);
    let essay = note("review_only", body);
    let harness = connect(&[("plan.md", &hybrid), ("essay.md", &essay)]).await;

    let rev = harness.rev("plan.md");
    let args = |path: &str, rev: &str| json!({ "path": path, "heading": "Notes", "content": "New.", "rev_hash": rev, "mode": "replace" });
    let patched = harness
        .call("kb_patch_section", args("plan", &rev))
        .await
        .ok();
    assert_eq!(patched["rev_hash"], harness.rev("plan.md"));
    assert!(
        harness
            .file("plan.md")
            .contains("## Notes\n\nNew.\n\n## Decisions")
    );

    // The old rev is stale now; the error hands back the current one.
    let stale = harness.call("kb_patch_section", args("plan", &rev)).await;
    assert_eq!(stale.error_code(), "STALE_REV");
    assert_eq!(stale.json()["current_rev_hash"], harness.rev("plan.md"));

    let essay_rev = harness.rev("essay.md");
    let denied = harness
        .call("kb_patch_section", args("essay", &essay_rev))
        .await;
    assert_eq!(denied.error_code(), "POLICY_DENIED");
    assert_eq!(denied.json()["write_policy"], "review_only");
    assert_eq!(harness.file("essay.md"), essay);

    let current = harness.rev("plan.md");
    let missing = json!({ "path": "plan", "heading": "Risks", "content": "x", "rev_hash": current, "mode": "replace" });
    assert_eq!(
        harness.call("kb_patch_section", missing).await.error_code(),
        "NOT_FOUND"
    );
    let garbled = harness
        .call("kb_patch_section", args("plan", "not-a-rev"))
        .await;
    assert_eq!(garbled.error_code(), "PATH_INVALID");
}

#[tokio::test]
async fn move_note_rewrites_links_or_changes_nothing() {
    let page = note("hybrid", "Page\n");
    let referrer = note("hybrid", "See [[old]]\n");
    let locked = note("human_locked", "Also [[stuck]]\n");
    let harness = connect(&[
        ("old.md", &page),
        ("ref.md", &referrer),
        ("stuck.md", &page),
        ("locked.md", &locked),
    ])
    .await;

    let rev = harness.rev("old.md");
    let moved = harness
        .call(
            "kb_move_note",
            json!({ "path": "old", "new_path": "archive/new", "rev_hash": rev }),
        )
        .await
        .ok();
    assert_eq!(
        moved["moved"],
        json!([{ "from": "old.md", "to": "archive/new.md" }])
    );
    assert!(harness.file("ref.md").contains("See [[archive/new]]"));

    let rev = harness.rev("stuck.md");
    let denied = harness
        .call(
            "kb_move_note",
            json!({ "path": "stuck", "new_path": "moved", "rev_hash": rev }),
        )
        .await;
    assert_eq!(denied.error_code(), "POLICY_DENIED");
    assert_eq!(denied.json()["path"], "locked.md");
    assert!(harness.root.join("stuck.md").exists());

    let gone = harness
        .call(
            "kb_move_note",
            json!({ "path": "gone", "new_path": "x", "rev_hash": rev }),
        )
        .await;
    assert_eq!(gone.error_code(), "NOT_FOUND");
}

#[tokio::test]
async fn move_note_onto_itself_does_nothing_and_a_case_change_renames_the_file() {
    let page = note("hybrid", "Page\n");
    let referrer = note("hybrid", "See [[old]]\n");
    let harness = connect(&[("old.md", &page), ("ref.md", &referrer)]).await;

    let rev = harness.rev("old.md");
    let unmoved = harness
        .call(
            "kb_move_note",
            json!({ "path": "old", "new_path": "old", "rev_hash": rev }),
        )
        .await
        .ok();
    assert_eq!(unmoved["moved"], json!([]));

    let renamed = harness
        .call(
            "kb_move_note",
            json!({ "path": "old", "new_path": "Old", "rev_hash": rev }),
        )
        .await
        .ok();
    assert_eq!(
        renamed["moved"],
        json!([{ "from": "old.md", "to": "Old.md" }])
    );
    let names: Vec<String> = std::fs::read_dir(&harness.root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    assert!(names.contains(&"Old.md".to_owned()));
    assert!(!names.contains(&"old.md".to_owned()));
    assert!(harness.file("ref.md").contains("See [[old]]"));
}

#[tokio::test]
async fn log_session_then_briefing_carries_it() {
    let project = note("append_only", "# CortexMD\n\n- [decision] Use Rust\n");
    let harness = connect(&[("projects/cortexmd.md", &project)]).await;

    let args = json!({
        "project": "cortexmd",
        "summary": "Built the MCP crate.",
        "changes": ["Added tools"],
        "next_steps": ["Mount it"],
    });
    let logged = harness.call("kb_log_session", args).await.ok();
    assert_eq!(
        logged["handoff"],
        "handoffs/2026-12-07-0905-cortexmd-laptop.md"
    );
    assert_eq!(
        logged["project_rev_hash"],
        harness.rev("projects/cortexmd.md")
    );
    assert!(
        harness
            .file("projects/cortexmd.md")
            .contains("## Session Log\n\n- 2026-12-07 09:05 Built the MCP crate.")
    );

    let briefing = harness
        .call("kb_briefing", json!({ "project": "cortexmd" }))
        .await;
    assert!(!briefing.is_error, "{}", briefing.text);
    assert!(
        briefing.text.contains("- [decision] Use Rust\n"),
        "{}",
        briefing.text
    );
    assert!(
        briefing
            .text
            .contains("### handoffs/2026-12-07-0905-cortexmd-laptop.md\n")
    );

    let missing = json!({ "project": "other", "summary": "x" });
    assert_eq!(
        harness.call("kb_log_session", missing).await.error_code(),
        "NOT_FOUND"
    );
    let no_project = harness
        .call("kb_briefing", json!({ "project": "other" }))
        .await;
    assert_eq!(no_project.error_code(), "NOT_FOUND");
}

#[tokio::test]
async fn log_session_is_refused_by_a_locked_project() {
    let project = note("review_only", "# Essay project\n");
    let harness = connect(&[("projects/essay.md", &project)]).await;
    let refused = harness
        .call(
            "kb_log_session",
            json!({ "project": "essay", "summary": "x" }),
        )
        .await;
    assert_eq!(refused.error_code(), "POLICY_DENIED");
    assert!(!harness.root.join("handoffs").exists());
}

#[tokio::test]
async fn calendar_tools_create_list_move_and_tick() {
    let todo = note("hybrid", "- [ ] Pay rent 📅 2026-12-10\n");
    let locked = note("human_locked", "- [ ] Locked 📅 2026-12-10\n");
    let harness = connect(&[("todo.md", &todo), ("locked.md", &locked)]).await;

    let event = json!({ "path": "offsite", "title": "Offsite", "date": "2026-12-14", "end": "2026-12-16", "time": "09:30" });
    let created = harness.call("cal_create_event", event).await.ok();
    assert_eq!(created["path"], "offsite.md");
    let bad = json!({ "path": "bad", "title": "Bad", "date": "2026-02-30" });
    assert_eq!(
        harness.call("cal_create_event", bad).await.error_code(),
        "FRONTMATTER_INVALID"
    );

    let listed = harness
        .call(
            "cal_list",
            json!({ "from": "2026-12-01", "to": "2026-12-31" }),
        )
        .await
        .ok();
    assert_eq!(listed["events"][0]["path"], "offsite.md");
    assert_eq!(listed["events"][0]["end"], "2026-12-16");
    let task = listed["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["path"] == "todo.md")
        .unwrap()
        .clone();
    assert_eq!(task["line"], 5);
    assert_eq!(task["rev_hash"], harness.rev("todo.md"));

    let rev = created["rev_hash"].as_str().unwrap();
    let moved = harness
        .call(
            "cal_move_event",
            json!({ "path": "offsite", "date": "2026-12-20", "rev_hash": rev }),
        )
        .await
        .ok();
    assert_eq!(moved["rev_hash"], harness.rev("offsite.md"));
    assert!(
        harness
            .file("offsite.md")
            .contains("date: 2026-12-20\nend: 2026-12-22\n")
    );
    let stale_move = harness
        .call(
            "cal_move_event",
            json!({ "path": "offsite", "date": "2026-12-21", "rev_hash": rev }),
        )
        .await;
    assert_eq!(stale_move.error_code(), "STALE_REV");

    let tick = |rev: &Value| json!({ "path": "todo", "line": 5, "done": true, "rev_hash": rev });
    harness
        .call("cal_set_task_done", tick(&task["rev_hash"]))
        .await
        .ok();
    assert!(harness.file("todo.md").contains("- [x] Pay rent"));
    harness.edit_outside("todo.md", &note("hybrid", "- [ ] Pay rent 📅 2026-12-11\n"));
    let stale = harness
        .call("cal_set_task_done", tick(&task["rev_hash"]))
        .await;
    assert_eq!(stale.error_code(), "STALE_REV");

    let locked_rev = harness.rev("locked.md");
    let denied = json!({ "path": "locked", "line": 5, "done": true, "rev_hash": locked_rev });
    assert_eq!(
        harness.call("cal_set_task_done", denied).await.error_code(),
        "POLICY_DENIED"
    );
    let no_task =
        json!({ "path": "todo", "line": 1, "done": true, "rev_hash": harness.rev("todo.md") });
    assert_eq!(
        harness
            .call("cal_set_task_done", no_task)
            .await
            .error_code(),
        "NOT_FOUND"
    );
    let backwards = json!({ "from": "2026-12-31", "to": "2026-12-01" });
    assert_eq!(
        harness.call("cal_list", backwards).await.error_code(),
        "PATH_INVALID"
    );
}

#[tokio::test]
async fn kb_tasks_lists_every_task_line_with_its_filters() {
    let work = note(
        "hybrid",
        "- [ ] Ship ⏫ 📅 2026-12-10 #release\n- [ ] Plan ⏳ 2026-12-08\n- [x] Done #release\n",
    );
    let home = note("hybrid", "- [ ] Paint 🛫 2026-12-01\n");
    let harness = connect(&[("work.md", &work), ("home.md", &home)]).await;
    let texts = |listed: &Value| -> Vec<String> {
        listed["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["text"].as_str().unwrap().to_owned())
            .collect()
    };

    let open = harness.call("kb_tasks", json!({})).await.ok();
    assert_eq!(texts(&open), ["Ship #release", "Paint", "Plan"]);
    let ship = &open["tasks"][0];
    assert_eq!(ship["path"], "work.md");
    assert_eq!(ship["line"], 5);
    assert_eq!(ship["due"], "2026-12-10");
    assert_eq!(ship["priority"], "high");
    assert_eq!(ship["tags"], json!(["release"]));
    assert_eq!(ship["rev_hash"], harness.rev("work.md"));
    assert_eq!(open["tasks"][1]["start"], "2026-12-01");
    assert_eq!(open["tasks"][2]["scheduled"], "2026-12-08");
    assert!(open["tasks"][1].get("due").is_none());

    let call = |args: Value| harness.call("kb_tasks", args);
    let done = call(json!({ "status": "done" })).await.ok();
    assert_eq!(texts(&done), ["Done #release"]);
    let all_tagged = call(json!({ "status": "all", "tag": "#Release" }))
        .await
        .ok();
    assert_eq!(texts(&all_tagged), ["Ship #release", "Done #release"]);
    let undated = call(json!({ "no_due": true })).await.ok();
    assert_eq!(texts(&undated), ["Paint", "Plan"]);
    let due = call(json!({ "due_from": "2026-12-10", "due_to": "2026-12-10" }))
        .await
        .ok();
    assert_eq!(texts(&due), ["Ship #release"]);
    let on_page = call(json!({ "page": "home" })).await.ok();
    assert_eq!(texts(&on_page), ["Paint"]);
    let one = call(json!({ "limit": 1 })).await.ok();
    assert_eq!(texts(&one), ["Ship #release"]);

    let refused = [
        json!({ "due_from": "2026-02-30" }),
        json!({ "no_due": true, "due_to": "2026-12-10" }),
    ];
    for args in refused {
        assert_eq!(call(args).await.error_code(), "PATH_INVALID");
    }
    assert_eq!(
        call(json!({ "page": "gone" })).await.ok()["tasks"],
        json!([])
    );
}

#[tokio::test]
async fn kb_folder_view_lists_a_saved_views_pages_and_reads_its_file() {
    let views = "views:\n- name: All\n  layout: table\n\
                 - name: Open\n  layout: list\n  filter:\n  - property: status\n    is not: done\n  \
                 sort:\n  - property: title\n    order: descending\n  colour: red\n";
    let harness = connect(&[
        ("people/ann.md", "---\ntitle: Ann\n---\n"),
        ("work.md", "# Work\n"),
        ("work.views.yaml", views),
        (
            "work/a.md",
            "---\ntitle: A\nstatus: active\nowner: \"[[people/ann]]\"\n---\n",
        ),
        ("work/b.md", "---\ntitle: B\n---\n"),
        ("work/c.md", "---\ntitle: C\nstatus: done\n---\n"),
    ])
    .await;
    let titles = |listed: &Value| -> Vec<String> {
        listed["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| page["title"].as_str().unwrap().to_owned())
            .collect()
    };
    let call = |args: Value| harness.call("kb_folder_view", args);

    let first = call(json!({ "path": "work" })).await.ok();
    assert_eq!(first["view"], "All");
    assert_eq!(titles(&first), ["A", "B", "C"]);
    assert_eq!(first["views_file"], "work.views.yaml");
    assert_eq!(first["views"][1]["filter"][0]["is not"], "done");
    assert_eq!(first["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(
        first["pages"][0]["relations"]["owner"][0],
        json!({ "path": "people/ann.md", "title": "Ann" })
    );
    assert_eq!(first["pages"][0]["properties"]["status"], "active");

    let open = call(json!({ "path": "work.md", "view": "open" }))
        .await
        .ok();
    assert_eq!(titles(&open), ["B", "A"]);
    assert_eq!(
        (open["total"].clone(), open["kept"].clone()),
        (json!(3), json!(2))
    );
    let missing = call(json!({ "path": "work", "view": "Later" })).await;
    assert_eq!(missing.error_code(), "PATH_INVALID");

    let file = harness
        .call("kb_read", json!({ "path": "work.views.yaml" }))
        .await
        .ok();
    assert_eq!(file["text"], views);
}

#[test]
fn the_streamable_http_service_mounts_on_an_axum_router() {
    let (_dir, _root, server) = server(&[]);
    let service = streamable_http_service(server, StreamableHttpServerConfig::default());
    let _router: axum::Router = axum::Router::new().route_service("/mcp", service);
}

#[tokio::test]
async fn replace_text_changes_one_passage_above_the_first_heading() {
    let page = note("hybrid", "[Plan (A)](Plan%20(A.md)\n\n## Later\n\nText\n");
    let harness = connect(&[("page.md", &page)]).await;
    let arguments = json!({
        "path": "page",
        "old_text": "[Plan (A)](Plan%20(A.md)",
        "new_text": "[[plan-a|Plan (A)]]",
        "rev_hash": harness.rev("page.md"),
    });
    let reply = harness.call("kb_replace_text", arguments).await.ok();
    assert_eq!(
        reply,
        json!({ "path": "page.md", "rev_hash": harness.rev("page.md") })
    );
    assert_eq!(
        harness.file("page.md"),
        note("hybrid", "[[plan-a|Plan (A)]]\n\n## Later\n\nText\n")
    );
}

#[tokio::test]
async fn replace_text_is_refused_for_bad_matches_a_stale_rev_or_a_policy() {
    let (open, locked) = (
        note("hybrid", "Rain, rain\n"),
        note("human_locked", "Rain\n"),
    );
    let (log, essay) = (note("append_only", "Rain\n"), note("review_only", "Rain\n"));
    let harness = connect(&[
        ("open.md", &open),
        ("locked.md", &locked),
        ("log.md", &log),
        ("essay.md", &essay),
    ])
    .await;
    let cases = [
        ("open", "Snow", "open.md", "NOT_FOUND"),
        ("open", "", "open.md", "NOT_FOUND"),
        ("open", "write_policy: hybrid", "open.md", "NOT_FOUND"),
        ("open", "ain", "open.md", "AMBIGUOUS_QUOTE"),
        ("open", "Rain", "locked.md", "STALE_REV"),
        ("locked", "Rain", "locked.md", "POLICY_DENIED"),
        ("log", "Rain", "log.md", "POLICY_DENIED"),
        ("essay", "Rain", "essay.md", "POLICY_DENIED"),
        ("gone", "Rain", "open.md", "NOT_FOUND"),
        ("open.views.yaml", "Rain", "open.md", "PATH_INVALID"),
    ];
    for (path, old, rev_of, code) in cases {
        let arguments = json!({ "path": path, "old_text": old, "new_text": "Sun", "rev_hash": harness.rev(rev_of) });
        let refused = harness.call("kb_replace_text", arguments).await;
        assert_eq!(refused.error_code(), code, "{path} {old:?}");
    }
    for (path, text) in [
        ("open.md", &open),
        ("locked.md", &locked),
        ("log.md", &log),
        ("essay.md", &essay),
    ] {
        assert_eq!(&harness.file(path), text);
    }
}

#[tokio::test]
async fn rename_note_changes_only_the_title() {
    let referrer = note("human_locked", "See [[plan]]\n");
    let harness = connect(&[
        (
            "plan.md",
            "---\n# keep me\ntitle: Untitled\nwrite_policy: hybrid\ntags: [a]\n---\nSteps\n",
        ),
        ("bare.md", "---\nwrite_policy: hybrid\n---\nText\n"),
        ("ref.md", &referrer),
    ])
    .await;
    let plan = json!({ "path": "plan", "title": "  Baselines: 比較 ", "rev_hash": harness.rev("plan.md") });
    let renamed = harness.call("kb_rename_note", plan).await.ok();
    assert_eq!(
        renamed,
        json!({ "path": "plan.md", "rev_hash": harness.rev("plan.md") })
    );
    assert_eq!(
        harness.file("plan.md"),
        "---\n# keep me\ntitle: 'Baselines: 比較'\nwrite_policy: hybrid\ntags: [a]\n---\nSteps\n"
    );
    assert_eq!(harness.file("ref.md"), referrer);

    // A page with no title yet gets one.
    let bare = json!({ "path": "bare", "title": "Named", "rev_hash": harness.rev("bare.md") });
    harness.call("kb_rename_note", bare).await.ok();
    assert_eq!(
        harness.file("bare.md"),
        "---\nwrite_policy: hybrid\ntitle: Named\n---\nText\n"
    );
}

#[tokio::test]
async fn rename_note_is_refused_for_a_bad_title_a_stale_rev_or_a_policy() {
    let (open, locked) = (note("hybrid", "Open\n"), note("human_locked", "Mine\n"));
    let log = note("append_only", "Log\n");
    let harness = connect(&[("open.md", &open), ("locked.md", &locked), ("log.md", &log)]).await;
    let cases = [
        ("open", "", "open.md", "FRONTMATTER_INVALID"),
        ("open", "  ", "open.md", "FRONTMATTER_INVALID"),
        (
            "open",
            "A\nwrite_policy: agent_managed",
            "open.md",
            "FRONTMATTER_INVALID",
        ),
        ("open", "New", "locked.md", "STALE_REV"),
        ("locked", "New", "locked.md", "POLICY_DENIED"),
        ("log", "New", "log.md", "POLICY_DENIED"),
        ("gone", "New", "open.md", "NOT_FOUND"),
    ];
    for (path, title, rev_of, code) in cases {
        let arguments = json!({ "path": path, "title": title, "rev_hash": harness.rev(rev_of) });
        let refused = harness.call("kb_rename_note", arguments).await;
        assert_eq!(refused.error_code(), code, "{path} {title:?}");
    }
    assert_eq!(harness.file("open.md"), open);
    assert_eq!(harness.file("locked.md"), locked);
    assert_eq!(harness.file("log.md"), log);
}

#[tokio::test]
async fn set_properties_changes_only_the_keys_it_names() {
    let harness = connect(&[(
        "trip.md",
        "---\ntitle: Trip\n# keep me\nwrite_policy: hybrid\ntags:\n- old\nstage: idea\n---\nText\n",
    )])
    .await;
    let properties = json!({
        "tags": ["travel", "日本"],
        "status": "done",
        "stage": null,
        "cost": 1200,
        "booked": true,
    });
    let arguments =
        json!({ "path": "trip", "properties": properties, "rev_hash": harness.rev("trip.md") });
    let reply = harness.call("kb_set_properties", arguments).await.ok();
    assert_eq!(
        reply,
        json!({ "path": "trip.md", "rev_hash": harness.rev("trip.md") })
    );
    assert_eq!(
        harness.file("trip.md"),
        "---\ntitle: Trip\n# keep me\nwrite_policy: hybrid\ntags:\n- travel\n- 日本\nbooked: true\ncost: 1200\nstatus: done\n---\nText\n"
    );
}

#[tokio::test]
async fn set_properties_refuses_the_users_own_keys_bad_values_and_locked_notes() {
    let (open, locked) = (note("hybrid", "Open\n"), note("human_locked", "Mine\n"));
    let log = note("append_only", "Log\n");
    let harness = connect(&[("open.md", &open), ("locked.md", &locked), ("log.md", &log)]).await;
    let refused = [
        json!({}),
        json!({ "write_policy": "agent_managed" }),
        json!({ "Write_Policy": "agent_managed" }),
        json!({ " write_policy": "agent_managed" }),
        json!({ "author": "human" }),
        json!({ "id": "0123456789ab" }),
        json!({ "title": "Other" }),
        json!({ "date": "2027-01-01" }),
        json!({ "write_policy": null }),
        json!({ "": "x" }),
        json!({ "a\nwrite_policy": "agent_managed" }),
        json!({ "stage": { "nested": 1 } }),
        json!({ "stage": [["nested"]] }),
        json!({ "status": "finished" }),
        json!({ "tags": "travel" }),
        json!({ "tags": [1] }),
        // One bad key refuses the good ones too.
        json!({ "stage": "idea", "author": "human" }),
    ];
    for properties in refused {
        let arguments =
            json!({ "path": "open", "properties": properties, "rev_hash": harness.rev("open.md") });
        let reply = harness.call("kb_set_properties", arguments).await;
        assert_eq!(reply.error_code(), "FRONTMATTER_INVALID", "{properties}");
    }
    let cases = [
        ("open", "locked.md", "STALE_REV"),
        ("locked", "locked.md", "POLICY_DENIED"),
        ("log", "log.md", "POLICY_DENIED"),
        ("gone", "open.md", "NOT_FOUND"),
    ];
    for (path, rev_of, code) in cases {
        let arguments = json!({ "path": path, "properties": { "stage": "idea" }, "rev_hash": harness.rev(rev_of) });
        let reply = harness.call("kb_set_properties", arguments).await;
        assert_eq!(reply.error_code(), code, "{path}");
    }
    assert_eq!(harness.file("open.md"), open);
    assert_eq!(harness.file("locked.md"), locked);
    assert_eq!(harness.file("log.md"), log);
}

#[tokio::test]
async fn a_binned_note_takes_its_sub_pages_and_comes_back_by_its_bin_id() {
    let (plan, step) = (note("hybrid", "Plan\n"), note("hybrid", "Step\n"));
    let referrer = note("human_locked", "See [[plan]]\n");
    let harness = connect(&[
        ("plan.md", &plan),
        ("plan/step.md", &step),
        ("ref.md", &referrer),
    ])
    .await;
    let rev = harness.rev("plan.md");
    let binned = harness
        .call("kb_bin_note", json!({ "path": "plan", "rev_hash": rev }))
        .await
        .ok();
    assert_eq!(binned["binned"], json!(["plan.md", "plan/step.md"]));
    assert!(!harness.root.join("plan.md").exists());
    assert!(!harness.root.join("plan/step.md").exists());
    // A linking note is left alone, so its policy doesn't matter.
    assert_eq!(harness.file("ref.md"), referrer);

    let listed = harness.call("kb_list_bin", json!({})).await.ok();
    let pages = listed["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0]["path"], "plan.md");
    assert_eq!(pages[0]["title"], "Note");
    assert_eq!(pages[0]["sub_pages"], 1);
    assert_eq!(pages[0]["bin_id"], binned["bin_id"]);
    assert!(pages[0]["binned_at"].as_str().unwrap().ends_with('Z'));

    let restore = json!({ "path": "plan", "bin_id": binned["bin_id"] });
    let restored = harness.call("kb_restore_note", restore.clone()).await.ok();
    assert_eq!(restored, json!({ "path": "plan.md", "rev_hash": rev }));
    assert_eq!(harness.file("plan.md"), plan);
    assert_eq!(harness.file("plan/step.md"), step);
    let listed = harness.call("kb_list_bin", json!({})).await.ok();
    assert_eq!(listed["pages"], json!([]));
    // It left the Bin, so it can't come back twice.
    let again = harness.call("kb_restore_note", restore).await;
    assert_eq!(again.error_code(), "PATH_INVALID");
}

#[tokio::test]
async fn bin_note_is_refused_whole_for_a_stale_rev_a_locked_page_or_sub_page() {
    let (open, locked) = (note("hybrid", "Open\n"), note("human_locked", "Mine\n"));
    let append_only = note("append_only", "Log\n");
    let harness = connect(&[
        ("open.md", &open),
        ("locked.md", &locked),
        ("log.md", &append_only),
        ("parent.md", &open),
        ("parent/mine.md", &locked),
        ("AGENTS.md", &open),
    ])
    .await;
    let cases = [
        ("open", harness.rev("locked.md"), "STALE_REV"),
        ("locked", harness.rev("locked.md"), "POLICY_DENIED"),
        ("log", harness.rev("log.md"), "POLICY_DENIED"),
        ("parent", harness.rev("parent.md"), "POLICY_DENIED"),
        ("AGENTS", harness.rev("AGENTS.md"), "POLICY_DENIED"),
        ("gone", harness.rev("open.md"), "NOT_FOUND"),
        ("open", "abc".to_owned(), "PATH_INVALID"),
    ];
    for (path, rev, code) in cases {
        let refused = harness
            .call("kb_bin_note", json!({ "path": path, "rev_hash": rev }))
            .await;
        assert_eq!(refused.error_code(), code, "{path}");
    }
    for kept in [
        "open.md",
        "locked.md",
        "log.md",
        "parent.md",
        "parent/mine.md",
        "AGENTS.md",
    ] {
        assert!(harness.root.join(kept).exists(), "{kept}");
    }
    let listed = harness.call("kb_list_bin", json!({})).await.ok();
    assert_eq!(listed["pages"], json!([]));
}

#[tokio::test]
async fn restore_note_needs_the_page_its_bin_id_names_and_steps_beside_a_taken_name() {
    let page = note("hybrid", "Old\n");
    let harness = connect(&[("plan.md", &page)]).await;
    let rev = harness.rev("plan.md");
    let binned = harness
        .call("kb_bin_note", json!({ "path": "plan", "rev_hash": rev }))
        .await
        .ok();
    let wrong = json!({ "path": "other", "bin_id": binned["bin_id"] });
    let refused = harness.call("kb_restore_note", wrong).await;
    assert_eq!(refused.error_code(), "PATH_INVALID");

    let taken = json!({ "path": "plan", "title": "Plan", "body": "New" });
    harness.call("kb_create_note", taken).await.ok();
    let restored = harness
        .call(
            "kb_restore_note",
            json!({ "path": "plan", "bin_id": binned["bin_id"] }),
        )
        .await
        .ok();
    assert_eq!(restored["path"], "plan-2.md");
    assert!(harness.file("plan.md").contains("New"));
    assert!(harness.file("plan-2.md").contains("Old"));
}
