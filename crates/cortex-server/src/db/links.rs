// Public links and what serving them keeps (docs/06 §10, Public Links). Levels, scopes and
// states are stored as their text; the domain reads them into its own types.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRow {
    pub link_id: String,
    pub page_id: String,
    pub vault_id: String,
    pub code_hash: String,
    pub slug: String,
    pub name: Option<String>,
    pub password_hash: Option<String>,
    pub password_strong: bool,
    pub show_preview: bool,
    pub scope: String,
    pub level: String,
    pub expires_at: Option<i64>,
    pub active: bool,
    pub suspended_at: Option<i64>,
    pub key: Vec<u8>,
    pub upload_bytes: i64,
    pub created_at: i64,
}

const COLUMNS: &str = "link_id, page_id, vault_id, code_hash, slug, name, password_hash,
    password_strong, show_preview, scope, level, expires_at, state = 'active', suspended_at, key,
    upload_bytes, created_at";

fn link(row: &Row) -> DbResult<LinkRow> {
    Ok(LinkRow {
        link_id: row.get(0)?,
        page_id: row.get(1)?,
        vault_id: row.get(2)?,
        code_hash: row.get(3)?,
        slug: row.get(4)?,
        name: row.get(5)?,
        password_hash: row.get(6)?,
        password_strong: row.get(7)?,
        show_preview: row.get(8)?,
        scope: row.get(9)?,
        level: row.get(10)?,
        expires_at: row.get(11)?,
        active: row.get(12)?,
        suspended_at: row.get(13)?,
        key: row.get(14)?,
        upload_bytes: row.get(15)?,
        created_at: row.get(16)?,
    })
}

fn links_where(
    conn: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> DbResult<Vec<LinkRow>> {
    let sql =
        format!("SELECT {COLUMNS} FROM share_links WHERE {filter} ORDER BY created_at, link_id");
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(args, link)?;
    rows.collect()
}

fn one(rows: Vec<LinkRow>) -> Option<LinkRow> {
    rows.into_iter().next()
}

pub fn insert(conn: &Connection, row: &LinkRow) -> DbResult<()> {
    conn.execute(
        "INSERT INTO share_links (link_id, page_id, vault_id, code_hash, slug, name,
             password_hash, password_strong, show_preview, scope, level, expires_at, key,
             created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            row.link_id,
            row.page_id,
            row.vault_id,
            row.code_hash,
            row.slug,
            row.name,
            row.password_hash,
            row.password_strong,
            row.show_preview,
            row.scope,
            row.level,
            row.expires_at,
            row.key,
            row.created_at,
        ],
    )?;
    Ok(())
}

// Stores what an owner may change on a link.
pub fn update(conn: &Connection, row: &LinkRow) -> DbResult<()> {
    conn.execute(
        "UPDATE share_links SET code_hash = ?2, slug = ?3, name = ?4, password_hash = ?5,
             password_strong = ?6, show_preview = ?7, scope = ?8, level = ?9, expires_at = ?10
         WHERE link_id = ?1",
        params![
            row.link_id,
            row.code_hash,
            row.slug,
            row.name,
            row.password_hash,
            row.password_strong,
            row.show_preview,
            row.scope,
            row.level,
            row.expires_at,
        ],
    )?;
    Ok(())
}

pub fn by_id(conn: &Connection, link_id: &str) -> DbResult<Option<LinkRow>> {
    links_where(conn, "link_id = ?1", [link_id]).map(one)
}

pub fn by_code_hash(conn: &Connection, code_hash: &str) -> DbResult<Option<LinkRow>> {
    links_where(conn, "code_hash = ?1", [code_hash]).map(one)
}

pub fn by_name(conn: &Connection, name: &str) -> DbResult<Option<LinkRow>> {
    links_where(conn, "name = ?1", [name]).map(one)
}

// Every link made from personal vault `vault_id`.
pub fn of_vault(conn: &Connection, vault_id: &str) -> DbResult<Vec<LinkRow>> {
    links_where(conn, "vault_id = ?1", [vault_id])
}

pub fn delete(conn: &Connection, link_id: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM share_links WHERE link_id = ?1", [link_id])? > 0)
}

// Ends every link of `page_id` in `vault_id`.
pub fn delete_page(conn: &Connection, vault_id: &str, page_id: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM share_links WHERE vault_id = ?1 AND page_id = ?2",
        params![vault_id, page_id],
    )?;
    Ok(())
}

pub fn delete_vault(conn: &Connection, vault_id: &str) -> DbResult<()> {
    conn.execute("DELETE FROM share_links WHERE vault_id = ?1", [vault_id])?;
    Ok(())
}

// Suspends (as of now) or resumes every link of `page_id` in `vault_id`.
pub fn set_active(conn: &Connection, vault_id: &str, page_id: &str, active: bool) -> DbResult<()> {
    conn.execute(
        "UPDATE share_links SET state = CASE WHEN ?3 THEN 'active' ELSE 'suspended' END,
             suspended_at = CASE WHEN ?3 THEN NULL ELSE coalesce(suspended_at, ?4) END
         WHERE vault_id = ?1 AND page_id = ?2",
        params![vault_id, page_id, active, now()],
    )?;
    Ok(())
}

pub fn delete_suspended_before(conn: &Connection, before: i64) -> DbResult<usize> {
    conn.execute(
        "DELETE FROM share_links WHERE state = 'suspended' AND suspended_at < ?1",
        [before],
    )
}

