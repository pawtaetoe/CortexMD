mod common;

use common::{answer, issue, open, push, repo, seeded};
use github_sync::{
    BoardScope, Error, FixtureApi, IssueState, Mirror, Origin, RepoName, StateFilter,
};
use serde_json::{Value, json};

fn titles(mirror: &Mirror, state: StateFilter) -> Vec<String> {
    let issues = mirror.list_issues(&[repo()], state, None, 10).unwrap();
    issues.into_iter().map(|issue| issue.title).collect()
}

#[test]
fn a_first_refresh_mirrors_issues_comments_and_project_items() {
    let (_dir, mirror, api) = seeded();
    assert_eq!(api.requests().len(), 4);
    assert_eq!(titles(&mirror, StateFilter::All), ["Second", "First"]);
    assert_eq!(titles(&mirror, StateFilter::Open), ["First"]);
    assert_eq!(titles(&mirror, StateFilter::Closed), ["Second"]);
    let labelled = mirror
        .list_issues(&[repo()], StateFilter::All, Some("BUG"), 10)
        .unwrap();
    assert_eq!(labelled.len(), 1);
    assert_eq!(
        mirror
            .list_issues(&[repo()], StateFilter::All, None, 1)
            .unwrap()
            .len(),
        1,
    );

    let first = mirror.issue(&issue("o/r#1")).unwrap();
    assert_eq!(first.body, "One");
    assert_eq!(first.milestone.as_deref(), Some("v1"));
    assert_eq!(first.issue_type.as_deref(), Some("Bug"));
    assert_eq!(first.summary.assignees, ["o"]);
    assert_eq!(first.comments.len(), 1);
    assert_eq!(first.comments[0].body, "Looks right");
    assert_eq!(first.statuses.len(), 1);
    assert_eq!(
        (
            first.statuses[0].project.as_str(),
            first.statuses[0].status.as_str()
        ),
        ("Roadmap", "Todo"),
    );
    assert_eq!(first.sub_issues.len(), 1);
    assert_eq!(first.sub_issues[0].state, IssueState::Closed);
    let second = mirror.issue(&issue("o/r#2")).unwrap();
    assert_eq!(second.parent, Some(issue("o/r#1")));

    let brief = mirror.brief(&issue("o/r#1")).unwrap().unwrap();
    assert_eq!(
        (brief.title.as_str(), brief.state),
        ("First", IssueState::Open)
    );
    assert_eq!(mirror.brief(&issue("o/r#99")).unwrap(), None);
    assert!(matches!(
        mirror.issue(&issue("o/r#99")),
        Err(Error::NotFound(_)),
    ));

    assert_eq!(mirror.repos().unwrap(), [repo()]);
    // The closed project is left out.
    let projects = mirror.projects(&[repo()]).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].title, "Roadmap");
    assert_eq!(projects[0].status_options, ["Todo", "Done"]);
    assert!(mirror.capabilities().unwrap().status_moves);
}

#[test]
fn boards_group_by_status_or_by_label() {
    let (_dir, mirror, _api) = seeded();
    let board = mirror.board(BoardScope::Project("P_1")).unwrap();
    let columns: Vec<(Option<&str>, Vec<String>)> = board
        .columns
        .iter()
        .map(|column| {
            let numbers = column.issues.iter().map(|i| i.issue.to_string()).collect();
            (column.name.as_deref(), numbers)
        })
        .collect();
    // The draft item holds no issue, so no column shows it.
    assert_eq!(
        columns,
        vec![
            (Some("Todo"), vec!["o/r#1".to_owned()]),
            (Some("Done"), vec![]),
            (None, vec![]),
        ],
    );

    // A repository's board holds open issues only.
    let board = mirror.board(BoardScope::Repos(&[repo()])).unwrap();
    let sizes: Vec<(Option<&str>, usize)> = board
        .columns
        .iter()
        .map(|column| (column.name.as_deref(), column.issues.len()))
        .collect();
    assert_eq!(sizes, vec![(Some("bug"), 1), (Some("docs"), 0), (None, 0)]);
}

