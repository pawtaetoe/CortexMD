// Invite and password-reset codes (docs/06 §3), kept only as hashes. A reset code is kind
// `signin`, the name it had when it signed a device in by email.

use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{DbResult, now};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginKind {
    Invite,
    SignIn,
}

impl LoginKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Invite => "invite",
            Self::SignIn => "signin",
        }
    }
}

// Stores a new code's hash for `user_id` until `expires_at`, dropping expired codes.
pub fn insert(
    conn: &Connection,
    code_hash: &str,
    user_id: i64,
    kind: LoginKind,
    expires_at: i64,
) -> DbResult<()> {
    conn.execute("DELETE FROM login_codes WHERE expires_at <= ?1", [now()])?;
    conn.execute(
        "INSERT INTO login_codes (code_hash, user_id, kind, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![code_hash, user_id, kind.as_str(), expires_at],
    )?;
    Ok(())
}

// Drops `user_id`'s open codes of `kind`, so a new one replaces them.
pub fn delete_of_user(conn: &Connection, user_id: i64, kind: LoginKind) -> DbResult<()> {
    conn.execute(
        "DELETE FROM login_codes WHERE user_id = ?1 AND kind = ?2",
        params![user_id, kind.as_str()],
    )?;
    Ok(())
}

// Uses up a live code in one statement, so it works at most once; its user, if it was live.
pub fn consume(conn: &Connection, code_hash: &str) -> DbResult<Option<i64>> {
    conn.query_row(
        "DELETE FROM login_codes
        WHERE code_hash = ?1 AND expires_at > ?2
        RETURNING user_id",
        params![code_hash, now()],
        |row| row.get(0),
    )
    .optional()
}
