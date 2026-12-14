mod common;

use common::{issue, open, push, repo, seeded};
use github_sync::{
    BoardScope, Error, FixtureApi, IssueState, Mirror, Origin, RepoName, StateFilter,
};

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
