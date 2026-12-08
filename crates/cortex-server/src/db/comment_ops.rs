// Comment operations already applied, by the id the client made for each, so a resend after
// a lost answer is answered as it was the first time (docs/06 §10, Guest Comments).

use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{DbResult, now};

// What `user_id`'s operation `op_id` on `vault_id` answered, if it was applied.
pub fn reply(
    conn: &Connection,
    user_id: i64,
    vault_id: &str,
    op_id: &str,
) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT reply FROM comment_ops WHERE user_id = ?1 AND vault_id = ?2 AND op_id = ?3",
        params![user_id, vault_id, op_id],
        |row| row.get(0),
    )
    .optional()
}

pub fn record(
    conn: &Connection,
    user_id: i64,
    vault_id: &str,
    op_id: &str,
    reply: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO comment_ops (user_id, vault_id, op_id, reply, at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![user_id, vault_id, op_id, reply, now()],
    )?;
    Ok(())
}

pub fn delete_before(conn: &Connection, before: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM comment_ops WHERE at < ?1", [before])
}
