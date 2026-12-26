// Sends queued ops to GitHub oldest first (docs/04 §3, Replay), and settles conflicts.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::clock::iso;
use crate::error::{ApiError, Error, Result};
use crate::mirror::{Mirror, keep, remote};
use crate::ops::{
    FieldConflict, FieldEdit, FieldValue, IssueDraft, IssueField, Keep, OpPayload, OpStatus,
    OutboxFilter, ReplayReport,
};
use crate::outbox::{self, ConflictRecord, OpRow};
use crate::reads::FieldOption;
use crate::remote::{
    EarlierComments, FIELD_VALUE_NODES, FieldValueNode, Nodes, Remote, RemoteComment, RemoteIssue,
    decode,
};
use crate::tables;

// Waits between attempts double from this, up to an hour.
const FIRST_RETRY_SECS: i64 = 30;
const MAX_RETRY_SECS: i64 = 3600;
// Times in a row GitHub may leave an op unfinished before it fails and frees the queue.
const MAX_UNFINISHED: u32 = 8;
// How far this device's clock may run ahead of GitHub's when a lost comment is looked for.
const CLOCK_DRIFT_SECS: i64 = 300;
const NEVER_CREATED: &str = "its issue was never created on GitHub";

const ADD_SUB_ISSUE: &str = "mutation AddSubIssue($issue: ID!, $child: ID!) {
  addSubIssue(input: {issueId: $issue, subIssueId: $child}) { issue { id } }
}";
const REMOVE_SUB_ISSUE: &str = "mutation RemoveSubIssue($issue: ID!, $child: ID!) {
  removeSubIssue(input: {issueId: $issue, subIssueId: $child}) { issue { id } }
}";
const SET_FIELD: &str = "mutation SetField($project: ID!, $item: ID!, $field: ID!, $value: ProjectV2FieldValue!) {
  updateProjectV2ItemFieldValue(input: {projectId: $project, itemId: $item, fieldId: $field, value: $value}) { projectV2Item { id } }
}";
const CLEAR_FIELD: &str = "mutation ClearField($project: ID!, $item: ID!, $field: ID!) {
  clearProjectV2ItemFieldValue(input: {projectId: $project, itemId: $item, fieldId: $field}) { projectV2Item { id } }
}";

// What became of one op.
enum Outcome {
    // GitHub opened the issue, or one an earlier attempt opened was found by its marker.
    Created(RemoteIssue),
    Edited(RemoteIssue),
    Commented(RemoteComment),
    CommentedOnPull(RemoteComment),
    Done,
    Conflict(ConflictRecord, Theirs),
    Failed(String),
}

// GitHub's side of a conflict, which the mirror shows until it is settled.
enum Theirs {
    Issue(Box<RemoteIssue>),
    Field {
        item_id: String,
        field_id: String,
        value: FieldValue,
    },
}

// A queued `SetField` op's values.
struct FieldWrite<'a> {
    project_id: &'a str,
    item_id: &'a str,
    field_id: &'a str,
    field: &'a str,
    base: &'a FieldValue,
    value: &'a FieldValue,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemFields {
    updated_at: String,
    field_values: Nodes<FieldValueNode>,
}

impl Mirror {
    // Sends pending ops oldest first while GitHub answers; `now` is Unix seconds. Stops at
    // the first op that must wait (network, 5xx, rate limit, refused token), leaving it and
    // those after it queued, so dependent ops keep their order.
    pub fn replay(&mut self, now: i64) -> Result<ReplayReport> {
        let remote = remote(&self.conn, self.api.as_deref(), now)?;
        let result = run(&mut self.conn, &remote, now);
        keep(&self.conn, &remote)?;
        result
    }

