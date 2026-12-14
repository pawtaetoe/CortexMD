mod common;

use common::{issue, repo, seeded};
use github_sync::{
    Error, FieldEdit, IssueEdit, IssueField, Label, Mirror, OpPayload, Origin, OutboxFilter,
    RepoName,
};
use serde_json::json;

// The one edit queued on `o/r#1`, as the fields it changes.
fn queued_fields(mirror: &Mirror) -> Vec<FieldEdit> {
    let ops = mirror.outbox(OutboxFilter::default()).unwrap();
    assert_eq!(ops.len(), 1);
    match &ops[0].payload {
        OpPayload::EditIssue { fields } => fields.clone(),
        other => panic!("not an edit: {other:?}"),
    }
}

fn edit(mirror: &mut Mirror, edit: IssueEdit) -> Vec<FieldEdit> {
    mirror
        .edit_issue(&issue("o/r#1"), &edit, None, Origin::Human)
        .unwrap();
    queued_fields(mirror)
}

#[test]
fn a_title_edit_queues_only_the_title_over_its_base() {
    let (_dir, mut mirror, _api) = seeded();
    let fields = edit(
        &mut mirror,
        IssueEdit {
            title: Some("Renamed".to_owned()),
            ..Default::default()
        },
    );
    assert_eq!(
        fields,
        [FieldEdit {
            field: IssueField::Title,
            base: json!("First"),
            value: json!("Renamed"),
        }],
    );
}

#[test]
fn a_label_edit_queues_only_the_labels_over_their_base() {
    let (_dir, mut mirror, _api) = seeded();
    let fields = edit(
        &mut mirror,
        IssueEdit {
            labels: Some(vec!["bug".to_owned(), "docs".to_owned()]),
            ..Default::default()
        },
    );
    assert_eq!(
        fields,
        [FieldEdit {
            field: IssueField::Labels,
            base: json!(["bug"]),
            value: json!(["bug", "docs"]),
        }],
    );
}

#[test]
fn an_assignee_edit_queues_only_the_assignees_and_may_clear_them() {
    let (_dir, mut mirror, _api) = seeded();
    let fields = edit(
        &mut mirror,
        IssueEdit {
            assignees: Some(Vec::new()),
            ..Default::default()
        },
    );
    assert_eq!(
        fields,
        [FieldEdit {
            field: IssueField::Assignees,
            base: json!(["o"]),
            value: json!([]),
        }],
    );
}

#[test]
fn a_title_with_no_words_is_refused_and_queues_nothing() {
    let (_dir, mut mirror, _api) = seeded();
    for blank in ["", "   "] {
        let refused = mirror.edit_issue(
            &issue("o/r#1"),
            &IssueEdit {
                title: Some(blank.to_owned()),
                ..Default::default()
            },
            None,
            Origin::Human,
        );
        assert!(matches!(refused, Err(Error::Invalid(_))), "{blank:?}");
    }
    assert!(mirror.outbox(OutboxFilter::default()).unwrap().is_empty());
}

#[test]
fn labels_and_assignee_logins_are_read_for_one_repository_only() {
    let (dir, mirror, _api) = seeded();
    let conn = rusqlite::Connection::open(dir.path().join("github.db")).unwrap();
    conn.execute_batch(
        "INSERT INTO issues (repo, number, title, body, state, labels, assignees, created_at,
             updated_at)
         VALUES ('o/two', '5', 'Fifth', '', 'open', '[]', '[\"zed\", \"o\"]',
             '2999-01-01T00:00:00Z', '2999-01-01T00:00:00Z'),
             ('o/two', '6', 'Sixth', '', 'open', '[]', '[\"zed\", \"Amy\"]',
             '2999-01-01T00:00:00Z', '2999-01-01T00:00:00Z');
         INSERT INTO labels (repo, name, color) VALUES ('o/two', 'wontfix', 'ffffff');",
    )
    .unwrap();
    let two = RepoName::parse("o/two").unwrap();

    let label = |name: &str, color: &str| Label {
        name: name.to_owned(),
        color: color.to_owned(),
    };
    assert_eq!(
        mirror.labels(&repo()).unwrap(),
        [label("bug", "d73a4a"), label("docs", "0075ca")],
    );
    assert_eq!(mirror.labels(&two).unwrap(), [label("wontfix", "ffffff")]);

    // Each login once, by name ignoring case, and never another repository's.
    assert_eq!(mirror.assignee_logins(&repo()).unwrap(), ["o"]);
    assert_eq!(mirror.assignee_logins(&two).unwrap(), ["Amy", "o", "zed"]);
    let none = RepoName::parse("o/none").unwrap();
    assert!(mirror.labels(&none).unwrap().is_empty());
    assert!(mirror.assignee_logins(&none).unwrap().is_empty());
}
