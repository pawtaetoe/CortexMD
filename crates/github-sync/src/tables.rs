// Writes to the mirror's tables: GitHub's own state, the optimistic effect of queued ops,
// and an offline issue taking its real number.

use rusqlite::{Connection, params};
use serde_json::Value;
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::clock::iso;
use crate::error::Result;
use crate::model::{Checks, IssueState, Review};
use crate::ops::{FieldValue, IssueField, OpPayload};
use crate::outbox;
use crate::remote::{RemoteComment, RemoteIssue, RemotePull};

// A pull request's number as its tables key it; none for an offline name, which no pull
// request has.
pub(crate) fn pull_number(pull: &IssueRef) -> Option<i64> {
    match pull.number {
        IssueNumber::Real(number) => i64::try_from(number).ok(),
        IssueNumber::Local(_) => None,
    }
}

// A queued comment's id until GitHub gives it one.
pub(crate) fn local_comment_id(op_id: &str) -> String {
    format!("local-{op_id}")
}

pub(crate) fn upsert_issue(conn: &Connection, issue: &RemoteIssue) -> Result<()> {
    conn.execute(
        "INSERT INTO issues (repo, number, node_id, title, body, state, author, labels, assignees,
             milestone, issue_type, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT (repo, number) DO UPDATE SET repo = excluded.repo,
             node_id = excluded.node_id, title = excluded.title, body = excluded.body,
             state = excluded.state, author = excluded.author, labels = excluded.labels,
             assignees = excluded.assignees, milestone = excluded.milestone,
             issue_type = excluded.issue_type, created_at = excluded.created_at,
             updated_at = excluded.updated_at",
        params![
            issue.repo.as_str(),
            issue.number.to_string(),
            issue.node_id,
            issue.title,
            issue.body,
            issue.state.as_str(),
            issue.author,
            serde_json::to_string(&issue.labels)?,
            serde_json::to_string(&issue.assignees)?,
            issue.milestone,
            issue.issue_type,
            issue.created_at,
            issue.updated_at,
        ],
    )?;
    Ok(())
}

// GitHub's latest comments on `issue` in place of those mirrored, keeping queued ones.
pub(crate) fn replace_comments(
    conn: &Connection,
    issue: &IssueRef,
    comments: &[RemoteComment],
) -> Result<()> {
    conn.execute(
        "DELETE FROM comments WHERE repo = ?1 AND number = ?2 AND id NOT LIKE 'local-%'",
        params![issue.repo.as_str(), issue.number.to_string()],
    )?;
    for comment in comments {
        insert_comment(conn, issue, comment)?;
    }
    Ok(())
}

pub(crate) fn insert_comment(
    conn: &Connection,
    issue: &IssueRef,
    comment: &RemoteComment,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO comments (id, repo, number, author, body, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            comment.id,
            issue.repo.as_str(),
            issue.number.to_string(),
            comment.author,
            comment.body,
            comment.created_at,
        ],
    )?;
    Ok(())
}

// A queued comment, once GitHub has it or refused it.
pub(crate) fn drop_local_comment(conn: &Connection, op_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM comments WHERE id = ?1",
        [local_comment_id(op_id)],
    )?;
    Ok(())
}

pub(crate) fn upsert_pull(conn: &Connection, pull: &RemotePull) -> Result<()> {
    conn.execute(
        "INSERT INTO pull_requests (repo, number, node_id, title, body, state, draft, author,
             head, base, review, checks, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT (repo, number) DO UPDATE SET repo = excluded.repo,
             node_id = excluded.node_id, title = excluded.title, body = excluded.body,
             state = excluded.state, draft = excluded.draft, author = excluded.author,
             head = excluded.head, base = excluded.base, review = excluded.review,
             checks = excluded.checks, created_at = excluded.created_at,
             updated_at = excluded.updated_at",
        params![
            pull.repo.as_str(),
            pull.number as i64,
            pull.node_id,
            pull.title,
            pull.body,
            pull.state.as_str(),
            pull.draft,
            pull.author,
            pull.head,
            pull.base,
            pull.review.map(Review::as_str),
            pull.checks.map(Checks::as_str),
            pull.created_at,
            pull.updated_at,
        ],
    )?;
    Ok(())
}