pub fn add_upload_bytes(conn: &Connection, link_id: &str, bytes: i64) -> DbResult<()> {
    conn.execute(
        "UPDATE share_links SET upload_bytes = upload_bytes + ?2 WHERE link_id = ?1",
        params![link_id, bytes],
    )?;
    Ok(())
}

pub fn insert_session(
    conn: &Connection,
    session_hash: &str,
    link_id: &str,
    expires_at: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO link_sessions (session_hash, link_id, expires_at) VALUES (?1, ?2, ?3)",
        params![session_hash, link_id, expires_at],
    )?;
    Ok(())
}

// Whether `session_hash` is a live session of `link_id` at `at`.
pub fn session_live(
    conn: &Connection,
    session_hash: &str,
    link_id: &str,
    at: i64,
) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM link_sessions
         WHERE session_hash = ?1 AND link_id = ?2 AND expires_at > ?3)",
        params![session_hash, link_id, at],
        |row| row.get(0),
    )
}

pub fn delete_sessions(conn: &Connection, link_id: &str) -> DbResult<()> {
    conn.execute("DELETE FROM link_sessions WHERE link_id = ?1", [link_id])?;
    Ok(())
}

pub fn delete_sessions_before(conn: &Connection, at: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM link_sessions WHERE expires_at <= ?1", [at])
}

pub fn insert_comment_key(
    conn: &Connection,
    link_id: &str,
    comment_id: &str,
    key_hash: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO link_comment_keys (link_id, comment_id, key_hash)
         VALUES (?1, ?2, ?3)",
        params![link_id, comment_id, key_hash],
    )?;
    Ok(())
}

pub fn comment_key_hashes(
    conn: &Connection,
    link_id: &str,
    comment_id: &str,
) -> DbResult<Vec<String>> {
    let mut statement = conn
        .prepare("SELECT key_hash FROM link_comment_keys WHERE link_id = ?1 AND comment_id = ?2")?;
    let rows = statement.query_map(params![link_id, comment_id], |row| row.get(0))?;
    rows.collect()
}

// The comments kept with `key_hash` through `link_id`.
pub fn comments_of_key(
    conn: &Connection,
    link_id: &str,
    key_hash: &str,
) -> DbResult<HashSet<String>> {
    let mut statement = conn
        .prepare("SELECT comment_id FROM link_comment_keys WHERE link_id = ?1 AND key_hash = ?2")?;
    let rows = statement.query_map(params![link_id, key_hash], |row| row.get(0))?;
    rows.collect()
}

pub fn delete_comment_key(
    conn: &Connection,
    link_id: &str,
    comment_id: &str,
    key_hash: &str,
) -> DbResult<()> {
    conn.execute(
        "DELETE FROM link_comment_keys WHERE link_id = ?1 AND comment_id = ?2 AND key_hash = ?3",
        params![link_id, comment_id, key_hash],
    )?;
    Ok(())
}

// Pages `link_id` created on UTC day `day`.
pub fn pages_on(conn: &Connection, link_id: &str, day: i64) -> DbResult<i64> {
    conn.query_row(
        "SELECT coalesce((SELECT pages FROM link_pages WHERE link_id = ?1 AND day = ?2), 0)",
        params![link_id, day],
        |row| row.get(0),
    )
}

pub fn add_page(conn: &Connection, link_id: &str, day: i64) -> DbResult<()> {
    conn.execute(
        "INSERT INTO link_pages (link_id, day, pages) VALUES (?1, ?2, 1)
         ON CONFLICT (link_id, day) DO UPDATE SET pages = pages + 1",
        params![link_id, day],
    )?;
    conn.execute(
        "DELETE FROM link_pages WHERE link_id = ?1 AND day < ?2",
        params![link_id, day],
    )?;
    Ok(())
}

pub fn record_base(conn: &Connection, link_id: &str, projected: &str, raw: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO link_bases (link_id, projected, raw, at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (link_id, projected) DO UPDATE SET raw = excluded.raw, at = excluded.at",
        params![link_id, projected, raw, now()],
    )?;
    Ok(())
}

pub fn raw_base(conn: &Connection, link_id: &str, projected: &str) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT raw FROM link_bases WHERE link_id = ?1 AND projected = ?2",
        params![link_id, projected],
        |row| row.get(0),
    )
    .optional()
}

// The owner's versions `link_id` was served, newest first, at most `limit`.
pub fn recent_bases(conn: &Connection, link_id: &str, limit: i64) -> DbResult<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT raw FROM link_bases WHERE link_id = ?1
         GROUP BY raw ORDER BY max(at) DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![link_id, limit], |row| row.get(0))?;
    rows.collect()
}

pub fn delete_bases_before(conn: &Connection, before: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM link_bases WHERE at < ?1", [before])
}

pub fn insert_upload(
    conn: &Connection,
    link_id: &str,
    guest_name: &str,
    owner_name: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO link_uploads (link_id, guest_name, owner_name) VALUES (?1, ?2, ?3)
         ON CONFLICT (link_id, guest_name) DO UPDATE SET owner_name = excluded.owner_name",
        params![link_id, guest_name, owner_name],
    )?;
    Ok(())
}

// `(guest name, owner name)` of each attachment uploaded through `link_id`.
pub fn uploads(conn: &Connection, link_id: &str) -> DbResult<Vec<(String, String)>> {
    let mut statement =
        conn.prepare("SELECT guest_name, owner_name FROM link_uploads WHERE link_id = ?1")?;
    let rows = statement.query_map([link_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}