#[test]
fn reads_scoped_to_several_repositories_take_each_once_and_none_reads_nothing() {
    let (dir, mirror, _api) = seeded();
    // A second repository `o/two`: open #5 labelled "BUG", linked to Roadmap too.
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.execute_batch(
        "INSERT INTO issues (repo, number, title, body, state, labels, assignees, created_at,
             updated_at)
         VALUES ('o/two', '5', 'Fifth', '', 'open', '[\"BUG\"]', '[]', '2999-01-01T00:00:00Z',
             '2999-01-01T00:00:00Z');
         INSERT INTO labels (repo, name, color) VALUES ('o/two', 'BUG', 'f00');
         INSERT INTO project_repos (project_id, repo) VALUES ('P_1', 'o/two');",
    )
    .unwrap();
    let two = RepoName::parse("o/two").unwrap();
    let both = [repo(), two.clone()];

    let issues = mirror
        .list_issues(&both, StateFilter::All, None, 10)
        .unwrap();
    let refs: Vec<String> = issues.iter().map(|i| i.issue.to_string()).collect();
    assert_eq!(refs, ["o/two#5", "o/r#2", "o/r#1"]);
    let only_two = mirror.list_issues(std::slice::from_ref(&two), StateFilter::All, None, 10);
    assert_eq!(only_two.unwrap().len(), 1);

    let titles: Vec<String> = mirror
        .projects(&both)
        .unwrap()
        .into_iter()
        .map(|project| project.title)
        .collect();
    assert_eq!(titles, ["Roadmap"]);
    assert_eq!(mirror.projects(&[two]).unwrap().len(), 1);

    // "bug" and "BUG" are one column holding both repositories' issues.
    let board = mirror.board(BoardScope::Repos(&both)).unwrap();
    let columns: Vec<(Option<&str>, usize)> = board
        .columns
        .iter()
        .map(|column| (column.name.as_deref(), column.issues.len()))
        .collect();
    assert_eq!(
        columns,
        vec![(Some("BUG"), 2), (Some("docs"), 0), (None, 0)]
    );

    assert!(
        mirror
            .list_issues(&[], StateFilter::All, None, 10)
            .unwrap()
            .is_empty()
    );
    assert!(mirror.projects(&[]).unwrap().is_empty());
    assert!(
        mirror
            .board(BoardScope::Repos(&[]))
            .unwrap()
            .columns
            .is_empty()
    );
}