// GitHub's latest comments on a pull request in place of those mirrored, keeping queued ones.
pub(crate) fn replace_pr_comments(
    conn: &Connection,
    pull: &IssueRef,
    comments: &[RemoteComment],
) -> Result<()> {
    conn.execute(
        "DELETE FROM pr_comments WHERE repo = ?1 AND number = ?2 AND id NOT LIKE 'local-%'",
        params![pull.repo.as_str(), pull_number(pull)],
    )?;
    for comment in comments {
        insert_pr_comment(conn, pull, comment)?;
    }
    Ok(())
}

pub(crate) fn insert_pr_comment(
    conn: &Connection,
    pull: &IssueRef,
    comment: &RemoteComment,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO pr_comments (id, repo, number, author, body, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            comment.id,
            pull.repo.as_str(),
            pull_number(pull),
            comment.author,
            comment.body,
            comment.created_at,
        ],
    )?;
    Ok(())
}

// A queued pull request comment, once GitHub has it or refused it.
pub(crate) fn drop_local_pr_comment(conn: &Connection, op_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM pr_comments WHERE id = ?1",
        [local_comment_id(op_id)],
    )?;
    Ok(())
}

pub(crate) fn replace_sub_issues(
    conn: &Connection,
    parent: &IssueRef,
    children: &[IssueRef],
) -> Result<()> {
    conn.execute(
        "DELETE FROM sub_issues WHERE parent_repo = ?1 AND parent_number = ?2",
        params![parent.repo.as_str(), parent.number.to_string()],
    )?;
    for child in children {
        link_sub_issue(conn, parent, child, true)?;
    }
    Ok(())
}

