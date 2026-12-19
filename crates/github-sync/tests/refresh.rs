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
    assert!(report.failed[0].1.contains("rate limit"), "{report:?}");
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
