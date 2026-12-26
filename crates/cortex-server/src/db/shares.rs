// Page shares and what serving them keeps (docs/06 §10). Levels and states are stored as
// their text (`view`, `active`, ...); the directory reads them into its own types.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

// A share with the person it is made to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub page_id: String,
    pub vault_id: String,
    pub user_id: i64,
    pub user: String,
    pub name: String,
    pub email: String,
    pub guest: bool,
    pub level: String,
    pub active: bool,
    pub suspended_at: Option<i64>,
}

const SHARE_COLUMNS: &str = "s.page_id, s.vault_id, s.user_id, u.name, u.display_name, u.email,
    u.guest, s.level, s.state = 'active', s.suspended_at";

fn share(row: &Row) -> DbResult<ShareRow> {
    Ok(ShareRow {
        page_id: row.get(0)?,
        vault_id: row.get(1)?,
        user_id: row.get(2)?,
        user: row.get(3)?,
        name: row.get(4)?,
        email: row.get(5)?,
        guest: row.get(6)?,
        level: row.get(7)?,
        active: row.get(8)?,
        suspended_at: row.get(9)?,
    })
}

fn shares_where(
    conn: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> DbResult<Vec<ShareRow>> {
    let sql = format!(
        "SELECT {SHARE_COLUMNS} FROM shares s JOIN users u ON u.id = s.user_id
         WHERE {filter} ORDER BY s.vault_id, s.page_id, u.name"
    );
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(args, share)?;
    rows.collect()
}

// Shares `page_id` of `vault_id` with `user_id` at `level`, or changes the level of the share
// already made there. False when the page id is shared from another vault.
pub fn upsert(
    conn: &Connection,
    page_id: &str,
    vault_id: &str,
    user_id: i64,
    level: &str,
) -> DbResult<bool> {
    let changed = conn.execute(
        "INSERT INTO shares (page_id, vault_id, user_id, level, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (page_id, user_id) DO UPDATE SET level = excluded.level
         WHERE shares.vault_id = excluded.vault_id",
        params![page_id, vault_id, user_id, level, now()],
    )?;
    Ok(changed > 0)
}

pub fn get(conn: &Connection, page_id: &str, user_id: i64) -> DbResult<Option<ShareRow>> {
    shares_where(
        conn,
        "s.page_id = ?1 AND s.user_id = ?2",
        params![page_id, user_id],
    )
    .map(|rows| rows.into_iter().next())
}

// Every share made from `vault_id`.
pub fn of_vault(conn: &Connection, vault_id: &str) -> DbResult<Vec<ShareRow>> {
    shares_where(conn, "s.vault_id = ?1", [vault_id])
}

// Every share made to `user_id`.
pub fn of_user(conn: &Connection, user_id: i64) -> DbResult<Vec<ShareRow>> {
    shares_where(conn, "s.user_id = ?1", [user_id])
}

pub fn delete(conn: &Connection, vault_id: &str, page_id: &str, user_id: i64) -> DbResult<bool> {
    let deleted = conn.execute(
        "DELETE FROM shares WHERE vault_id = ?1 AND page_id = ?2 AND user_id = ?3",
        params![vault_id, page_id, user_id],
    )?;
    Ok(deleted > 0)
}

// Ends every share of `page_id` in `vault_id`.
pub fn delete_page(conn: &Connection, vault_id: &str, page_id: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM shares WHERE vault_id = ?1 AND page_id = ?2",
        params![vault_id, page_id],
    )?;
    Ok(())
}

// Ends every share made from `vault_id`.
pub fn delete_vault(conn: &Connection, vault_id: &str) -> DbResult<()> {
    conn.execute("DELETE FROM shares WHERE vault_id = ?1", [vault_id])?;
    Ok(())
}

// Suspends (`active` false, as of now) or resumes every share of `page_id` in `vault_id`.
pub fn set_active(conn: &Connection, vault_id: &str, page_id: &str, active: bool) -> DbResult<()> {
    conn.execute(
        "UPDATE shares SET state = CASE WHEN ?3 THEN 'active' ELSE 'suspended' END,
             suspended_at = CASE WHEN ?3 THEN NULL ELSE coalesce(suspended_at, ?4) END
         WHERE vault_id = ?1 AND page_id = ?2",
        params![vault_id, page_id, active, now()],
    )?;
    Ok(())
}

