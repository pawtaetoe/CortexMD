// Markers of the vault lists, made by triggers (`migrations`): one a server doesn't know is from
// after the backup it was restored from, or from another server.

use rusqlite::{Connection, OptionalExtension};

use crate::db::DbResult;

// The newest marker, which a list read before it belongs to.
pub fn newest(conn: &Connection) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT marker FROM list_markers ORDER BY id DESC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
}

pub fn is_known(conn: &Connection, marker: &str) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM list_markers WHERE marker = ?1)",
        [marker],
        |row| row.get(0),
    )
}
