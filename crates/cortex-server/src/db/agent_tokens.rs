use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{DbResult, now};

// `last_used_at` is rewritten at most this often, so tool calls don't each write.
const USED_RESOLUTION_SECS: i64 = 60;

// An agent token, as `tokens list` shows it; never its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentTokenRow {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked: bool,
}

// What checking a presented agent token needs.
pub struct AgentCredential {
    pub user_id: i64,
    pub token_hash: String,
    pub revoked: bool,
}

pub fn insert(
    conn: &Connection,
    id: &str,
    user_id: i64,
    name: &str,
    token_hash: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO agent_tokens (id, user_id, name, token_hash, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, user_id, name, token_hash, now()],
    )?;
    Ok(())
}

pub fn credential(conn: &Connection, id: &str) -> DbResult<Option<AgentCredential>> {
    conn.query_row(
        "SELECT user_id, token_hash, revoked FROM agent_tokens WHERE id = ?1",
        [id],
        |row| {
            Ok(AgentCredential {
                user_id: row.get(0)?,
                token_hash: row.get(1)?,
                revoked: row.get(2)?,
            })
        },
    )
    .optional()
}

// `user_id`'s tokens, the revoked ones too if `with_revoked`.
pub fn of_user(
    conn: &Connection,
    user_id: i64,
    with_revoked: bool,
) -> DbResult<Vec<AgentTokenRow>> {
    let mut statement = conn.prepare(
        "SELECT id, name, created_at, last_used_at, revoked
        FROM agent_tokens
        WHERE user_id = ?1 AND (?2 OR revoked = 0)
        ORDER BY created_at, id",
    )?;
    statement
        .query_map(params![user_id, with_revoked], |row| {
            Ok(AgentTokenRow {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                last_used_at: row.get(3)?,
                revoked: row.get(4)?,
            })
        })?
        .collect()
}

// Whether a live token by that id, of `user_id` if given, is now revoked.
pub fn revoke(conn: &Connection, id: &str, user_id: Option<i64>) -> DbResult<bool> {
    let changed = conn.execute(
        "UPDATE agent_tokens SET revoked = 1
        WHERE id = ?1 AND revoked = 0 AND (?2 IS NULL OR user_id = ?2)",
        params![id, user_id],
    )?;
    Ok(changed == 1)
}

// Revokes every live token of `user_id`.
pub fn revoke_all_of(conn: &Connection, user_id: i64) -> DbResult<()> {
    conn.execute(
        "UPDATE agent_tokens SET revoked = 1 WHERE user_id = ?1 AND revoked = 0",
        params![user_id],
    )?;
    Ok(())
}

pub fn touch(conn: &Connection, id: &str) -> DbResult<()> {
    let at = now();
    conn.execute(
        "UPDATE agent_tokens SET last_used_at = ?2
        WHERE id = ?1 AND (last_used_at IS NULL OR last_used_at < ?3)",
        params![id, at, at - USED_RESOLUTION_SECS],
    )?;
    Ok(())
}
