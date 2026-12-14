// Queued writes: each shows in the mirror at once and is queued for replay, in one
// transaction (docs/04 §3, Atomicity). None reaches GitHub here.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use uuid::Uuid;
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::clock::now_secs;
use crate::error::{Error, Result};
use crate::mirror::Mirror;
use crate::model::IssueState;
use crate::ops::{
    FieldEdit, FieldValue, IssueDraft, IssueEdit, IssueField, OpPayload, OpStatus, Origin, Queued,
};
use crate::reads::{FieldOption, json_value, key};
use crate::{outbox, tables};

impl Mirror {
    // A new issue, `owner/repo#local-<uuid>` until it is pushed.
    pub fn create_issue(
        &mut self,
        repo: &RepoName,
        draft: &IssueDraft,
        origin: Origin,
    ) -> Result<Queued> {
        if draft.title.trim().is_empty() {
            return Err(Error::Invalid("an issue needs a title".to_owned()));
        }
        let target = IssueRef {
            repo: repo.clone(),
            number: IssueNumber::Local(Uuid::new_v4()),
        };
        let tx = self.conn.transaction()?;
        let payload = OpPayload::CreateIssue {
            draft: draft.clone(),
        };
        queue(tx, &target, payload, None, origin)
    }

    // Field edits, each with its base value as the mirror has it now. `base_updated_at` is
    // when the caller read the issue: an older one than the mirror's is refused as stale.
    pub fn edit_issue(
        &mut self,
        issue: &IssueRef,
        edit: &IssueEdit,
        base_updated_at: Option<&str>,
        origin: Origin,
    ) -> Result<Queued> {
        if edit
            .title
            .as_deref()
            .is_some_and(|title| title.trim().is_empty())
        {
            return Err(Error::Invalid("an issue needs a title".to_owned()));
        }
        let tx = self.conn.transaction()?;
        let current = tx
            .query_row(
                "SELECT title, body, state, labels, assignees, milestone, issue_type, updated_at
                 FROM issues WHERE repo = ?1 AND number = ?2",
                key(issue),
                |row| {
                    let list = |at: usize| -> rusqlite::Result<Value> {
                        json_value(at, &row.get::<_, String>(at)?)
                    };
                    let fields = [
                        (IssueField::Title, json!(row.get::<_, String>(0)?)),
                        (IssueField::Body, json!(row.get::<_, String>(1)?)),
                        (IssueField::State, json!(row.get::<_, String>(2)?)),
                        (IssueField::Labels, list(3)?),
                        (IssueField::Assignees, list(4)?),
                        (
                            IssueField::Milestone,
                            json!(row.get::<_, Option<String>>(5)?),
                        ),
                        (
                            IssueField::IssueType,
                            json!(row.get::<_, Option<String>>(6)?),
                        ),
                    ];
                    Ok((fields, row.get::<_, String>(7)?))
                },
            )
            .optional()?;
        let (current, updated_at) = current.ok_or_else(|| Error::NotFound(issue.to_string()))?;
        if base_updated_at.is_some_and(|base| base != updated_at) {
            return Err(Error::Stale {
                current: updated_at,
            });
        }
        if let Some(Some(title)) = &edit.milestone {
            check_milestone(&tx, &issue.repo, title)?;
        }
        let base = |field: IssueField| {
            let found = current.iter().find(|(named, _)| *named == field);
            found.map_or(Value::Null, |(_, value)| value.clone())
        };
        let fields: Vec<FieldEdit> = changes(edit)
            .into_iter()
            .map(|(field, value)| FieldEdit {
                field,
                base: base(field),
                value,
            })
            .collect();
        if fields.is_empty() {
            return Err(Error::Invalid("the edit changes nothing".to_owned()));
        }
        let payload = OpPayload::EditIssue { fields };
        queue(tx, issue, payload, Some(&updated_at), origin)
    }

    // An append-only comment, which never conflicts.
    pub fn comment(&mut self, issue: &IssueRef, body: &str, origin: Origin) -> Result<Queued> {
        if body.trim().is_empty() {
            return Err(Error::Invalid("a comment needs text".to_owned()));
        }
        let tx = self.conn.transaction()?;
        check_issue(&tx, issue)?;
        let payload = OpPayload::Comment {
            body: body.to_owned(),
        };
        queue(tx, issue, payload, None, origin)
    }

