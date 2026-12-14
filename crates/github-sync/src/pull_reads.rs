// Pull requests as hosts read them from the mirror; nothing here reaches GitHub.

use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Row, params, params_from_iter};
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::error::{Error, Result};
use crate::mirror::Mirror;
use crate::model::{Checks, Comment, PullDetail, PullState, PullSummary, Review};
use crate::outbox;
use crate::reads::{DETAIL_COMMENTS, parsed, placeholders, repo_values};
use crate::tables::pull_number;

// Most pull requests one list holds.
const LIST_LIMIT: i64 = 1000;
// A pull request's columns as `summary` reads them, from `pull_requests p`.
const SUMMARY_COLUMNS: &str = "p.repo, p.number, p.title, p.state, p.draft, p.author, p.head,
    p.base, p.review, p.checks, p.updated_at, EXISTS (SELECT 1 FROM outbox o
    WHERE o.status = 'pending' AND o.kind = 'comment_on_pull'
    AND o.target = p.repo || '#' || p.number)";

impl Mirror {
    // The repositories' pull requests by most recently updated; `state` None for all. No
    // repositories, none.
    pub fn pulls(&self, repos: &[RepoName], state: Option<PullState>) -> Result<Vec<PullSummary>> {
        if repos.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM pull_requests p
             WHERE p.repo IN ({}) AND (?1 IS NULL OR p.state = ?1)
             ORDER BY p.updated_at DESC, p.repo, p.number DESC LIMIT ?2",
            placeholders(3, repos.len()),
        ))?;
        let mut values: Vec<Value> = vec![
            state.map(|state| state.as_str().to_owned()).into(),
            LIST_LIMIT.into(),
        ];
        values.extend(repo_values(repos));
        let rows = statement.query_map(params_from_iter(values), summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // One pull request with its last comments and open ops.
    pub fn pull(&self, pull: &IssueRef) -> Result<PullDetail> {
        let found = self
            .conn
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS}, p.body, p.created_at
                     FROM pull_requests p WHERE p.repo = ?1 AND p.number = ?2"
                ),
                params![pull.repo.as_str(), pull_number(pull)],
                |row| {
                    Ok(PullDetail {
                        summary: summary(row)?,
                        body: row.get(12)?,
                        created_at: row.get(13)?,
                        comments: Vec::new(),
                        ops: Vec::new(),
                    })
                },
            )
            .optional()?;
        let mut detail = found.ok_or_else(|| Error::NotFound(pull.to_string()))?;
        detail.comments = self.pull_comments(pull)?;
        detail.ops = outbox::open_on(&self.conn, pull)?;
        Ok(detail)
    }

    fn pull_comments(&self, pull: &IssueRef) -> Result<Vec<Comment>> {
        let mut statement = self.conn.prepare(
            "SELECT id, author, body, created_at FROM (
                 SELECT * FROM pr_comments WHERE repo = ?1 AND number = ?2
                 ORDER BY created_at DESC, id DESC LIMIT ?3
             ) ORDER BY created_at, id",
        )?;
        let values = params![pull.repo.as_str(), pull_number(pull), DETAIL_COMMENTS];
        let rows = statement.query_map(values, |row| {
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

// A row of SUMMARY_COLUMNS.
fn summary(row: &Row) -> rusqlite::Result<PullSummary> {
    let repo: String = row.get(0)?;
    let state: String = row.get(3)?;
    let review: Option<String> = row.get(8)?;
    let checks: Option<String> = row.get(9)?;
    Ok(PullSummary {
        pull: IssueRef {
            repo: parsed(0, RepoName::parse(&repo), &repo)?,
            number: IssueNumber::Real(row.get::<_, i64>(1)?.unsigned_abs()),
        },
        title: row.get(2)?,
        state: parsed(3, PullState::parse(&state), &state)?,
        draft: row.get(4)?,
        author: row.get(5)?,
        head: row.get(6)?,
        base: row.get(7)?,
        review: review
            .map(|text| parsed(8, Review::parse(&text), &text))
            .transpose()?,
        checks: checks
            .map(|text| parsed(9, Checks::parse(&text), &text))
            .transpose()?,
        updated_at: row.get(10)?,
        pending: row.get(11)?,
    })
}
