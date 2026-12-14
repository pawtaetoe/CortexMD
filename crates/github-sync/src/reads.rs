// What hosts read from the mirror; nothing here reaches GitHub (docs/04 §3, §4).

use rusqlite::types::{Type, Value};
use rusqlite::{OptionalExtension, Row, params, params_from_iter};
use serde::de::DeserializeOwned;
use vault_core::{IssueRef, RepoName};

use crate::error::{Error, Result};
use crate::mirror::Mirror;
use crate::model::{
    Board, BoardColumn, BoardScope, Comment, IssueBrief, IssueDetail, IssueState, IssueSummary,
    Label, Project, ProjectStatus, StateFilter,
};
use crate::ops::{OutboxFilter, OutboxOp};
use crate::outbox;

// The project field boards group by.
pub(crate) const STATUS_FIELD: &str = "Status";
// Comments an issue's detail shows, newest kept.
pub(crate) const DETAIL_COMMENTS: i64 = 10;
// Most issues one board lists.
const BOARD_LIMIT: i64 = 1000;
// An issue's columns as `summary` reads them, from `issues i`.
const SUMMARY_COLUMNS: &str = "i.repo, i.number, i.title, i.state, i.labels, i.assignees,
    i.updated_at, EXISTS (SELECT 1 FROM outbox o WHERE o.status = 'pending'
    AND o.target = i.repo || '#' || i.number)";

// A board's column names, and each issue with the columns it belongs in.
type Grouping = (Vec<String>, Vec<(IssueSummary, Vec<String>)>);

