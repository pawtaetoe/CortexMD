use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{DbResult, now};

// Stores a new code's hash for `user_id` until `expires_at`, dropping expired codes.
pub fn insert(conn: &Connection, code_hash: &str, user_id: i64, expires_at: i64) -> DbResult<()> {
    conn.execute("DELETE FROM pairing_codes WHERE expires_at <= ?1", [now()])?;
    conn.execute(
        "INSERT INTO pairing_codes (code_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
        params![code_hash, user_id, expires_at],
    )?;
    Ok(())
}

// Uses up a live code in one statement, so it pairs at most once; its user, if it was live.
pub fn consume(conn: &Connection, code_hash: &str) -> DbResult<Option<i64>> {
    conn.query_row(
        "DELETE FROM pairing_codes
        WHERE code_hash = ?1 AND expires_at > ?2
        RETURNING user_id",
        params![code_hash, now()],
        |row| row.get(0),
    )
    .optional()
}
