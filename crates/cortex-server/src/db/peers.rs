// Each user's Peers (docs/06 §11). The account a peer links to is found by email on read,
// never stored.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerRow {
    pub id: String,
    pub name: String,
    pub email: String,
    // The server user with this email, if any.
    pub user: Option<String>,
    pub github_login: Option<String>,
}

pub struct NewPeer<'a> {
    pub id: &'a str,
    pub owner: i64,
    pub name: &'a str,
    pub email: &'a str,
    pub github_login: Option<&'a str>,
}

const SELECT: &str = "SELECT p.id, p.name, p.email, u.name, p.github_login
    FROM peers p
    LEFT JOIN users u ON lower(u.email) = lower(p.email)";

fn peer(row: &Row) -> DbResult<PeerRow> {
    Ok(PeerRow {
        id: row.get(0)?,
        name: row.get(1)?,
        email: row.get(2)?,
        user: row.get(3)?,
        github_login: row.get(4)?,
    })
}

pub fn of_owner(conn: &Connection, owner: i64) -> DbResult<Vec<PeerRow>> {
    let mut statement = conn.prepare(&format!(
        "{SELECT} WHERE p.owner = ?1 ORDER BY p.name COLLATE NOCASE, p.id"
    ))?;
    statement.query_map([owner], peer)?.collect()
}

pub fn get(conn: &Connection, owner: i64, id: &str) -> DbResult<Option<PeerRow>> {
    conn.query_row(
        &format!("{SELECT} WHERE p.owner = ?1 AND p.id = ?2"),
        params![owner, id],
        peer,
    )
    .optional()
}

// `email` must already be lower-cased.
pub fn by_email(conn: &Connection, owner: i64, email: &str) -> DbResult<Option<PeerRow>> {
    conn.query_row(
        &format!("{SELECT} WHERE p.owner = ?1 AND lower(p.email) = ?2"),
        params![owner, email],
        peer,
    )
    .optional()
}

pub fn insert(conn: &Connection, new: &NewPeer) -> DbResult<()> {
    conn.execute(
        "INSERT INTO peers (id, owner, name, email, github_login, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new.id,
            new.owner,
            new.name,
            new.email,
            new.github_login,
            now(),
        ],
    )?;
    Ok(())
}

// Rewrites the peer's fields; whether `owner` has a peer `id`.
pub fn update(
    conn: &Connection,
    owner: i64,
    id: &str,
    name: &str,
    email: &str,
    github_login: Option<&str>,
) -> DbResult<bool> {
    let changed = conn.execute(
        "UPDATE peers SET name = ?3, email = ?4, github_login = ?5 WHERE owner = ?1 AND id = ?2",
        params![owner, id, name, email, github_login],
    )?;
    Ok(changed == 1)
}

pub fn delete(conn: &Connection, owner: i64, id: &str) -> DbResult<bool> {
    let changed = conn.execute(
        "DELETE FROM peers WHERE owner = ?1 AND id = ?2",
        params![owner, id],
    )?;
    Ok(changed == 1)
}