    // An append-only comment on a mirrored pull request, shown pending until sent.
    pub fn comment_on_pull(
        &mut self,
        pull: &IssueRef,
        body: &str,
        origin: Origin,
    ) -> Result<Queued> {
        if body.trim().is_empty() {
            return Err(Error::Invalid("a comment needs text".to_owned()));
        }
        let tx = self.conn.transaction()?;
        let found: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM pull_requests WHERE repo = ?1 AND number = ?2)",
            params![pull.repo.as_str(), tables::pull_number(pull)],
            |row| row.get(0),
        )?;
        if !found {
            return Err(Error::NotFound(pull.to_string()));
        }
        let payload = OpPayload::CommentOnPull {
            body: body.to_owned(),
        };
        queue(tx, pull, payload, None, origin)
    }

    pub fn sub_issue_add(
        &mut self,
        parent: &IssueRef,
        child: &IssueRef,
        origin: Origin,
    ) -> Result<Queued> {
        let child = child.clone();
        self.queue_sub_issue(parent, OpPayload::SubIssueAdd { child }, origin)
    }

    pub fn sub_issue_remove(
        &mut self,
        parent: &IssueRef,
        child: &IssueRef,
        origin: Origin,
    ) -> Result<Queued> {
        let child = child.clone();
        self.queue_sub_issue(parent, OpPayload::SubIssueRemove { child }, origin)
    }

    // A project item field, by name ignoring case; `Status` with an option moves it on the
    // board. `project_id` is from `projects`; the issue must already be an item there.
    pub fn set_field(
        &mut self,
        issue: &IssueRef,
        project_id: &str,
        field: &str,
        value: FieldValue,
        origin: Origin,
    ) -> Result<Queued> {
        let tx = self.conn.transaction()?;
        let (repo, number) = key(issue);
        let item_id: String = tx
            .query_row(
                "SELECT id FROM project_items WHERE project_id = ?1 AND repo = ?2 AND number = ?3",
                params![project_id, repo, number],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("{issue} in project {project_id}")))?;
        let found = tx
            .query_row(
                "SELECT id, name, data_type, options FROM project_fields
                 WHERE project_id = ?1 AND name = ?2 COLLATE NOCASE",
                [project_id, field],
                |row| {
                    let columns: [String; 4] = [row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?];
                    Ok(columns)
                },
            )
            .optional()?;
        let [field_id, field, data_type, options] = found
            .ok_or_else(|| Error::NotFound(format!("field {field} in project {project_id}")))?;
        let options: Vec<FieldOption> = serde_json::from_str(&options)?;
        let value = fit_value(value, &field, &data_type, &options)?;
        let base: Option<String> = tx
            .query_row(
                "SELECT value FROM project_field_values WHERE item_id = ?1 AND field_id = ?2",
                [&item_id, &field_id],
                |row| row.get(0),
            )
            .optional()?;
        let base = match base {
            Some(json) => serde_json::from_str(&json)?,
            None => FieldValue::Clear,
        };
        let payload = OpPayload::SetField {
            project_id: project_id.to_owned(),
            item_id,
            field_id,
            field,
            base,
            value,
        };
        queue(tx, issue, payload, None, origin)
    }

    fn queue_sub_issue(
        &mut self,
        parent: &IssueRef,
        payload: OpPayload,
        origin: Origin,
    ) -> Result<Queued> {
        let tx = self.conn.transaction()?;
        check_issue(&tx, parent)?;
        if let OpPayload::SubIssueAdd { child } | OpPayload::SubIssueRemove { child } = &payload {
            check_issue(&tx, child)?;
        }
        queue(tx, parent, payload, None, origin)
    }
}

// Records the op and shows it in the mirror, committed together.
fn queue(
    tx: Transaction,
    target: &IssueRef,
    payload: OpPayload,
    base_updated_at: Option<&str>,
    origin: Origin,
) -> Result<Queued> {
    let op_id = Uuid::new_v4().to_string();
    let now = now_secs();
    outbox::insert(&tx, &op_id, origin, target, &payload, base_updated_at, now)?;
    tables::apply(&tx, target, &op_id, &payload, now)?;
    tx.commit()?;
    Ok(Queued {
        op_id,
        status: OpStatus::Pending,
        target: target.clone(),
    })
}

// The fields `edit` sets, each as an edit's JSON holds it.
fn changes(edit: &IssueEdit) -> Vec<(IssueField, Value)> {
    let fields = [
        (IssueField::Title, edit.title.as_ref().map(|v| json!(v))),
        (IssueField::Body, edit.body.as_ref().map(|v| json!(v))),
        (
            IssueField::State,
            edit.state.map(|state: IssueState| json!(state.as_str())),
        ),
        (IssueField::Labels, edit.labels.as_ref().map(|v| json!(v))),
        (
            IssueField::Assignees,
            edit.assignees.as_ref().map(|v| json!(v)),
        ),
        (
            IssueField::Milestone,
            edit.milestone.as_ref().map(|v| json!(v)),
        ),
        (
            IssueField::IssueType,
            edit.issue_type.as_ref().map(|v| json!(v)),
        ),
    ];
    fields
        .into_iter()
        .filter_map(|(field, value)| Some((field, value?)))
        .collect()
}

// `value` as the field takes it, a single-select option spelled as the project spells it.
fn fit_value(
    value: FieldValue,
    field: &str,
    data_type: &str,
    options: &[FieldOption],
) -> Result<FieldValue> {
    let wrong = || Error::Invalid(format!("{field} doesn't take that kind of value"));
    match (value, data_type) {
        (FieldValue::Clear, _) => Ok(FieldValue::Clear),
        (FieldValue::Option(name), "SINGLE_SELECT") => options
            .iter()
            .find(|option| option.name.eq_ignore_ascii_case(&name))
            .map(|option| FieldValue::Option(option.name.clone()))
            .ok_or_else(|| Error::NotFound(format!("option {name} of {field}"))),
        (value @ FieldValue::Text(_), "TEXT")
        | (value @ FieldValue::Number(_), "NUMBER")
        | (value @ FieldValue::Date(_), "DATE") => Ok(value),
        _ => Err(wrong()),
    }
}

fn check_issue(conn: &Connection, issue: &IssueRef) -> Result<()> {
    let found: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM issues WHERE repo = ?1 AND number = ?2)",
        key(issue),
        |row| row.get(0),
    )?;
    found
        .then_some(())
        .ok_or_else(|| Error::NotFound(issue.to_string()))
}

fn check_milestone(conn: &Connection, repo: &RepoName, title: &str) -> Result<()> {
    let found: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM milestones WHERE repo = ?1 AND title = ?2)",
        [repo.as_str(), title],
        |row| row.get(0),
    )?;
    found
        .then_some(())
        .ok_or_else(|| Error::NotFound(format!("milestone {title} in {repo}")))
}
