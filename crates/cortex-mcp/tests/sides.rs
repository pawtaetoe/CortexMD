// Calls the tools on a host serving two vaults, as the desktop app does with a server
// enabled: Server unprefixed, Local under `@local/` (docs/02 §6, Sides Served).
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cortex_mcp::{
    AgentIdentity, Clock, CortexMcp, HostFuture, LocalMinute, SharedVault, Side, SidesFuture,
    VaultHost, VaultTask,
};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use vault_core::{Actor, ActorKind, RevHash, TextExtractor, Vault, VaultPath};

const DUPLEX_BYTES: usize = 64 * 1024;
const SERVER_KEY: u8 = 0;
const LOCAL_KEY: u8 = 1;

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> LocalMinute {
        LocalMinute {
            date: "2026-12-07".to_owned(),
            time: "09:05".to_owned(),
        }
    }
}

// Two vaults, the Server one first; agents may write to Local only if `local_writable`.
struct TwoSides {
    server: SharedVault,
    local: SharedVault,
    local_writable: bool,
    // `@local/`, or a space's `@<slug>/`.
    prefix: &'static str,
}

impl VaultHost for TwoSides {
    fn sides(&self) -> SidesFuture<'_> {
        let server = Side {
            prefix: String::new(),
            key: SERVER_KEY,
            writable: true,
        };
        let local = Side {
            prefix: self.prefix.to_owned(),
            key: LOCAL_KEY,
            writable: self.local_writable,
        };
        Box::pin(async { vec![server, local] })
    }

    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_> {
        let vault = if side.key == LOCAL_KEY {
            &self.local
        } else {
            &self.server
        };
        vault.run(side, task)
    }
}

struct Harness {
    _dir: TempDir,
    server: PathBuf,
    local: PathBuf,
    client: RunningService<RoleClient, ()>,
}

// A vault at `dir/name` holding `notes`, saved by a human.
fn seeded(dir: &Path, name: &str, notes: &[(&str, &str)]) -> (PathBuf, SharedVault) {
    let root = dir.join(name);
    fs::create_dir(&root).unwrap();
    let cache = dir.join(format!("{name}-cache"));
    let mut vault = Vault::open_with(&root, TextExtractor::Disabled, &cache).unwrap();
    let human = Actor::new("me", ActorKind::Human);
    for (path, text) in notes {
        let path = VaultPath::parse(path).unwrap();
        vault.save(&path, text.as_bytes(), None, &human).unwrap();
    }
    (root, SharedVault::new(vault))
}

async fn connect(server_notes: &[(&str, &str)], local_notes: &[(&str, &str)]) -> Harness {
    connect_with(server_notes, local_notes, true).await
}

async fn connect_with(
    server_notes: &[(&str, &str)],
    local_notes: &[(&str, &str)],
    local_writable: bool,
) -> Harness {
    serve(server_notes, local_notes, local_writable, "@local/").await
}

// The second vault served as the space `team`, as the server's endpoint serves one.
async fn connect_space(server_notes: &[(&str, &str)], space_notes: &[(&str, &str)]) -> Harness {
    serve(server_notes, space_notes, true, "@team/").await
}

async fn serve(
    server_notes: &[(&str, &str)],
    local_notes: &[(&str, &str)],
    local_writable: bool,
    prefix: &'static str,
) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let (server, server_vault) = seeded(dir.path(), "server", server_notes);
    let (local, local_vault) = seeded(dir.path(), "local", local_notes);
    let host = TwoSides {
        server: server_vault,
        local: local_vault,
        local_writable,
        prefix,
    };
    let identity = AgentIdentity {
        user: "me".to_owned(),
        device_id: "laptop".to_owned(),
    };
    let tools = CortexMcp::new(Arc::new(host), identity, Arc::new(FixedClock));
    let (server_end, client_end) = tokio::io::duplex(DUPLEX_BYTES);
    tokio::spawn(async move {
        if let Ok(running) = tools.serve(server_end).await {
            let _ = running.waiting().await;
        }
    });
    Harness {
        _dir: dir,
        server,
        local,
        client: ().serve(client_end).await.unwrap(),
    }
}

