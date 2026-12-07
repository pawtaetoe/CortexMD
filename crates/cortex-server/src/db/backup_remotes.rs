use rusqlite::{Connection, OptionalExtension, params};

use crate::db::DbResult;

pub fn set(conn: &Connection, vault_id: &str, url: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO backup_remotes (vault_id, url) VALUES (?1, ?2)
        ON CONFLICT (vault_id) DO UPDATE SET url = excluded.url",
        params![vault_id, url],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, vault_id: &str) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT url FROM backup_remotes WHERE vault_id = ?1",
        [vault_id],
        |row| row.get(0),
    )
    .optional()
}