impl Mirror {
    // The repositories' issues by most recently updated, at most `limit`; `label` matches
    // ignoring case. No repositories, no issues.
    pub fn list_issues(
        &self,
        repos: &[RepoName],
        state: StateFilter,
        label: Option<&str>,
        limit: usize,
    ) -> Result<Vec<IssueSummary>> {
        if repos.is_empty() {
            return Ok(Vec::new());
        }
        let state = match state {
            StateFilter::Open => Some(IssueState::Open.as_str()),
            StateFilter::Closed => Some(IssueState::Closed.as_str()),
            StateFilter::All => None,
        };
        let mut statement = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM issues i
             WHERE i.repo IN ({}) AND (?1 IS NULL OR i.state = ?1)
               AND (?2 IS NULL OR EXISTS (
                   SELECT 1 FROM json_each(i.labels) WHERE value = ?2 COLLATE NOCASE))
             ORDER BY i.updated_at DESC, i.repo, i.number LIMIT ?3",
            placeholders(4, repos.len()),
        ))?;
        let mut values: Vec<Value> = vec![
            state.map(str::to_owned).into(),
            label.map(str::to_owned).into(),
            (limit as i64).into(),
        ];
        values.extend(repo_values(repos));
        let rows = statement.query_map(params_from_iter(values), summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // One issue with its last comments, project Status and open ops.
    pub fn issue(&self, issue: &IssueRef) -> Result<IssueDetail> {
        let found = self
            .conn
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS}, i.body, i.author, i.milestone, i.issue_type,
                         i.created_at
                     FROM issues i WHERE i.repo = ?1 AND i.number = ?2"
                ),
                key(issue),
                |row| {
                    Ok(IssueDetail {
                        summary: summary(row)?,
                        body: row.get(8)?,
                        author: row.get(9)?,
                        milestone: row.get(10)?,
                        issue_type: row.get(11)?,
                        created_at: row.get(12)?,
                        statuses: Vec::new(),
                        parent: None,
                        sub_issues: Vec::new(),
                        comments: Vec::new(),
                        ops: Vec::new(),
                    })
                },
            )
            .optional()?;
        let mut detail = found.ok_or_else(|| Error::NotFound(issue.to_string()))?;
        detail.statuses = self.statuses(issue)?;
        detail.parent = self.parent(issue)?;
        detail.sub_issues = self.sub_issues(issue)?;
        detail.comments = self.comments(issue)?;
        detail.ops = outbox::open_on(&self.conn, issue)?;
        Ok(detail)
    }

    // What a chip or briefing line shows; `None` if the issue isn't mirrored.
    pub fn brief(&self, issue: &IssueRef) -> Result<Option<IssueBrief>> {
        let brief = self
            .conn
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS} FROM issues i WHERE i.repo = ?1 AND i.number = ?2"
                ),
                key(issue),
                summary,
            )
            .optional()?;
        Ok(brief.map(brief_of))
    }

    // Repositories refreshed into the mirror, by name.
    pub fn repos(&self) -> Result<Vec<RepoName>> {
        let mut statement = self
            .conn
            .prepare("SELECT name FROM repos ORDER BY name COLLATE NOCASE")?;
        let rows = statement.query_map([], |row| {
            let name: String = row.get(0)?;
            parsed(0, RepoName::parse(&name), &name)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // One repository's labels by name, ignoring case.
    pub fn labels(&self, repo: &RepoName) -> Result<Vec<Label>> {
        let mut statement = self.conn.prepare(
            "SELECT name, color FROM labels WHERE repo = ?1 ORDER BY name COLLATE NOCASE",
        )?;
        let rows = statement.query_map([repo.as_str()], |row| {
            Ok(Label {
                name: row.get(0)?,
                color: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // The logins on one repository's mirrored issues as assignees, each once, by name.
    pub fn assignee_logins(&self, repo: &RepoName) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT a.value FROM issues i, json_each(i.assignees) a
             WHERE i.repo = ?1 ORDER BY a.value COLLATE NOCASE",
        )?;
        let rows = statement.query_map([repo.as_str()], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Open projects linked to any of `repos`, each once, by title.
    pub fn projects(&self, repos: &[RepoName]) -> Result<Vec<Project>> {
        if repos.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.conn.prepare(&format!(
            "SELECT p.id, p.owner, p.number, p.title, p.can_update, f.options
             FROM projects p
             LEFT JOIN project_fields f ON f.project_id = p.id AND f.name = ?1
             WHERE p.id IN (SELECT project_id FROM project_repos WHERE repo IN ({}))
             ORDER BY p.title, p.id",
            placeholders(2, repos.len()),
        ))?;
        let mut values: Vec<Value> = vec![STATUS_FIELD.to_owned().into()];
        values.extend(repo_values(repos));
        let rows = statement.query_map(params_from_iter(values), |row| {
            let options: Option<Vec<FieldOption>> = row
                .get::<_, Option<String>>(5)?
                .map(|json| json_value(5, &json))
                .transpose()?;
            Ok(Project {
                id: row.get(0)?,
                owner: row.get(1)?,
                number: row.get::<_, i64>(2)?.unsigned_abs(),
                title: row.get(3)?,
                can_update: row.get(4)?,
                status_options: options
                    .unwrap_or_default()
                    .into_iter()
                    .map(|option| option.name)
                    .collect(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // A Kanban board: a project's items by Status option, or the repositories' open issues by
    // label, each column by most recently updated; the `None` column last. No repositories,
    // no columns.
    pub fn board(&self, scope: BoardScope) -> Result<Board> {
        let (names, grouped) = match scope {
            BoardScope::Repos([]) => {
                return Ok(Board {
                    columns: Vec::new(),
                });
            }
            BoardScope::Repos(repos) => self.by_label(repos)?,
            BoardScope::Project(project) => self.by_status(project)?,
        };
        let mut columns: Vec<BoardColumn> = names
            .into_iter()
            .map(|name| BoardColumn {
                name: Some(name),
                issues: Vec::new(),
            })
            .collect();
        let mut unsorted = BoardColumn {
            name: None,
            issues: Vec::new(),
        };
        for (issue, groups) in grouped {
            let mut placed = false;
            for group in &groups {
                let column = columns.iter_mut().find(|column| {
                    column
                        .name
                        .as_deref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(group))
                });
                if let Some(column) = column {
                    column.issues.push(issue.clone());
                    placed = true;
                }
            }
            if !placed {
                unsorted.issues.push(issue);
            }
        }
        columns.push(unsorted);
        Ok(Board { columns })
    }

    // Ops by `filter`, oldest first.
    pub fn outbox(&self, filter: OutboxFilter) -> Result<Vec<OutboxOp>> {
        outbox::list(&self.conn, &filter)
    }

    // The repositories' labels as columns, a name shared ignoring case once, and their open
    // issues with their labels.
    fn by_label(&self, repos: &[RepoName]) -> Result<Grouping> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT min(name) FROM labels WHERE repo IN ({})
             GROUP BY name COLLATE NOCASE ORDER BY name COLLATE NOCASE",
            placeholders(1, repos.len()),
        ))?;
        let labels = statement.query_map(params_from_iter(repo_values(repos)), |row| row.get(0))?;
        let labels = labels.collect::<rusqlite::Result<_>>()?;
        let issues = self.list_issues(repos, StateFilter::Open, None, BOARD_LIMIT as usize)?;
        let grouped = issues
            .into_iter()
            .map(|issue| {
                let labels = issue.labels.clone();
                (issue, labels)
            })
            .collect();
        Ok((labels, grouped))
    }

    // The project's Status options as columns, and its mirrored issues with their Status.
    fn by_status(&self, project: &str) -> Result<Grouping> {
        let field = self
            .conn
            .query_row(
                "SELECT id, options FROM project_fields WHERE project_id = ?1 AND name = ?2",
                [project, STATUS_FIELD],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let (field_id, options) = field.unwrap_or_default();
        let options: Vec<FieldOption> = match options.as_str() {
            "" => Vec::new(),
            json => serde_json::from_str(json)?,
        };
        let mut statement = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS}, json_extract(v.value, '$.value')
             FROM project_items it
             JOIN issues i ON i.repo = it.repo AND i.number = it.number
             LEFT JOIN project_field_values v ON v.item_id = it.id AND v.field_id = ?2
             WHERE it.project_id = ?1
             ORDER BY i.updated_at DESC, i.number LIMIT ?3"
        ))?;
        let rows = statement.query_map(params![project, field_id, BOARD_LIMIT], |row| {
            let status: Option<String> = row.get(8)?;
            Ok((summary(row)?, status.into_iter().collect()))
        })?;
        let grouped = rows.collect::<rusqlite::Result<_>>()?;
        Ok((
            options.into_iter().map(|option| option.name).collect(),
            grouped,
        ))
    }

    fn statuses(&self, issue: &IssueRef) -> Result<Vec<ProjectStatus>> {
        let mut statement = self.conn.prepare(
            "SELECT p.id, p.title, json_extract(v.value, '$.value')
             FROM project_items it JOIN projects p ON p.id = it.project_id
             JOIN project_fields f ON f.project_id = p.id AND f.name = ?3
             JOIN project_field_values v ON v.item_id = it.id AND v.field_id = f.id
             WHERE it.repo = ?1 AND it.number = ?2 ORDER BY p.title, p.id",
        )?;
        let (repo, number) = key(issue);
        let rows = statement.query_map(params![repo, number, STATUS_FIELD], |row| {
            Ok(ProjectStatus {
                project_id: row.get(0)?,
                project: row.get(1)?,
                status: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn parent(&self, issue: &IssueRef) -> Result<Option<IssueRef>> {
        let parent = self
            .conn
            .query_row(
                "SELECT parent_repo, parent_number FROM sub_issues
                 WHERE child_repo = ?1 AND child_number = ?2 LIMIT 1",
                key(issue),
                |row| issue_ref(row, 0),
            )
            .optional()?;
        Ok(parent)
    }

    // Mirrored sub-issues, by number as GitHub lists them.
    fn sub_issues(&self, issue: &IssueRef) -> Result<Vec<IssueBrief>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM sub_issues s
             JOIN issues i ON i.repo = s.child_repo AND i.number = s.child_number
             WHERE s.parent_repo = ?1 AND s.parent_number = ?2
             ORDER BY i.repo, length(i.number), i.number"
        ))?;
        let rows = statement.query_map(key(issue), summary)?;
        let summaries: Vec<IssueSummary> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(summaries.into_iter().map(brief_of).collect())
    }

    fn comments(&self, issue: &IssueRef) -> Result<Vec<Comment>> {
        let mut statement = self.conn.prepare(
            "SELECT id, author, body, created_at FROM (
                 SELECT * FROM comments WHERE repo = ?1 AND number = ?2
                 ORDER BY created_at DESC, id DESC LIMIT ?3
             ) ORDER BY created_at, id",
        )?;
        let (repo, number) = key(issue);
        let rows = statement.query_map(params![repo, number, DETAIL_COMMENTS], |row| {
            let id: String = row.get(0)?;
            Ok(Comment {
                pending: id.starts_with("local-"),
                id,
                author: row.get(1)?,
                body: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

// A single-select option as `project_fields.options` holds it.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FieldOption {
    pub id: String,
    pub name: String,
}

// `(repo, number)` as the mirror's tables key an issue.
pub(crate) fn key(issue: &IssueRef) -> (&str, String) {
    (issue.repo.as_str(), issue.number.to_string())
}

// `count` numbered placeholders from `?first`, for an `IN (…)` list.
pub(crate) fn placeholders(first: usize, count: usize) -> String {
    (first..first + count)
        .map(|at| format!("?{at}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn repo_values(repos: &[RepoName]) -> impl Iterator<Item = Value> + '_ {
    repos
        .iter()
        .map(|repo| Value::Text(repo.as_str().to_owned()))
}

// A row of SUMMARY_COLUMNS.
fn summary(row: &Row) -> rusqlite::Result<IssueSummary> {
    let state: String = row.get(3)?;
    Ok(IssueSummary {
        issue: issue_ref(row, 0)?,
        title: row.get(2)?,
        state: parsed(3, IssueState::parse(&state), &state)?,
        labels: json_value(4, &row.get::<_, String>(4)?)?,
        assignees: json_value(5, &row.get::<_, String>(5)?)?,
        updated_at: row.get(6)?,
        pending: row.get(7)?,
    })
}

fn brief_of(summary: IssueSummary) -> IssueBrief {
    IssueBrief {
        issue: summary.issue,
        state: summary.state,
        title: summary.title,
        assignees: summary.assignees,
        updated_at: summary.updated_at,
    }
}

// The issue in columns `at` (repo) and `at + 1` (number).
fn issue_ref(row: &Row, at: usize) -> rusqlite::Result<IssueRef> {
    let text = format!(
        "{}#{}",
        row.get::<_, String>(at)?,
        row.get::<_, String>(at + 1)?
    );
    parsed(at, IssueRef::parse(&text), &text)
}

pub(crate) fn json_value<T: DeserializeOwned>(column: usize, json: &str) -> rusqlite::Result<T> {
    serde_json::from_str(json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

pub(crate) fn parsed<T>(column: usize, value: Option<T>, text: &str) -> rusqlite::Result<T> {
    value.ok_or_else(|| {
        let error = std::io::Error::other(format!("{text} isn't valid here"));
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}