impl Harness {
    // The tool's reply: whether it is an error, and its text.
    async fn call(&self, tool: &str, arguments: Value) -> (bool, String) {
        let arguments = arguments.as_object().unwrap().clone();
        let params = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
        let result = self.client.call_tool(params).await.unwrap();
        let text = result.content[0].as_text().unwrap().text.clone();
        (result.is_error == Some(true), text)
    }

    async fn ok(&self, tool: &str, arguments: Value) -> Value {
        let (failed, text) = self.call(tool, arguments).await;
        assert!(!failed, "{text}");
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }

    async fn error_code(&self, tool: &str, arguments: Value) -> String {
        let (failed, text) = self.call(tool, arguments).await;
        assert!(failed, "expected an error: {text}");
        let body: Value = serde_json::from_str(&text).unwrap();
        body["code"].as_str().unwrap().to_owned()
    }
}

fn rev(root: &Path, path: &str) -> String {
    RevHash::of(&fs::read(root.join(path)).unwrap())
        .as_str()
        .to_owned()
}

#[tokio::test]
async fn a_prefix_picks_the_side_and_replies_name_it() {
    let server_plan = "# Shared plan\n";
    let local_plan = "# Private plan\n";
    let harness = connect(
        &[("plan.md", server_plan)],
        &[("plan.md", local_plan), ("ref.md", "See [[plan]]\n")],
    )
    .await;

    let read = harness.ok("kb_read", json!({ "path": "plan" })).await;
    assert_eq!(
        (read["path"].as_str(), read["text"].as_str()),
        (Some("plan.md"), Some(server_plan))
    );
    let read = harness
        .ok("kb_read", json!({ "path": "@local/plan" }))
        .await;
    assert_eq!(
        (read["path"].as_str(), read["text"].as_str()),
        (Some("@local/plan.md"), Some(local_plan)),
    );

    let outline = harness
        .ok("kb_outline", json!({ "path": "@local/plan" }))
        .await;
    assert_eq!(outline["path"], "@local/plan.md");
    assert_eq!(outline["backlinks"][0]["path"], "@local/ref.md");
}

#[tokio::test]
async fn search_spans_both_sides_taking_turns() {
    let harness = connect(
        &[("alpha.md", "comet tail\n"), ("beta.md", "comet dust\n")],
        &[("gamma.md", "comet ice\n")],
    )
    .await;

    let hits = harness.ok("kb_search", json!({ "query": "comet" })).await;
    let mut paths: Vec<&str> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths.len(), 3);
    // Server's first hit, then Local's, then Server's second.
    assert_eq!(paths[1], "@local/gamma.md");
    paths.sort_unstable();
    assert_eq!(paths, ["@local/gamma.md", "alpha.md", "beta.md"]);

    let hits = harness
        .ok("kb_search", json!({ "query": "comet", "limit": 2 }))
        .await;
    assert_eq!(hits.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn writes_under_local_go_to_local_and_the_rest_to_server() {
    let page = "---\ntitle: Diary\nwrite_policy: hybrid\n---\n## Today\n\nRain.\n";
    let harness = connect(&[], &[("diary.md", page)]).await;

    let created = harness
        .ok(
            "kb_create_note",
            json!({ "path": "@local/ideas", "title": "Ideas", "body": "One.\n" }),
        )
        .await;
    assert_eq!(created["path"], "@local/ideas.md");
    assert!(harness.local.join("ideas.md").exists());
    assert!(!harness.server.join("ideas.md").exists());

    let patched = harness
        .ok(
            "kb_patch_section",
            json!({
                "path": "@local/diary",
                "heading": "Today",
                "content": "Sun.\n",
                "rev_hash": rev(&harness.local, "diary.md"),
                "mode": "append",
            }),
        )
        .await;
    assert_eq!(patched["path"], "@local/diary.md");
    assert!(
        fs::read_to_string(harness.local.join("diary.md"))
            .unwrap()
            .contains("Sun.")
    );

    // A capture names no path: it goes to the first side, Server, where it syncs.
    let captured = harness
        .ok("kb_capture", json!({ "text": "Call Sam" }))
        .await;
    assert_eq!(captured["path"], "inbox/2026-12-07.md");
    assert!(harness.server.join("inbox/2026-12-07.md").exists());
    assert!(!harness.local.join("inbox").exists());
}

#[tokio::test]
async fn a_stale_local_edit_names_the_prefixed_path() {
    let page = "---\ntitle: Diary\nwrite_policy: hybrid\n---\n## Today\n";
    let harness = connect(&[], &[("diary.md", page)]).await;
    let (failed, text) = harness
        .call(
            "kb_patch_section",
            json!({
                "path": "@local/diary",
                "heading": "Today",
                "content": "Sun.\n",
                "rev_hash": RevHash::of(b"old").as_str(),
                "mode": "append",
            }),
        )
        .await;
    assert!(failed);
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["code"], "STALE_REV");
    assert_eq!(body["path"], "@local/diary.md");
}