#[test]
fn the_next_refresh_asks_only_for_issues_updated_since_and_writes_only_changed_items() {
    let (_dir, mut mirror, api) = seeded();
    push(&api, "repo_meta", &[]);
    push(&api, "refresh_again", &[]);
    let report = mirror.refresh(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!((report.issues, report.items), (1, 1));
    assert_eq!(api.pending(), 0);

    assert_eq!(
        titles(&mirror, StateFilter::Open),
        ["Second, reopened", "First"]
    );
    // PI_1's change is no newer than the cursor, so it isn't written.
    let first = mirror.issue(&issue("o/r#1")).unwrap();
    assert_eq!(first.statuses[0].status, "Todo");
    let second = mirror.issue(&issue("o/r#2")).unwrap();
    assert_eq!(second.statuses[0].status, "Done");
}

// An issue listing with nothing updated since the cursor.
fn no_new_issues(api: &FixtureApi) {
    let issues = json!({ "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [] });
    let body = json!({ "data": { "repository": { "issues": issues } } });
    answer(api, "POST", "/graphql", 200, body);
}

// Queues one page of project `id`'s items.
fn items(api: &FixtureApi, id: &str, nodes: Value) {
    let page = json!({ "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes });
    let body = json!({ "data": { "node": { "items": page } } });
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query ProjectItems", format!("\"id\":\"{id}\"")],
        "response": { "status": 200, "body": body },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

// Queues `repo_meta.json` with a further page after its first of labels, milestones and
// projects, each with the cursor "<list>-1".
fn meta_with_more_pages(api: &FixtureApi) {
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/repo_meta.json");
    let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let repository = &mut meta[0]["response"]["body"]["data"]["repository"];
    for list in ["labels", "milestones", "projectsV2"] {
        repository[list]["pageInfo"] =
            json!({ "hasNextPage": true, "endCursor": format!("{list}-1") });
    }
    api.push_json(&meta.to_string()).unwrap();
}

// Queues the last page of `list`, asked for by `query` after the cursor "<list>-1".
fn last_page(api: &FixtureApi, query: &str, list: &str, nodes: Value) {
    let page = json!({ "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes });
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": [format!("query {query}"), format!("\"after\":\"{list}-1\"")],
        "response": { "status": 200, "body": { "data": { "repository": { list: page } } } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

fn label_names(mirror: &Mirror) -> Vec<String> {
    let labels = mirror.labels(&repo()).unwrap();
    labels.into_iter().map(|label| label.name).collect()
}

fn project_titles(mirror: &Mirror) -> Vec<String> {
    let projects = mirror.projects(&[repo()]).unwrap();
    projects.into_iter().map(|project| project.title).collect()
}

#[test]
fn an_item_changed_in_the_same_second_as_the_cursor_is_written() {
    let (_dir, mut mirror, api) = seeded();
    // The cursor is PI_draft's 10:06:00; PI_1 moved to Done within that second.
    let moved = json!([
        {
            "id": "PI_1",
            "updatedAt": "2026-12-01T10:06:00Z",
            "content": { "number": 1, "repository": { "nameWithOwner": "o/r" } },
            "fieldValues": { "nodes": [{ "name": "Done", "field": { "id": "F_status" } }] },
        },
        { "id": "PI_draft", "updatedAt": "2026-12-01T10:06:00Z", "content": {}, "fieldValues": { "nodes": [] } },
    ]);
    for _ in 0..2 {
        push(&api, "repo_meta", &[]);
        no_new_issues(&api);
        items(&api, "P_1", moved.clone());
        let report = mirror.refresh(&[repo()]).unwrap();
        assert!(report.failed.is_empty(), "{report:?}");
        // Both items sit at the cursor, so each run writes them again and then stops.
        assert_eq!((report.issues, report.items), (0, 2));
        assert_eq!(api.pending(), 0);
        let first = mirror.issue(&issue("o/r#1")).unwrap();
        assert_eq!(first.statuses[0].status, "Done");
    }
}

#[test]
fn labels_milestones_and_projects_past_the_first_page_are_all_mirrored() {
    let api = FixtureApi::new();
    let (dir, mut mirror) = open(&api);
    meta_with_more_pages(&api);
    last_page(
        &api,
        "RepoLabels",
        "labels",
        json!([{ "name": "wontfix", "color": "ffffff" }]),
    );
    last_page(
        &api,
        "RepoMilestones",
        "milestones",
        json!([{ "number": 2, "title": "v2", "state": "OPEN" }]),
    );
    last_page(
        &api,
        "RepoProjects",
        "projectsV2",
        json!([{
            "id": "P_2",
            "number": 3,
            "title": "Ops",
            "closed": false,
            "viewerCanUpdate": true,
            "owner": { "login": "o" },
            "fields": { "nodes": [] },
        }]),
    );
    push(&api, "issues_first", &[]);
    push(&api, "items_first", &[]);
    items(&api, "P_2", json!([]));
    let report = mirror.refresh(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(api.pending(), 0);

    assert_eq!(label_names(&mirror), ["bug", "docs", "wontfix"]);
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    let mut select = conn
        .prepare("SELECT title FROM milestones WHERE repo = 'o/r' ORDER BY number")
        .unwrap();
    let milestones: Vec<String> = select
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(milestones, ["v1", "v2"]);
    assert_eq!(project_titles(&mirror), ["Ops", "Roadmap"]);
}

#[test]
fn a_later_page_that_fails_keeps_the_mirrored_labels_milestones_and_projects() {
    let (_dir, mut mirror, api) = seeded();
    meta_with_more_pages(&api);
    api.push_json(
        r#"[{"method": "POST", "path": "/graphql", "body_contains": ["query RepoLabels"],
            "network_error": "timed out"}]"#,
    )
    .unwrap();
    let report = mirror.refresh(&[repo()]).unwrap();
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(api.pending(), 0);
    assert_eq!(label_names(&mirror), ["bug", "docs"]);
    assert_eq!(project_titles(&mirror), ["Roadmap"]);
    let first = mirror.issue(&issue("o/r#1")).unwrap();
    assert_eq!(first.milestone.as_deref(), Some("v1"));
}

#[test]
fn a_rate_limit_stops_refresh_and_holds_every_request_until_it_lifts() {
    let api = FixtureApi::new();
    let (_dir, mut mirror) = open(&api);
    api.push_json(
        r#"[{"method": "POST", "path": "/graphql", "body_contains": ["query RepoMeta"],
            "response": {"status": 403, "retry_after": 120,
                "body": {"message": "You have exceeded a secondary rate limit."}}}]"#,
    )
    .unwrap();
    let report = mirror.refresh(&[repo(), repo()]).unwrap();
    assert_eq!(report.failed.len(), 2);
    assert!(
        report.failed[0].1.to_string().contains("rate limit"),
        "{report:?}"
    );
    // The second repo was held without sending anything.
    assert_eq!(api.requests().len(), 1);

    // Still held on the next run; an empty recording would panic on any request.
    let report = mirror.refresh(&[repo()]).unwrap();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(api.requests().len(), 1);
}

#[test]
fn a_classic_token_without_the_project_scope_cant_move_status() {
    let api = FixtureApi::new();
    let (_dir, mut mirror) = open(&api);
    let meta = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/repo_meta.json"),
    )
    .unwrap();
    api.push_json(&meta.replace("repo, project", "repo, read:project"))
        .unwrap();
    push(&api, "issues_first", &[]);
    push(&api, "items_first", &[]);
    mirror.refresh(&[repo()]).unwrap();
    assert!(!mirror.capabilities().unwrap().status_moves);
}

#[test]
fn without_a_token_reads_and_queued_writes_work_but_nothing_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let mut mirror = Mirror::open(&dir.path().join("github.db"), None).unwrap();
    assert!(matches!(mirror.refresh(&[repo()]), Err(Error::NoToken)));
    let draft = github_sync::IssueDraft {
        title: "Offline".to_owned(),
        ..Default::default()
    };
    let queued = mirror.create_issue(&repo(), &draft, Origin::Human).unwrap();
    assert!(queued.target.number.is_local());
    assert_eq!(titles(&mirror, StateFilter::Open), ["Offline"]);
    assert!(!mirror.capabilities().unwrap().status_moves);
}

// Queues one page listing issue #1 whose `list` has a further page after the cursor
// "<list>-1", then that last page holding `rest`, asked for by `query`.
fn issue_with_more_of(api: &FixtureApi, list: &str, first: Value, query: &str, rest: Value) {
    let done = json!({ "hasNextPage": false, "endCursor": null });
    let mut node = json!({
        "id": "I_1",
        "number": 1,
        "title": "First",
        "body": "",
        "state": "OPEN",
        "createdAt": "2026-11-30T09:00:00Z",
        "updatedAt": "2026-12-01T10:00:00Z",
        "author": null,
        "labels": { "pageInfo": done, "nodes": [] },
        "assignees": { "nodes": [] },
        "milestone": null,
        "issueType": null,
        "subIssues": { "pageInfo": done, "nodes": [] },
        "comments": { "nodes": [] },
    });
    node[list] = json!({
        "pageInfo": { "hasNextPage": true, "endCursor": format!("{list}-1") },
        "nodes": first,
    });
    let issues = json!({ "pageInfo": done, "nodes": [node] });
    answer(
        api,
        "POST",
        "/graphql",
        200,
        json!({ "data": { "repository": { "issues": issues } } }),
    );
    let page = json!({ "pageInfo": done, "nodes": rest });
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": [
            format!("query {query}"),
            "\"id\":\"I_1\"",
            format!("\"after\":\"{list}-1\""),
        ],
        "response": { "status": 200, "body": { "data": { "node": { list: page } } } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

// Refreshes `o/r` once, with the issue listing `queue_issues` queues.
fn refresh_with(queue_issues: impl FnOnce(&FixtureApi)) -> (tempfile::TempDir, Mirror) {
    let api = FixtureApi::new();
    let (dir, mut mirror) = open(&api);
    push(&api, "repo_meta", &[]);
    queue_issues(&api);
    push(&api, "items_first", &[]);
    let report = mirror.refresh(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(api.pending(), 0);
    (dir, mirror)
}

#[test]
fn an_issue_with_more_than_a_page_of_labels_is_mirrored_in_full() {
    let (_dir, mirror) = refresh_with(|api| {
        issue_with_more_of(
            api,
            "labels",
            json!([{ "name": "bug" }]),
            "IssueLabels",
            json!([{ "name": "docs" }, { "name": "wontfix" }]),
        )
    });
    let first = mirror.issue(&issue("o/r#1")).unwrap();
    assert_eq!(first.summary.labels, ["bug", "docs", "wontfix"]);
}

#[test]
fn an_issue_with_more_than_a_page_of_sub_issues_is_mirrored_in_full() {
    let (dir, _mirror) = refresh_with(|api| {
        issue_with_more_of(
            api,
            "subIssues",
            json!([{ "number": 2, "repository": { "nameWithOwner": "o/r" } }]),
            "IssueSubIssues",
            json!([{ "number": 3, "repository": { "nameWithOwner": "o/r" } }]),
        )
    });
    // Neither child is mirrored, so the issue view would hide them; read the links.
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    let mut select = conn
        .prepare(
            "SELECT child_repo || '#' || child_number FROM sub_issues
             WHERE parent_repo = 'o/r' AND parent_number = '1' ORDER BY child_number",
        )
        .unwrap();
    let children: Vec<String> = select
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(children, ["o/r#2", "o/r#3"]);
}

// Marks `o/r`'s last sweep as `ago` before now, through SQLite's clock.
fn swept_ago(dir: &tempfile::TempDir, ago: &str) {
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    let changed = conn
        .execute(
            "UPDATE sync_cursors SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1)
             WHERE scope = 'sweep:o/r'",
            [format!("-{ago}")],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

// Queues the sweep's listing, one exchange per page; page `n` follows cursor "numbers-<n>".
fn issue_numbers(api: &FixtureApi, pages: &[&[u64]]) {
    for (index, numbers) in pages.iter().enumerate() {
        let next = index + 1 < pages.len();
        let mut asks = vec!["query RepoIssueNumbers".to_owned()];
        if index > 0 {
            asks.push(format!("\"after\":\"numbers-{index}\""));
        }
        let nodes: Vec<Value> = numbers.iter().map(|n| json!({ "number": n })).collect();
        let page = json!({
            "pageInfo": { "hasNextPage": next, "endCursor": format!("numbers-{}", index + 1) },
            "nodes": nodes,
        });
        let exchange = json!([{
            "method": "POST",
            "path": "/graphql",
            "body_contains": asks,
            "response": { "status": 200, "body": { "data": { "repository": { "issues": page } } } },
        }]);
        api.push_json(&exchange.to_string()).unwrap();
    }
}

// Refreshes `o/r` with nothing new, sweeping with `numbers` if it is queued.
fn refresh_sweeping(mirror: &mut Mirror, api: &FixtureApi, numbers: Option<&[&[u64]]>) {
    push(api, "repo_meta", &[]);
    no_new_issues(api);
    if let Some(pages) = numbers {
        issue_numbers(api, pages);
    }
    push(api, "items_first", &[]);
    let report = mirror.refresh(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(api.pending(), 0);
}

fn count(dir: &tempfile::TempDir, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn an_issue_gone_from_github_leaves_the_mirror_after_a_sweep() {
    let (dir, mut mirror, api) = seeded();
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.execute(
        "INSERT INTO comments (id, repo, number, body, created_at)
         VALUES ('C_2', 'o/r', '2', 'Gone too', '2026-12-02T09:00:00Z')",
        [],
    )
    .unwrap();
    swept_ago(&dir, "2 days");
    // #2 was deleted: the listing's second page holds #1 only.
    refresh_sweeping(&mut mirror, &api, Some(&[&[], &[1]]));

    assert_eq!(titles(&mirror, StateFilter::All), ["First"]);
    assert!(matches!(
        mirror.issue(&issue("o/r#2")),
        Err(Error::NotFound(_)),
    ));
    assert!(mirror.issue(&issue("o/r#1")).unwrap().sub_issues.is_empty());
    let left = count(
        &dir,
        "SELECT (SELECT COUNT(*) FROM comments WHERE number = '2')
             + (SELECT COUNT(*) FROM sub_issues WHERE child_number = '2')",
    );
    assert_eq!(left, 0);
    assert_eq!(mirror.issue(&issue("o/r#1")).unwrap().comments.len(), 1);
}

#[test]
fn an_issue_with_a_pending_op_is_kept_by_the_sweep() {
    let (dir, mut mirror, api) = seeded();
    // #3 to #6, none of which GitHub still lists.
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    for number in 3..=6 {
        conn.execute(
            "INSERT INTO issues (repo, number, title, body, state, labels, assignees, created_at,
                 updated_at)
             VALUES ('o/r', ?1, 'Gone', '', 'open', '[]', '[]', '2026-12-01T00:00:00Z',
                 '2026-12-01T00:00:00Z')",
            [number.to_string()],
        )
        .unwrap();
    }
    let edit = github_sync::IssueEdit {
        title: Some("Mine".to_owned()),
        ..Default::default()
    };
    mirror
        .edit_issue(&issue("o/r#2"), &edit, None, Origin::Human)
        .unwrap();
    // A comment GitHub refused: the op is failed and its local copy taken back out.
    let refused = mirror
        .comment(&issue("O/R#3"), "Refused", Origin::Human)
        .unwrap();
    conn.execute(
        "UPDATE outbox SET status = 'failed' WHERE op_id = ?1",
        [&refused.op_id],
    )
    .unwrap();
    conn.execute("DELETE FROM comments WHERE number = '3'", [])
        .unwrap();
    mirror
        .sub_issue_add(&issue("o/r#1"), &issue("o/r#4"), Origin::Agent)
        .unwrap();
    // Sent ops no longer hold their issue.
    let sent = mirror
        .comment(&issue("o/r#5"), "Sent", Origin::Human)
        .unwrap();
    conn.execute(
        "UPDATE outbox SET status = 'sent' WHERE op_id = ?1",
        [&sent.op_id],
    )
    .unwrap();
    conn.execute("DELETE FROM comments WHERE number = '5'", [])
        .unwrap();
    let draft = github_sync::IssueDraft {
        title: "Offline".to_owned(),
        ..Default::default()
    };
    let offline = mirror.create_issue(&repo(), &draft, Origin::Human).unwrap();
    swept_ago(&dir, "2 days");
    refresh_sweeping(&mut mirror, &api, Some(&[&[1]]));

    let mut left: Vec<String> = mirror
        .list_issues(&[repo()], StateFilter::All, None, 20)
        .unwrap()
        .into_iter()
        .map(|summary| summary.issue.to_string())
        .collect();
    left.sort();
    let mut expected = vec![
        "o/r#1".to_owned(),
        "o/r#2".to_owned(),
        "o/r#3".to_owned(),
        "o/r#4".to_owned(),
        offline.target.to_string(),
    ];
    expected.sort();
    assert_eq!(left, expected);
    assert_eq!(mirror.issue(&issue("o/r#2")).unwrap().summary.title, "Mine");
}

#[test]
fn an_issue_with_a_queued_comment_is_kept_by_the_sweep() {
    let (dir, mut mirror, api) = seeded();
    mirror
        .comment(&issue("o/r#2"), "Still writing", Origin::Human)
        .unwrap();
    // Only the comment holds #2 now, as after its op was dropped.
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.execute("UPDATE outbox SET status = 'sent'", [])
        .unwrap();
    swept_ago(&dir, "2 days");
    refresh_sweeping(&mut mirror, &api, Some(&[&[1]]));
    assert_eq!(titles(&mirror, StateFilter::All), ["Second", "First"]);
}

#[test]
fn the_sweep_runs_at_most_once_a_day() {
    // The first refresh listed every issue, so it was that day's sweep.
    let (dir, mut mirror, api) = seeded();
    refresh_sweeping(&mut mirror, &api, None);
    swept_ago(&dir, "86340 seconds");
    refresh_sweeping(&mut mirror, &api, None);

    swept_ago(&dir, "86400 seconds");
    refresh_sweeping(&mut mirror, &api, Some(&[&[1, 2]]));
    // The sweep just now counts for the next day.
    refresh_sweeping(&mut mirror, &api, None);
    assert_eq!(titles(&mirror, StateFilter::All), ["Second", "First"]);
    let swept = count(
        &dir,
        "SELECT COUNT(*) FROM sync_cursors WHERE scope = 'sweep:o/r'
         AND updated_at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')",
    );
    assert_eq!(swept, 1);
}
