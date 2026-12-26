// Rows of the `outbox` table.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use vault_core::IssueRef;

use crate::error::{Error, Result};
use crate::ops::{FieldConflict, OpPayload, OpStatus, Origin, OutboxFilter, OutboxOp};

const COLUMNS: &str = "seq, op_id, origin, target, payload_json, base_updated_at, status, error,
    conflict_json, created_at, attempts, next_attempt_at, maybe_sent";

// An op with what replay keeps beside it.
pub(crate) struct OpRow {
    pub seq: i64,
    pub op: OutboxOp,
    pub base_updated_at: Option<String>,
    // A create or comment an earlier attempt may have sent.
    pub maybe_sent: bool,
    pub conflict: Option<ConflictRecord>,
}

// What a conflict found: the remote `updated_at` then, and each field that differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ConflictRecord {
    pub updated_at: String,
    pub fields: Vec<FieldConflict>,
}

pub(crate) fn insert(
    conn: &Connection,
    op_id: &str,
    origin: Origin,
    target: &IssueRef,
    payload: &OpPayload,
    base_updated_at: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO outbox (op_id, origin, kind, target, payload_json, base_updated_at, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
        params![
            op_id,
            origin.as_str(),
            payload.kind(),
            target.to_string(),
            serde_json::to_string(payload)?,
            base_updated_at,
            now,
        ],
    )?;
    Ok(())
}

// Ops by `filter`, oldest first.
pub(crate) fn list(conn: &Connection, filter: &OutboxFilter) -> Result<Vec<OutboxOp>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM outbox
         WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR target = ?2)
         ORDER BY seq"
    ))?;
    let target = filter.target.map(ToString::to_string);
    let status = filter.status.map(OpStatus::as_str);
    let rows = statement.query_map(params![status, target], raw_row)?;
    rows.map(|row| Ok(op_row(row?)?.op)).collect()
}

// The ops on `target` not sent: pending, conflicted and failed, oldest first.
pub(crate) fn open_on(conn: &Connection, target: &IssueRef) -> Result<Vec<OutboxOp>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM outbox
         WHERE target = ?1 AND status <> 'sent' ORDER BY seq"
    ))?;
    let rows = statement.query_map([target.to_string()], raw_row)?;
    rows.map(|row| Ok(op_row(row?)?.op)).collect()
}

// The oldest pending op: replay is FIFO, so dependent ops stay in order.
pub(crate) fn next_pending(conn: &Connection) -> Result<Option<OpRow>> {
    let raw = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM outbox WHERE status = 'pending' ORDER BY seq LIMIT 1"),
            [],
            raw_row,
        )
        .optional()?;
    raw.map(op_row).transpose()
}

// Pending ops on `target`, or on every issue, oldest first.
pub(crate) fn pending(conn: &Connection, target: Option<&IssueRef>) -> Result<Vec<OpRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM outbox
         WHERE status = 'pending' AND (?1 IS NULL OR target = ?1) ORDER BY seq"
    ))?;
    let rows = statement.query_map([target.map(ToString::to_string)], raw_row)?;
    rows.map(|row| op_row(row?)).collect()
}

// Unsent sub-issue ops, whose payload names a second issue to renumber.
pub(crate) fn unsent_payloads(conn: &Connection) -> Result<Vec<(i64, OpPayload)>> {
    let mut statement = conn.prepare(
        "SELECT seq, payload_json FROM outbox
         WHERE status <> 'sent' AND kind IN ('sub_issue_add', 'sub_issue_remove')",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (seq, json) = row?;
        Ok((seq, serde_json::from_str(&json)?))
    })
    .collect()
}

pub(crate) fn find(conn: &Connection, op_id: &str) -> Result<Option<OpRow>> {
    let raw = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM outbox WHERE op_id = ?1"),
            [op_id],
            raw_row,
        )
        .optional()?;
    raw.map(op_row).transpose()
}

pub(crate) fn set_payload(conn: &Connection, seq: i64, payload: &OpPayload) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET payload_json = ?2 WHERE seq = ?1",
        params![seq, serde_json::to_string(payload)?],
    )?;
    Ok(())
}