#[tokio::test]
async fn a_review_lands_on_its_sides_note_and_names_it_prefixed() {
    let essay = "---\ntitle: Essay\nwrite_policy: review_only\n---\nRain falls. Rain stops.\n";
    let harness = connect(&[("essay.md", essay)], &[("essay.md", essay)]).await;
    let review = |rev: String, quote: &str| {
        json!({
            "path": "@local/essay",
            "rev_hash": rev,
            "mode": "comment_only",
            "annotations": [{ "quote": quote, "comment": "Why?" }],
        })
    };
    let reviewed = harness
        .ok(
            "kb_review_note",
            review(rev(&harness.local, "essay.md"), "falls"),
        )
        .await;
    assert_eq!(reviewed["path"], "@local/essay.md");
    let local = fs::read_to_string(harness.local.join("essay.md")).unwrap();
    assert!(local.contains("Rain <mark data-c=\"c1\">falls</mark>."));
    assert_eq!(
        fs::read_to_string(harness.server.join("essay.md")).unwrap(),
        essay
    );

    let (failed, text) = harness
        .call(
            "kb_review_note",
            review(rev(&harness.local, "essay.md"), "Rain"),
        )
        .await;
    assert!(failed);
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["code"], "AMBIGUOUS_QUOTE");
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("@local/essay.md")
    );
}

#[tokio::test]
async fn a_bad_prefix_or_a_move_across_sides_is_path_invalid() {
    let page = "---\ntitle: Diary\nwrite_policy: hybrid\n---\nRain.\n";
    let harness = connect(&[], &[("diary.md", page)]).await;
    for path in ["@team/diary", "@localdiary", "@shared/x/diary"] {
        let code = harness.error_code("kb_read", json!({ "path": path })).await;
        assert_eq!(code, "PATH_INVALID", "{path}");
    }
    let code = harness
        .error_code(
            "kb_create_note",
            json!({ "path": "@team/ideas", "title": "Ideas", "body": "" }),
        )
        .await;
    assert_eq!(code, "PATH_INVALID");

    let moved = json!({
        "path": "@local/diary",
        "new_path": "diary",
        "rev_hash": rev(&harness.local, "diary.md"),
    });
    assert_eq!(
        harness.error_code("kb_move_note", moved).await,
        "PATH_INVALID"
    );
    assert!(harness.local.join("diary.md").exists());

    let moved = json!({
        "path": "@local/diary",
        "new_path": "@local/journal",
        "rev_hash": rev(&harness.local, "diary.md"),
    });
    let reply = harness.ok("kb_move_note", moved).await;
    assert_eq!(
        reply["moved"],
        json!([{ "from": "@local/diary.md", "to": "@local/journal.md" }]),
    );
}

#[tokio::test]
async fn the_project_note_decides_the_side_of_a_briefing_and_a_session_log() {
    let project = "---\ntitle: Garden\nwrite_policy: hybrid\n---\n- [decision] Raised beds\n";
    let harness = connect(&[], &[("projects/garden.md", project)]).await;

    let session = json!({ "project": "garden", "summary": "Planted." });
    let logged = harness.ok("kb_log_session", session).await;
    assert_eq!(logged["project"], "@local/projects/garden.md");
    assert_eq!(
        logged["handoff"],
        "@local/handoffs/2026-12-07-0905-garden-laptop.md"
    );
    assert!(!harness.server.join("handoffs").exists());

    let briefing = harness
        .ok("kb_briefing", json!({ "project": "garden" }))
        .await;
    let briefing = briefing.as_str().unwrap();
    assert!(
        briefing.contains("path: @local/projects/garden.md · "),
        "{briefing}"
    );
    assert!(briefing.contains("### @local/handoffs/2026-12-07-0905-garden-laptop.md\n"));

    let missing = json!({ "project": "orchard" });
    assert_eq!(
        harness.error_code("kb_briefing", missing).await,
        "NOT_FOUND"
    );
}