    // Settles a conflicted op: `Mine` queues it again over GitHub's values, `Theirs` drops it.
    // Never done automatically, for an agent's op least of all (docs/04 §4).
    pub fn resolve(&mut self, op_id: &str, side: Keep) -> Result<()> {
        let tx = self.conn.transaction()?;
        let row =
            outbox::find(&tx, op_id)?.ok_or_else(|| Error::NotFound(format!("op {op_id}")))?;
        let in_conflict = row.op.status == OpStatus::Conflict;
        let Some(record) = row.conflict.filter(|_| in_conflict) else {
            return Err(Error::Invalid(format!("op {op_id} isn't in conflict")));
        };
        match side {
            // The mirror has shown GitHub's values since the conflict.
            Keep::Theirs => outbox::delete(&tx, row.seq)?,
            Keep::Mine => {
                let payload = rebased(row.op.payload, &record)?;
                outbox::rebase(&tx, row.seq, &payload, &record.updated_at)?;
                tables::reapply_pending(&tx, Some(&row.op.target))?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn run(conn: &mut Connection, remote: &Remote, now: i64) -> Result<ReplayReport> {
    let mut report = ReplayReport::default();
    while let Some(row) = outbox::next_pending(conn)? {
        if row.op.next_attempt_at > now {
            break;
        }
        let outcome = match send(conn, remote, &row) {
            Ok(outcome) => outcome,
            Err(Error::Api(error @ ApiError::Unfinished))
                if attempts(&row, &error) >= MAX_UNFINISHED =>
            {
                Outcome::Failed(error.to_string())
            }
            // A refused token would fail every op alike, so they wait for a new one.
            Err(Error::Api(error)) if error.is_transient() || error == ApiError::Unauthorized => {
                wait(conn, &row, &error, now)?;
                break;
            }
            Err(Error::Api(error)) => Outcome::Failed(error.to_string()),
            Err(error) => return Err(error),
        };
        record(conn, &row, outcome, &mut report)?;
    }
    Ok(report)
}

fn send(conn: &Connection, remote: &Remote, row: &OpRow) -> Result<Outcome> {
    let target = &row.op.target;
    let repo = &target.repo;
    match (&row.op.payload, target.number) {
        (OpPayload::CreateIssue { draft }, _) => create(conn, remote, row, draft),
        (_, IssueNumber::Local(_)) => Ok(Outcome::Failed(NEVER_CREATED.to_owned())),
        (OpPayload::EditIssue { fields }, IssueNumber::Real(number)) => {
            edit(conn, remote, row, number, fields)
        }
        (OpPayload::Comment { body }, IssueNumber::Real(number)) => {
            let post = || remote.comment(repo, number, body);
            let comment = comment_once(conn, remote, row, number, body, post)?;
            Ok(Outcome::Commented(comment))
        }
        (OpPayload::CommentOnPull { body }, IssueNumber::Real(number)) => {
            comment_on_pull(conn, remote, row, number, body)
        }
        (OpPayload::SubIssueAdd { child }, IssueNumber::Real(number)) => {
            link_sub_issue(conn, remote, repo, number, child, ADD_SUB_ISSUE)
        }
        (OpPayload::SubIssueRemove { child }, IssueNumber::Real(number)) => {
            link_sub_issue(conn, remote, repo, number, child, REMOVE_SUB_ISSUE)
        }
        (
            OpPayload::SetField {
                project_id,
                item_id,
                field_id,
                field,
                base,
                value,
            },
            IssueNumber::Real(_),
        ) => set_field(
            conn,
            remote,
            FieldWrite {
                project_id,
                item_id,
                field_id,
                field,
                base,
                value,
            },
        ),
    }
}

fn comment_on_pull(
    conn: &Connection,
    remote: &Remote,
    row: &OpRow,
    number: u64,
    body: &str,
) -> Result<Outcome> {
    let target = &row.op.target;
    let Some(id) = pull_node_id(conn, target)? else {
        return Ok(Outcome::Failed(format!(
            "{target} isn't a mirrored pull request"
        )));
    };
    let post = || remote.add_comment(&id, body);
    let comment = comment_once(conn, remote, row, number, body, post)?;
    Ok(Outcome::CommentedOnPull(comment))
}

// Adds or removes `child` under issue `number`, as `mutation` says.
fn link_sub_issue(
    conn: &Connection,
    remote: &Remote,
    repo: &RepoName,
    number: u64,
    child: &IssueRef,
    mutation: &str,
) -> Result<Outcome> {
    let IssueNumber::Real(child_number) = child.number else {
        return Ok(Outcome::Failed(NEVER_CREATED.to_owned()));
    };
    let variables = json!({
        "issue": node_id(conn, remote, repo, number)?,
        "child": node_id(conn, remote, &child.repo, child_number)?,
    });
    remote.graphql(mutation, variables)?;
    Ok(Outcome::Done)
}

// Sets one project field, unless GitHub moved it since `base` was read.
fn set_field(conn: &Connection, remote: &Remote, write: FieldWrite) -> Result<Outcome> {
    let FieldWrite {
        project_id,
        item_id,
        field_id,
        field,
        base,
        value,
    } = write;
    let query = format!(
        "query ItemFields($item: ID!) {{
  node(id: $item) {{ ... on ProjectV2Item {{ updatedAt {FIELD_VALUE_NODES} }} }}
}}"
    );
    let data = remote.graphql(&query, json!({ "item": item_id }))?;
    let item: ItemFields = decode(data["node"].clone())?;
    let theirs = item
        .field_values
        .nodes
        .into_iter()
        .filter_map(FieldValueNode::into_value)
        .find(|(id, _)| id == field_id)
        .map_or(FieldValue::Clear, |(_, value)| value);
    if theirs != *base && theirs != *value {
        let conflict = FieldConflict {
            field: field.to_owned(),
            base: serde_json::to_value(base)?,
            mine: serde_json::to_value(value)?,
            theirs: serde_json::to_value(&theirs)?,
        };
        let record = ConflictRecord {
            updated_at: item.updated_at,
            fields: vec![conflict],
        };
        let theirs = Theirs::Field {
            item_id: item_id.to_owned(),
            field_id: field_id.to_owned(),
            value: theirs,
        };
        return Ok(Outcome::Conflict(record, theirs));
    }
    let field_value = match value {
        FieldValue::Clear => None,
        FieldValue::Option(name) => match option_id(conn, field_id, name)? {
            Some(id) => Some(json!({ "singleSelectOptionId": id })),
            None => return Ok(Outcome::Failed(format!("{field} has no option {name}"))),
        },
        FieldValue::Text(text) => Some(json!({ "text": text })),
        FieldValue::Number(number) => Some(json!({ "number": number })),
        FieldValue::Date(date) => Some(json!({ "date": date })),
    };
    let mut variables = json!({ "project": project_id, "item": item_id, "field": field_id });
    let mutation = match field_value {
        Some(field_value) => {
            variables["value"] = field_value;
            SET_FIELD
        }
        None => CLEAR_FIELD,
    };
    remote.graphql(mutation, variables)?;
    Ok(Outcome::Done)
}

// Opens the issue with its op's marker in the body. If an earlier attempt may have reached
// GitHub, the repository's newest issues are searched for that marker first, so a lost
// answer never opens it twice.
fn create(conn: &Connection, remote: &Remote, row: &OpRow, draft: &IssueDraft) -> Result<Outcome> {
    let repo = &row.op.target.repo;
    let marker = format!("<!-- cortex-op:{} -->", row.op.op_id);
    if row.maybe_sent
        && let Some(found) = remote.find_marked(repo, &marker)?
    {
        return Ok(Outcome::Created(found));
    }
    // Kept before sending, so even a crash mid-request searches next time.
    outbox::set_maybe_sent(conn, row.seq, true)?;
    let body = match draft.body.trim_end() {
        "" => marker,
        text => format!("{text}\n\n{marker}"),
    };
    Ok(Outcome::Created(remote.create_issue(repo, draft, &body)?))
}

// Sends a comment by `post`. If an earlier attempt may have reached GitHub, the comments
// made since are searched for it first, so a lost answer never posts it twice.
// Comments of ops already sent don't count, as the same text may be sent again.
fn comment_once(
    conn: &Connection,
    remote: &Remote,
    row: &OpRow,
    number: u64,
    body: &str,
    post: impl FnOnce() -> std::result::Result<RemoteComment, ApiError>,
) -> Result<RemoteComment> {
    if row.maybe_sent {
        let since = iso(row.op.created_at - CLOCK_DRIFT_SECS);
        let earlier = earlier_comments(conn, &row.op.target)?;
        let repo = &row.op.target.repo;
        if let Some(found) = remote.find_comment(repo, number, body, &since, &earlier)? {
            return Ok(found);
        }
    }
    // Kept before sending, so even a crash mid-request searches next time.
    outbox::set_maybe_sent(conn, row.seq, true)?;
    let posted = post();
    // GitHub did nothing, which leaves only the earlier attempts in doubt.
    if let Err(ApiError::RateLimited { .. } | ApiError::Unauthorized) = posted {
        outbox::set_maybe_sent(conn, row.seq, row.maybe_sent)?;
    }
    Ok(posted?)
}

// The comment ops sent to `target`, and the comments mirrored there.
fn earlier_comments(conn: &Connection, target: &IssueRef) -> Result<EarlierComments> {
    let filter = OutboxFilter {
        status: Some(OpStatus::Sent),
        target: Some(target),
    };
    let sent = outbox::list(conn, &filter)?
        .into_iter()
        .filter_map(|op| match op.payload {
            OpPayload::Comment { body } | OpPayload::CommentOnPull { body } => {
                Some((body, iso(op.created_at - CLOCK_DRIFT_SECS)))
            }
            _ => None,
        })
        .collect();
    let mut statement = conn.prepare(
        "SELECT id, author, body, created_at FROM comments WHERE repo = ?1 AND number = ?2
         UNION ALL
         SELECT id, author, body, created_at FROM pr_comments WHERE repo = ?1 AND number = ?3",
    )?;
    let params = params![
        target.repo.as_str(),
        target.number.to_string(),
        tables::pull_number(target),
    ];
    let mirrored = statement
        .query_map(params, |row| {
            Ok(RemoteComment {
                id: row.get(0)?,
                author: row.get(1)?,
                body: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(EarlierComments { sent, mirrored })
}

// Applies field edits unless GitHub changed one of them since its base was read; one it
// changed to the same value isn't a conflict.
fn edit(
    conn: &Connection,
    remote: &Remote,
    row: &OpRow,
    number: u64,
    fields: &[FieldEdit],
) -> Result<Outcome> {
    let repo = &row.op.target.repo;
    let theirs = remote.issue(repo, number)?;
    // Fast path: nothing changed remotely since the base was read.
    let unchanged = row.base_updated_at.as_deref() == Some(theirs.updated_at.as_str());
    let conflicts: Vec<FieldConflict> = fields
        .iter()
        .filter(|_| !unchanged)
        .filter_map(|edit| {
            let current = theirs.field(edit.field);
            let moved =
                !same(edit.field, &current, &edit.base) && !same(edit.field, &current, &edit.value);
            moved.then(|| FieldConflict {
                field: edit.field.as_str().to_owned(),
                base: edit.base.clone(),
                mine: edit.value.clone(),
                theirs: current,
            })
        })
        .collect();
    if !conflicts.is_empty() {
        let record = ConflictRecord {
            updated_at: theirs.updated_at.clone(),
            fields: conflicts,
        };
        return Ok(Outcome::Conflict(record, Theirs::Issue(Box::new(theirs))));
    }
    let mut patch = Map::new();
    for edit in fields {
        let value = match (edit.field, edit.value.as_str()) {
            (IssueField::Milestone, Some(title)) => match milestone_number(conn, repo, title)? {
                Some(number) => json!(number),
                None => return Ok(Outcome::Failed(format!("{repo} has no milestone {title}"))),
            },
            _ => edit.value.clone(),
        };
        let key = match edit.field {
            IssueField::IssueType => "type",
            field => field.as_str(),
        };
        patch.insert(key.to_owned(), value);
    }
    Ok(Outcome::Edited(remote.patch_issue(
        repo,
        number,
        Value::Object(patch),
    )?))
}

// Commits what became of the op, with its effect on the mirror, in one transaction.
fn record(
    conn: &mut Connection,
    row: &OpRow,
    outcome: Outcome,
    report: &mut ReplayReport,
) -> Result<()> {
    let tx = conn.transaction()?;
    let (op_id, target) = (&row.op.op_id, &row.op.target);
    let sent = |tx: &Connection| outbox::mark(tx, row.seq, OpStatus::Sent, None, None);
    match outcome {
        Outcome::Created(issue) => {
            let real = issue.issue_ref();
            tables::renumber(&tx, target, &real)?;
            tables::upsert_issue(&tx, &issue)?;
            sent(&tx)?;
            tables::reapply_pending(&tx, Some(&real))?;
            report.renumbered.push((target.clone(), real));
            report.sent.push(op_id.clone());
        }
        Outcome::Edited(issue) => {
            tables::upsert_issue(&tx, &issue)?;
            sent(&tx)?;
            tables::reapply_pending(&tx, Some(target))?;
            report.sent.push(op_id.clone());
        }
        Outcome::Commented(comment) => {
            tables::drop_local_comment(&tx, op_id)?;
            tables::insert_comment(&tx, target, &comment)?;
            sent(&tx)?;
            report.sent.push(op_id.clone());
        }
        Outcome::CommentedOnPull(comment) => {
            tables::drop_local_pr_comment(&tx, op_id)?;
            tables::insert_pr_comment(&tx, target, &comment)?;
            sent(&tx)?;
            report.sent.push(op_id.clone());
        }
        Outcome::Done => {
            sent(&tx)?;
            report.sent.push(op_id.clone());
        }
        Outcome::Conflict(conflict, theirs) => {
            outbox::mark(&tx, row.seq, OpStatus::Conflict, None, Some(&conflict))?;
            match theirs {
                Theirs::Issue(issue) => tables::upsert_issue(&tx, &issue)?,
                Theirs::Field {
                    item_id,
                    field_id,
                    value,
                } => tables::set_field_value(&tx, &item_id, &field_id, &value)?,
            }
            tables::reapply_pending(&tx, Some(target))?;
            report.conflicts.push(op_id.clone());
        }
        Outcome::Failed(error) => {
            outbox::mark(&tx, row.seq, OpStatus::Failed, Some(&error), None)?;
            tables::revert(&tx, target, op_id, &row.op.payload)?;
            report.failed.push(op_id.clone());
        }
    }
    tx.commit()?;
    Ok(())
}

// Leaves the op queued until its next attempt: twice the last wait, at most an hour, and
// never before a rate limit lifts.
fn wait(conn: &Connection, row: &OpRow, error: &ApiError, now: i64) -> Result<()> {
    let attempts = attempts(row, error);
    let doublings = attempts.saturating_sub(1).min(20);
    let delay = (FIRST_RETRY_SECS << doublings).min(MAX_RETRY_SECS);
    let mut next = now + delay;
    if let ApiError::RateLimited { until } = error {
        next = next.max(*until);
    }
    outbox::retry_later(conn, row.seq, attempts, next, &error.to_string())
}

// Attempts so far, counting the one that ended in `error`. Unfinished ones count from the
// first in a row, so attempts made offline don't use up `MAX_UNFINISHED`.
fn attempts(row: &OpRow, error: &ApiError) -> u32 {
    let repeated = row.op.error.as_deref() == Some(error.to_string().as_str());
    match error {
        ApiError::Unfinished if !repeated => 1,
        _ => row.op.attempts.saturating_add(1),
    }
}

// The op over GitHub's values for its conflicting fields, to be applied as mine.
fn rebased(payload: OpPayload, record: &ConflictRecord) -> Result<OpPayload> {
    let theirs = |name: &str| {
        let conflict = record.fields.iter().find(|conflict| conflict.field == name);
        conflict.map(|conflict| conflict.theirs.clone())
    };
    Ok(match payload {
        OpPayload::EditIssue { fields } => OpPayload::EditIssue {
            fields: fields
                .into_iter()
                .map(|edit| FieldEdit {
                    base: theirs(edit.field.as_str()).unwrap_or(edit.base),
                    ..edit
                })
                .collect(),
        },
        OpPayload::SetField {
            project_id,
            item_id,
            field_id,
            field,
            base,
            value,
        } => OpPayload::SetField {
            base: match theirs(&field) {
                Some(theirs) => serde_json::from_value(theirs)?,
                None => base,
            },
            project_id,
            item_id,
            field_id,
            field,
            value,
        },
        other => other,
    })
}

// Label and assignee lists compare as sets, ignoring case as GitHub does.
fn same(field: IssueField, a: &Value, b: &Value) -> bool {
    match field {
        IssueField::Labels | IssueField::Assignees => names(a) == names(b),
        _ => a == b,
    }
}

fn names(list: &Value) -> Vec<String> {
    let mut names: Vec<String> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_lowercase)
        .collect();
    names.sort();
    names
}

// The issue's GraphQL id: the mirror's, else GitHub's.
fn node_id(conn: &Connection, remote: &Remote, repo: &RepoName, number: u64) -> Result<String> {
    let mirrored: Option<String> = conn
        .query_row(
            "SELECT node_id FROM issues WHERE repo = ?1 AND number = ?2",
            params![repo.as_str(), number.to_string()],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    match mirrored {
        Some(id) => Ok(id),
        None => Ok(remote.issue(repo, number)?.node_id),
    }
}

// The pull request's GraphQL id, as refresh mirrored it.
fn pull_node_id(conn: &Connection, pull: &IssueRef) -> Result<Option<String>> {
    let id = conn
        .query_row(
            "SELECT node_id FROM pull_requests WHERE repo = ?1 AND number = ?2",
            params![pull.repo.as_str(), tables::pull_number(pull)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(id)
}

fn option_id(conn: &Connection, field_id: &str, name: &str) -> Result<Option<String>> {
    let options: Option<String> = conn
        .query_row(
            "SELECT options FROM project_fields WHERE id = ?1",
            [field_id],
            |row| row.get(0),
        )
        .optional()?;
    let options: Vec<FieldOption> = match options {
        Some(json) => serde_json::from_str(&json)?,
        None => Vec::new(),
    };
    let found = options.into_iter().find(|option| option.name == name);
    Ok(found.map(|option| option.id))
}

fn milestone_number(conn: &Connection, repo: &RepoName, title: &str) -> Result<Option<u64>> {
    let number: Option<i64> = conn
        .query_row(
            "SELECT number FROM milestones WHERE repo = ?1 AND title = ?2",
            [repo.as_str(), title],
            |row| row.get(0),
        )
        .optional()?;
    Ok(number.map(i64::unsigned_abs))
}
