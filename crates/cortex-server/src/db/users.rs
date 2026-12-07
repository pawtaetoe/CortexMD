use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRow {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub vault_id: String,
    pub admin: bool,
}

const COLUMNS: &str = "id, name, email, vault_id, admin";

fn user(row: &Row) -> DbResult<UserRow> {
    Ok(UserRow {
        id: row.get(0)?,
        name: row.get(1)?,
        email: row.get(2)?,
        vault_id: row.get(3)?,
        admin: row.get(4)?,
    })
}

pub fn any(conn: &Connection) -> DbResult<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get(0))
}

pub fn all(conn: &Connection) -> DbResult<Vec<UserRow>> {
    let mut statement = conn.prepare(&format!("SELECT {COLUMNS} FROM users ORDER BY id"))?;
    statement.query_map([], user)?.collect()
}

pub fn by_name(conn: &Connection, name: &str) -> DbResult<Option<UserRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM users WHERE name = ?1"),
        [name],
        user,
    )
    .optional()
}

pub fn by_id(conn: &Connection, id: i64) -> DbResult<Option<UserRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM users WHERE id = ?1"),
        [id],
        user,
    )
    .optional()
}

pub fn by_vault(conn: &Connection, vault_id: &str) -> DbResult<Option<UserRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM users WHERE vault_id = ?1"),
        [vault_id],
        user,
    )
    .optional()
}

pub fn insert(
    conn: &Connection,
    name: &str,
    email: &str,
    vault_id: &str,
    admin: bool,
) -> DbResult<i64> {
    conn.execute(
        "INSERT INTO users (name, email, vault_id, admin, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, email, vault_id, admin, now()],
    )?;
    Ok(conn.last_insert_rowid())
}