#[tokio::test]
async fn the_calendar_spans_both_sides() {
    let event = |title: &str| format!("---\ntitle: {title}\ndate: 2026-12-08\n---\n");
    let harness = connect(
        &[("launch.md", &event("Launch"))],
        &[("dentist.md", &event("Dentist"))],
    )
    .await;
    let range = json!({ "from": "2026-12-01", "to": "2026-12-31" });
    let listed = harness.ok("cal_list", range).await;
    let paths: Vec<&str> = listed["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["@local/dentist.md", "launch.md"]);
}

#[tokio::test]
async fn calendar_across_sides_lists_by_day() {
    let event = |title: &str, date: &str, time: &str| {
        format!("---\ntitle: {title}\ndate: {date}\n{time}---\n")
    };
    let harness = connect(
        &[
            ("launch.md", &event("Launch", "2026-12-20", "")),
            (
                "review.md",
                &event("Review", "2026-12-08", "time: \"10:00\"\n"),
            ),
            ("ship.md", "- [ ] Ship 📅 2026-12-20\n"),
        ],
        &[
            ("dentist.md", &event("Dentist", "2026-12-08", "")),
            ("gym.md", &event("Gym", "2026-12-12", "")),
            ("book.md", "- [ ] Book 📅 2026-12-09\n"),
        ],
    )
    .await;
    let range = json!({ "from": "2026-12-01", "to": "2026-12-31" });
    let listed = harness.ok("cal_list", range).await;
    let paths = |key: &str| -> Vec<String> {
        listed[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        paths("events"),
        [
            "@local/dentist.md",
            "review.md",
            "@local/gym.md",
            "launch.md"
        ],
    );
    assert_eq!(paths("tasks"), ["@local/book.md", "ship.md"]);
}

#[tokio::test]
async fn tasks_span_both_sides_and_a_page_keeps_to_its_own() {
    let harness = connect(
        &[("launch.md", "- [ ] Ship\n")],
        &[("dentist.md", "- [ ] Book\n")],
    )
    .await;
    let paths = |listed: &Value| -> Vec<String> {
        listed["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["path"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = harness.ok("kb_tasks", json!({})).await;
    assert_eq!(paths(&all), ["@local/dentist.md", "launch.md"]);
    let local = harness
        .ok("kb_tasks", json!({ "page": "@local/dentist" }))
        .await;
    assert_eq!(paths(&local), ["@local/dentist.md"]);
}

#[tokio::test]
async fn tasks_across_sides_list_by_due_day_before_the_limit() {
    let harness = connect(
        &[(
            "launch.md",
            "- [ ] Ship 📅 2026-12-20\n- [ ] Plan 📅 2026-12-15\n",
        )],
        &[("dentist.md", "- [ ] Book 📅 2026-12-10\n")],
    )
    .await;
    let texts = |listed: &Value| -> Vec<String> {
        listed["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["text"].as_str().unwrap().to_owned())
            .collect()
    };
    let first = harness.ok("kb_tasks", json!({ "limit": 1 })).await;
    assert_eq!(first["tasks"][0]["path"], "@local/dentist.md");
    assert_eq!(texts(&first), ["Book"]);
    let all = harness.ok("kb_tasks", json!({})).await;
    assert_eq!(texts(&all), ["Book", "Plan", "Ship"]);
}

#[tokio::test]
async fn search_keeps_to_the_space_it_names() {
    let harness = connect(
        &[("alpha.md", "comet tail\n")],
        &[("gamma.md", "comet ice\n")],
    )
    .await;
    let hits = harness
        .ok("kb_search", json!({ "query": "comet", "space": "local" }))
        .await;
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["path"], "@local/gamma.md");
    assert_eq!(
        harness
            .error_code("kb_search", json!({ "query": "comet", "space": "team" }))
            .await,
        "PATH_INVALID",
    );
}

#[tokio::test]
async fn a_move_in_a_space_is_followed_by_links_into_it_from_the_personal_vault() {
    // Agents may move and relink only notes that allow it.
    let open = |body: &str| format!("---\nwrite_policy: hybrid\n---\n{body}");
    let log = open("[[@team/plan]] [[@team/plan/step|Step]] [[plan]]\n");
    let (plan, step) = (open("Plan\n"), open("Step\n"));
    let harness = connect_space(
        &[("log.md", &log)],
        &[("plan.md", &plan), ("plan/step.md", &step)],
    )
    .await;
    let moved = json!({
        "path": "@team/plan",
        "new_path": "@team/done/plan",
        "rev_hash": rev(&harness.local, "plan.md"),
    });
    harness.ok("kb_move_note", moved).await;
    assert!(harness.local.join("done/plan/step.md").exists());
    let linked = open("[[@team/done/plan]] [[@team/done/plan/step|Step]] [[plan]]\n");
    assert_eq!(
        fs::read_to_string(harness.server.join("log.md")).unwrap(),
        linked
    );

    // A move in the personal vault leaves links into the space as they are.
    let moved = json!({
        "path": "log",
        "new_path": "notes/log",
        "rev_hash": rev(&harness.server, "log.md"),
    });
    harness.ok("kb_move_note", moved).await;
    assert_eq!(
        fs::read_to_string(harness.server.join("notes/log.md")).unwrap(),
        linked
    );
}

#[tokio::test]
async fn a_read_only_side_is_read_but_every_write_is_refused() {
    let page = "---\ntitle: Diary\nwrite_policy: hybrid\n---\n## Today\n\nRain.\n";
    let project = "---\ntitle: Garden\nwrite_policy: hybrid\n---\n- [decision] Raised beds\n";
    let harness = connect_with(
        &[],
        &[("diary.md", page), ("projects/garden.md", project)],
        false,
    )
    .await;
    let read = harness
        .ok("kb_read", json!({ "path": "@local/diary" }))
        .await;
    assert_eq!(read["text"], page);
    let hits = harness.ok("kb_search", json!({ "query": "rain" })).await;
    assert_eq!(hits[0]["path"], "@local/diary.md");

    let diary_rev = rev(&harness.local, "diary.md");
    let writes = [
        (
            "kb_create_note",
            json!({ "path": "@local/ideas", "title": "Ideas", "body": "" }),
        ),
        (
            "kb_patch_section",
            json!({
                "path": "@local/diary",
                "heading": "Today",
                "content": "Sun.\n",
                "rev_hash": diary_rev,
                "mode": "append",
            }),
        ),
        (
            "kb_move_note",
            json!({ "path": "@local/diary", "new_path": "@local/journal", "rev_hash": diary_rev }),
        ),
        (
            "kb_rename_note",
            json!({ "path": "@local/diary", "title": "Journal", "rev_hash": diary_rev }),
        ),
        (
            "kb_replace_text",
            json!({ "path": "@local/diary", "old_text": "Today", "new_text": "Now", "rev_hash": diary_rev }),
        ),
        (
            "kb_set_properties",
            json!({ "path": "@local/diary", "properties": { "tags": ["a"] }, "rev_hash": diary_rev }),
        ),
        (
            "kb_bin_note",
            json!({ "path": "@local/diary", "rev_hash": diary_rev }),
        ),
        (
            "kb_restore_note",
            json!({ "path": "@local/diary", "bin_id": 1 }),
        ),
        (
            "cal_create_event",
            json!({ "path": "@local/launch", "title": "Launch", "date": "2026-12-08" }),
        ),
        (
            "kb_log_session",
            json!({ "project": "garden", "summary": "Planted." }),
        ),
    ];
    for (tool, arguments) in writes {
        let (failed, text) = harness.call(tool, arguments).await;
        assert!(failed, "{tool}: {text}");
        let body: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(body["code"], "POLICY_DENIED", "{tool}");
        assert_eq!(body["side"], "@local/", "{tool}");
    }
    assert_eq!(
        fs::read_to_string(harness.local.join("diary.md")).unwrap(),
        page
    );
    assert!(!harness.local.join("ideas.md").exists());
    assert!(!harness.local.join("handoffs").exists());

    // The writable side still takes writes.
    let created = harness
        .ok(
            "kb_create_note",
            json!({ "path": "ideas", "title": "Ideas", "body": "" }),
        )
        .await;
    assert_eq!(created["path"], "ideas.md");
}

#[tokio::test]
async fn each_side_has_its_own_bin_and_a_bin_id_only_works_on_its_side() {
    let page = "---\ntitle: Plan\nwrite_policy: hybrid\n---\nSteps.\n";
    let harness = connect_space(&[("plan.md", page)], &[("plan.md", page)]).await;
    let bin = |path: &str, rev: String| json!({ "path": path, "rev_hash": rev });
    let team = bin("@team/plan", rev(&harness.local, "plan.md"));
    let binned = harness.ok("kb_bin_note", team).await;
    assert_eq!(binned["binned"], json!(["@team/plan.md"]));
    assert!(harness.server.join("plan.md").exists());

    let listed = harness.ok("kb_list_bin", json!({})).await;
    assert_eq!(listed["pages"].as_array().unwrap().len(), 1);
    assert_eq!(listed["pages"][0]["path"], "@team/plan.md");

    let elsewhere = json!({ "path": "plan", "bin_id": binned["bin_id"] });
    let code = harness.error_code("kb_restore_note", elsewhere).await;
    assert_eq!(code, "PATH_INVALID");
    let home = json!({ "path": "@team/plan", "bin_id": binned["bin_id"] });
    let restored = harness.ok("kb_restore_note", home).await;
    assert_eq!(restored["path"], "@team/plan.md");
    assert!(harness.local.join("plan.md").exists());
}

#[tokio::test]
async fn a_page_shared_with_the_user_keeps_its_title_but_its_sub_pages_can_be_renamed() {
    let page = "---\ntitle: Acme\nwrite_policy: hybrid\n---\nText.\n";
    let shared = [("acme.md", page), ("acme/plan.md", page)];
    let harness = serve(&[], &shared, true, "@shared/acme/").await;
    let root = json!({
        "path": "@shared/acme/acme",
        "title": "Mine",
        "rev_hash": rev(&harness.local, "acme.md"),
    });
    let code = harness.error_code("kb_rename_note", root).await;
    assert_eq!(code, "PATH_INVALID");
    assert_eq!(
        fs::read_to_string(harness.local.join("acme.md")).unwrap(),
        page
    );

    let sub_page = json!({
        "path": "@shared/acme/acme/plan",
        "title": "Plan",
        "rev_hash": rev(&harness.local, "acme/plan.md"),
    });
    harness.ok("kb_rename_note", sub_page).await;
    assert_eq!(
        fs::read_to_string(harness.local.join("acme/plan.md")).unwrap(),
        "---\ntitle: Plan\nwrite_policy: hybrid\n---\nText.\n"
    );
}

#[tokio::test]
async fn a_page_shared_with_the_user_stays_but_its_sub_pages_can_be_binned() {
    let page = "---\ntitle: Acme\nwrite_policy: hybrid\n---\nText.\n";
    let shared = [("acme.md", page), ("acme/plan.md", page)];
    let harness = serve(&[], &shared, true, "@shared/acme/").await;
    let root = json!({
        "path": "@shared/acme/acme",
        "rev_hash": rev(&harness.local, "acme.md"),
    });
    let code = harness.error_code("kb_bin_note", root).await;
    assert_eq!(code, "PATH_INVALID");
    assert!(harness.local.join("acme.md").exists());

    let sub_page = json!({
        "path": "@shared/acme/acme/plan",
        "rev_hash": rev(&harness.local, "acme/plan.md"),
    });
    let binned = harness.ok("kb_bin_note", sub_page).await;
    assert_eq!(binned["binned"], json!(["@shared/acme/acme/plan.md"]));
}