pub(crate) fn retarget(conn: &Connection, old: &IssueRef, new: &IssueRef) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET target = ?2 WHERE target = ?1",
        [old.to_string(), new.to_string()],
    )?;
    Ok(())
}

pub(crate) fn mark(
    conn: &Connection,
    seq: i64,
    status: OpStatus,
    error: Option<&str>,
    conflict: Option<&ConflictRecord>,
) -> Result<()> {
    let conflict = conflict.map(serde_json::to_string).transpose()?;
    conn.execute(
        "UPDATE outbox SET status = ?2, error = ?3, conflict_json = ?4 WHERE seq = ?1",
        params![seq, status.as_str(), error, conflict],
    )?;
    Ok(())
}

// Leaves the op pending until `next_attempt_at`, with why it waits.
pub(crate) fn retry_later(
    conn: &Connection,
    seq: i64,
    attempts: u32,
    next_attempt_at: i64,
    error: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET attempts = ?2, next_attempt_at = ?3, error = ?4 WHERE seq = ?1",
        params![seq, attempts, next_attempt_at, error],
    )?;
    Ok(())
}

pub(crate) fn set_maybe_sent(conn: &Connection, seq: i64, maybe_sent: bool) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET maybe_sent = ?2 WHERE seq = ?1",
        params![seq, maybe_sent],
    )?;
    Ok(())
}

// Puts a conflicted op back in line over a new base, as if just queued.
pub(crate) fn rebase(
    conn: &Connection,
    seq: i64,
    payload: &OpPayload,
    base_updated_at: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET payload_json = ?2, base_updated_at = ?3, status = 'pending', error = NULL,
         conflict_json = NULL, attempts = 0, next_attempt_at = 0 WHERE seq = ?1",
        params![seq, serde_json::to_string(payload)?, base_updated_at],
    )?;
    Ok(())
}

pub(crate) fn delete(conn: &Connection, seq: i64) -> Result<()> {
    conn.execute("DELETE FROM outbox WHERE seq = ?1", [seq])?;
    Ok(())
}

// A row's columns before its JSON is read.
struct RawRow {
    seq: i64,
    op_id: String,
    origin: String,
    target: String,
    payload: String,
    base_updated_at: Option<String>,
    status: String,
    error: Option<String>,
    conflict: Option<String>,
    created_at: i64,
    attempts: u32,
    next_attempt_at: i64,
    maybe_sent: bool,
}

fn raw_row(row: &Row) -> rusqlite::Result<RawRow> {
    Ok(RawRow {
        seq: row.get(0)?,
        op_id: row.get(1)?,
        origin: row.get(2)?,
        target: row.get(3)?,
        payload: row.get(4)?,
        base_updated_at: row.get(5)?,
        status: row.get(6)?,
        error: row.get(7)?,
        conflict: row.get(8)?,
        created_at: row.get(9)?,
        attempts: row.get(10)?,
        next_attempt_at: row.get(11)?,
        maybe_sent: row.get(12)?,
    })
}

fn op_row(raw: RawRow) -> Result<OpRow> {
    let corrupt = |what: &str| Error::Invalid(format!("outbox op {} has {what}", raw.op_id));
    let conflict: Option<ConflictRecord> = raw
        .conflict
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let op = OutboxOp {
        origin: Origin::parse(&raw.origin).ok_or_else(|| corrupt("an unknown origin"))?,
        target: IssueRef::parse(&raw.target).ok_or_else(|| corrupt("a malformed target"))?,
        payload: serde_json::from_str(&raw.payload)?,
        status: OpStatus::parse(&raw.status).ok_or_else(|| corrupt("an unknown status"))?,
        error: raw.error,
        conflicts: conflict
            .as_ref()
            .map(|record| record.fields.clone())
            .unwrap_or_default(),
        created_at: raw.created_at,
        attempts: raw.attempts,
        next_attempt_at: raw.next_attempt_at,
        op_id: raw.op_id,
    };
    Ok(OpRow {
        seq: raw.seq,
        op,
        base_updated_at: raw.base_updated_at,
        maybe_sent: raw.maybe_sent,
        conflict,
    })
}