// Drops `repo`'s issues missing from `listed`, GitHub's full list, with their comments,
// sub-issue links and project items. Kept:
// - an offline issue, or one with a queued comment or an unsent op (pending, conflict, failed);
// - one updated after `through`, the issue cursor: written since GitHub was asked.
pub(crate) fn prune_issues(
    conn: &Connection,
    repo: &RepoName,
    listed: &[u64],
    through: Option<&str>,
) -> Result<()> {
    let Some(through) = through else {
        return Ok(());
    };
    let listed: Vec<String> = listed.iter().map(u64::to_string).collect();
    // Unsent sub-issue ops name a second issue in their payload.
    let children: Vec<String> = outbox::unsent_payloads(conn)?
        .into_iter()
        .filter_map(|(_, payload)| match payload {
            OpPayload::SubIssueAdd { child } | OpPayload::SubIssueRemove { child } => {
                Some(child.to_string().to_ascii_lowercase())
            }
            _ => None,
        })
        .collect();
    let mut select = conn.prepare(
        "SELECT number FROM issues
         WHERE repo = ?1 AND number NOT LIKE 'local-%' AND updated_at <= ?2
           AND number NOT IN (SELECT value FROM json_each(?3))
           AND lower(repo || '#' || number) NOT IN (
               SELECT lower(target) FROM outbox WHERE status <> 'sent'
               UNION SELECT value FROM json_each(?4))
           AND NOT EXISTS (SELECT 1 FROM comments
               WHERE comments.repo = issues.repo AND comments.number = issues.number
               AND comments.id LIKE 'local-%')",
    )?;
    let gone = select
        .query_map(
            params![
                repo.as_str(),
                through,
                serde_json::to_string(&listed)?,
                serde_json::to_string(&children)?,
            ],
            |row| row.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for number in gone {
        for sql in [
            "DELETE FROM issues WHERE repo = ?1 AND number = ?2",
            "DELETE FROM comments WHERE repo = ?1 AND number = ?2",
            "DELETE FROM sub_issues WHERE parent_repo = ?1 AND parent_number = ?2",
            "DELETE FROM sub_issues WHERE child_repo = ?1 AND child_number = ?2",
            "DELETE FROM project_items WHERE repo = ?1 AND number = ?2",
        ] {
            conn.execute(sql, params![repo.as_str(), number])?;
        }
    }
    Ok(())
}

// A project item's field value; `Clear` removes it. Skipped for an item or field the mirror
// no longer holds.
pub(crate) fn set_field_value(
    conn: &Connection,
    item_id: &str,
    field_id: &str,
    value: &FieldValue,
) -> Result<()> {
    if *value == FieldValue::Clear {
        conn.execute(
            "DELETE FROM project_field_values WHERE item_id = ?1 AND field_id = ?2",
            [item_id, field_id],
        )?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO project_field_values (item_id, field_id, value)
         SELECT ?1, ?2, ?3
         WHERE EXISTS (SELECT 1 FROM project_items WHERE id = ?1)
           AND EXISTS (SELECT 1 FROM project_fields WHERE id = ?2)
         ON CONFLICT (item_id, field_id) DO UPDATE SET value = excluded.value",
        params![item_id, field_id, serde_json::to_string(value)?],
    )?;
    Ok(())
}

// Shows a queued op in the mirror before GitHub has it; safe to apply again.
pub(crate) fn apply(
    conn: &Connection,
    target: &IssueRef,
    op_id: &str,
    payload: &OpPayload,
    created_at: i64,
) -> Result<()> {
    match payload {
        OpPayload::CreateIssue { draft } => {
            let at = iso(created_at);
            conn.execute(
                "INSERT OR IGNORE INTO issues (repo, number, title, body, state, labels, assignees,
                     issue_type, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
                params![
                    target.repo.as_str(),
                    target.number.to_string(),
                    draft.title,
                    draft.body,
                    IssueState::Open.as_str(),
                    serde_json::to_string(&draft.labels)?,
                    serde_json::to_string(&draft.assignees)?,
                    draft.issue_type,
                    at,
                ],
            )?;
        }
        OpPayload::EditIssue { fields } => {
            for edit in fields {
                set_issue_field(conn, target, edit.field, &edit.value)?;
            }
        }
        OpPayload::Comment { body } => {
            let comment = RemoteComment {
                id: local_comment_id(op_id),
                author: None,
                body: body.clone(),
                created_at: iso(created_at),
            };
            insert_comment(conn, target, &comment)?;
        }
        OpPayload::SubIssueAdd { child } => link_sub_issue(conn, target, child, true)?,
        OpPayload::SubIssueRemove { child } => link_sub_issue(conn, target, child, false)?,
        OpPayload::SetField {
            item_id,
            field_id,
            value,
            ..
        } => set_field_value(conn, item_id, field_id, value)?,
        OpPayload::CommentOnPull { body } => {
            let comment = RemoteComment {
                id: local_comment_id(op_id),
                author: None,
                body: body.clone(),
                created_at: iso(created_at),
            };
            insert_pr_comment(conn, target, &comment)?;
        }
    }
    Ok(())
}

// Takes a failed op's effect back out of the mirror, as its base had it, then shows the
// issue's other pending ops again. A failed create's issue stays, beside its failed op.
pub(crate) fn revert(
    conn: &Connection,
    target: &IssueRef,
    op_id: &str,
    payload: &OpPayload,
) -> Result<()> {
    match payload {
        OpPayload::CreateIssue { .. } => {}
        OpPayload::EditIssue { fields } => {
            for edit in fields {
                set_issue_field(conn, target, edit.field, &edit.base)?;
            }
        }
        OpPayload::Comment { .. } => drop_local_comment(conn, op_id)?,
        OpPayload::SubIssueAdd { child } => link_sub_issue(conn, target, child, false)?,
        OpPayload::SubIssueRemove { child } => link_sub_issue(conn, target, child, true)?,
        OpPayload::SetField {
            item_id,
            field_id,
            base,
            ..
        } => set_field_value(conn, item_id, field_id, base)?,
        OpPayload::CommentOnPull { .. } => drop_local_pr_comment(conn, op_id)?,
    }
    reapply_pending(conn, Some(target))
}

// Pending ops on `target`, or on every issue, shown again over what GitHub sent.
pub(crate) fn reapply_pending(conn: &Connection, target: Option<&IssueRef>) -> Result<()> {
    for row in outbox::pending(conn, target)? {
        let op = &row.op;
        apply(conn, &op.target, &op.op_id, &op.payload, op.created_at)?;
    }
    Ok(())
}

// Gives an offline issue its real number in the mirror and in the ops still queued. If a
// refresh already brought the real issue, the offline copy gives way to it.
pub(crate) fn renumber(conn: &Connection, old: &IssueRef, new: &IssueRef) -> Result<()> {
    let (repo, old_number, new_number) = (
        old.repo.as_str(),
        old.number.to_string(),
        new.number.to_string(),
    );
    for sql in [
        "DELETE FROM issues WHERE repo = ?1 AND number = ?2
         AND EXISTS (SELECT 1 FROM issues WHERE repo = ?1 AND number = ?3)",
        "UPDATE issues SET number = ?3 WHERE repo = ?1 AND number = ?2",
        "UPDATE comments SET number = ?3 WHERE repo = ?1 AND number = ?2",
        "UPDATE OR IGNORE sub_issues SET parent_number = ?3
         WHERE parent_repo = ?1 AND parent_number = ?2",
        "DELETE FROM sub_issues WHERE parent_repo = ?1 AND parent_number = ?2",
        "UPDATE OR IGNORE sub_issues SET child_number = ?3
         WHERE child_repo = ?1 AND child_number = ?2",
        "DELETE FROM sub_issues WHERE child_repo = ?1 AND child_number = ?2",
        "UPDATE project_items SET number = ?3 WHERE repo = ?1 AND number = ?2",
    ] {
        // Some statements leave out the new number.
        let mut statement = conn.prepare(sql)?;
        let values = params![repo, old_number, new_number];
        statement.execute(&values[..statement.parameter_count()])?;
    }
    outbox::retarget(conn, old, new)?;
    for (seq, payload) in outbox::unsent_payloads(conn)? {
        let renumbered = match payload {
            OpPayload::SubIssueAdd { child } if child == *old => {
                OpPayload::SubIssueAdd { child: new.clone() }
            }
            OpPayload::SubIssueRemove { child } if child == *old => {
                OpPayload::SubIssueRemove { child: new.clone() }
            }
            _ => continue,
        };
        outbox::set_payload(conn, seq, &renumbered)?;
    }
    Ok(())
}

// An issue field's column, which `IssueField::as_str` names.
fn set_issue_field(
    conn: &Connection,
    issue: &IssueRef,
    field: IssueField,
    value: &Value,
) -> Result<()> {
    let stored = match field {
        IssueField::Labels | IssueField::Assignees => Some(value.to_string()),
        _ => value.as_str().map(str::to_owned),
    };
    conn.execute(
        &format!(
            "UPDATE issues SET {} = ?3 WHERE repo = ?1 AND number = ?2",
            field.as_str()
        ),
        params![issue.repo.as_str(), issue.number.to_string(), stored],
    )?;
    Ok(())
}

fn link_sub_issue(
    conn: &Connection,
    parent: &IssueRef,
    child: &IssueRef,
    linked: bool,
) -> Result<()> {
    let sql = match linked {
        true => {
            "INSERT OR IGNORE INTO sub_issues (parent_repo, parent_number, child_repo, child_number)
             VALUES (?1, ?2, ?3, ?4)"
        }
        false => {
            "DELETE FROM sub_issues WHERE parent_repo = ?1 AND parent_number = ?2
             AND child_repo = ?3 AND child_number = ?4"
        }
    };
    conn.execute(
        sql,
        params![
            parent.repo.as_str(),
            parent.number.to_string(),
            child.repo.as_str(),
            child.number.to_string(),
        ],
    )?;
    Ok(())
}