// Ends shares suspended before `before`.
pub fn delete_suspended_before(conn: &Connection, before: i64) -> DbResult<usize> {
    conn.execute(
        "DELETE FROM shares WHERE state = 'suspended' AND suspended_at < ?1",
        [before],
    )
}

pub fn set_page_path(
    conn: &Connection,
    vault_id: &str,
    page_id: &str,
    path: &str,
    title: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO page_paths (vault_id, page_id, path, title) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (vault_id, page_id) DO UPDATE SET path = excluded.path, title = excluded.title",
        params![vault_id, page_id, path, title],
    )?;
    Ok(())
}

// Where `page_id` was last found in `vault_id`, and its title then.
pub fn page_path(
    conn: &Connection,
    vault_id: &str,
    page_id: &str,
) -> DbResult<Option<(String, String)>> {
    conn.query_row(
        "SELECT path, title FROM page_paths WHERE vault_id = ?1 AND page_id = ?2",
        params![vault_id, page_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

pub fn key(conn: &Connection, user_id: i64) -> DbResult<Option<Vec<u8>>> {
    conn.query_row(
        "SELECT key FROM share_keys WHERE user_id = ?1",
        [user_id],
        |row| row.get(0),
    )
    .optional()
}

// Keeps the first key stored for `user_id`.
pub fn insert_key(conn: &Connection, user_id: i64, key: &[u8]) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO share_keys (user_id, key) VALUES (?1, ?2)",
        params![user_id, key],
    )?;
    Ok(())
}

// Notes that `user_id` was served `projected` for the owner's version `raw`.
pub fn record_base(conn: &Connection, user_id: i64, projected: &str, raw: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO share_bases (user_id, projected, raw, at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (user_id, projected) DO UPDATE SET raw = excluded.raw, at = excluded.at",
        params![user_id, projected, raw, now()],
    )?;
    Ok(())
}

pub fn raw_base(conn: &Connection, user_id: i64, projected: &str) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT raw FROM share_bases WHERE user_id = ?1 AND projected = ?2",
        params![user_id, projected],
        |row| row.get(0),
    )
    .optional()
}

// The owner's versions `user_id` was served, newest first, at most `limit`.
pub fn recent_bases(conn: &Connection, user_id: i64, limit: i64) -> DbResult<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT raw FROM share_bases WHERE user_id = ?1
         GROUP BY raw ORDER BY max(at) DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![user_id, limit], |row| row.get(0))?;
    rows.collect()
}

pub fn delete_bases_before(conn: &Connection, before: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM share_bases WHERE at < ?1", [before])
}

// An upload by `user_id` through the share root of `page_id` in `vault_id`.
pub struct Upload<'a> {
    pub vault_id: &'a str,
    pub page_id: &'a str,
    pub user_id: i64,
    pub guest_name: &'a str,
    pub owner_name: &'a str,
}

pub fn insert_upload(conn: &Connection, upload: &Upload) -> DbResult<()> {
    conn.execute(
        "INSERT INTO share_uploads (vault_id, page_id, user_id, guest_name, owner_name)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (vault_id, page_id, user_id, guest_name)
         DO UPDATE SET owner_name = excluded.owner_name",
        params![
            upload.vault_id,
            upload.page_id,
            upload.user_id,
            upload.guest_name,
            upload.owner_name,
        ],
    )?;
    Ok(())
}

// `(guest name, owner name)` of each attachment `user_id` uploaded through the share root of
// `page_id` in `vault_id`.
pub fn uploads(
    conn: &Connection,
    vault_id: &str,
    page_id: &str,
    user_id: i64,
) -> DbResult<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT guest_name, owner_name FROM share_uploads
         WHERE vault_id = ?1 AND page_id = ?2 AND user_id = ?3",
    )?;
    let rows = statement.query_map(params![vault_id, page_id, user_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    rows.collect()
}
