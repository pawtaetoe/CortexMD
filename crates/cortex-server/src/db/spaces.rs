// Shared spaces and their members (docs/06 §2). Roles and agent access are stored as their
// text (`owner`, `read_write`, ...); the directory reads them into its own types.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceRow {
    pub vault_id: String,
    pub slug: String,
    pub name: String,
    pub agent_access: String,
    pub archived: bool,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
}

// A space's member as its members list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRow {
    pub user_id: i64,
    pub user: String,
    pub name: String,
    pub email: String,
    pub guest: bool,
    pub role: String,
}

const SPACE_COLUMNS: &str =
    "s.vault_id, s.slug, s.name, s.agent_access, s.archived, s.deleted_at, s.created_at";

fn space(row: &Row) -> DbResult<SpaceRow> {
    Ok(SpaceRow {
        vault_id: row.get(0)?,
        slug: row.get(1)?,
        name: row.get(2)?,
        agent_access: row.get(3)?,
        archived: row.get(4)?,
        deleted_at: row.get(5)?,
        created_at: row.get(6)?,
    })
}

pub fn insert(conn: &Connection, vault_id: &str, slug: &str, name: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO spaces (vault_id, slug, name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![vault_id, slug, name, now()],
    )?;
    Ok(())
}

pub fn slug_taken(conn: &Connection, slug: &str) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM spaces WHERE slug = ?1)",
        [slug],
        |row| row.get(0),
    )
}

// The space `vault_id`, deleted or not.
pub fn get(conn: &Connection, vault_id: &str) -> DbResult<Option<SpaceRow>> {
    conn.query_row(
        &format!("SELECT {SPACE_COLUMNS} FROM spaces s WHERE s.vault_id = ?1"),
        [vault_id],
        space,
    )
    .optional()
}

pub fn by_slug(conn: &Connection, slug: &str) -> DbResult<Option<SpaceRow>> {
    conn.query_row(
        &format!("SELECT {SPACE_COLUMNS} FROM spaces s WHERE s.slug = ?1"),
        [slug],
        space,
    )
    .optional()
}

// Every space, deleted ones too, by slug.
pub fn all(conn: &Connection) -> DbResult<Vec<SpaceRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SPACE_COLUMNS} FROM spaces s ORDER BY s.slug"
    ))?;
    statement.query_map([], space)?.collect()
}

// The spaces not deleted that `user_id` is a member of, with their role, by name.
pub fn of_user(conn: &Connection, user_id: i64) -> DbResult<Vec<(SpaceRow, String)>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SPACE_COLUMNS}, m.role
        FROM members m
        JOIN spaces s ON s.vault_id = m.vault_id
        WHERE m.user_id = ?1 AND s.deleted_at IS NULL
        ORDER BY s.name COLLATE NOCASE, s.slug"
    ))?;
    statement
        .query_map([user_id], |row| Ok((space(row)?, row.get(7)?)))?
        .collect()
}

// `user_id`'s role in the space `vault_id`, if a member.
pub fn role_of(conn: &Connection, vault_id: &str, user_id: i64) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT role FROM members WHERE vault_id = ?1 AND user_id = ?2",
        params![vault_id, user_id],
        |row| row.get(0),
    )
    .optional()
}

pub fn joined(conn: &Connection, vault_id: &str, user_id: i64) -> DbResult<Option<i64>> {
    conn.query_row(
        "SELECT added_at FROM members WHERE vault_id = ?1 AND user_id = ?2",
        params![vault_id, user_id],
        |row| row.get(0),
    )
    .optional()
}

// The owner's user id.
pub fn owner_id(conn: &Connection, vault_id: &str) -> DbResult<Option<i64>> {
    conn.query_row(
        "SELECT user_id FROM members WHERE vault_id = ?1 AND role = 'owner'",
        [vault_id],
        |row| row.get(0),
    )
    .optional()
}

pub fn set_name(conn: &Connection, vault_id: &str, name: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE spaces SET name = ?2 WHERE vault_id = ?1",
        params![vault_id, name],
    )?;
    Ok(())
}

pub fn set_agent_access(conn: &Connection, vault_id: &str, agent_access: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE spaces SET agent_access = ?2 WHERE vault_id = ?1",
        params![vault_id, agent_access],
    )?;
    Ok(())
}

pub fn archive(conn: &Connection, vault_id: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE spaces SET archived = 1 WHERE vault_id = ?1",
        [vault_id],
    )?;
    Ok(())
}

// Marks the space deleted at `at`, or live again with `None`.
pub fn set_deleted(conn: &Connection, vault_id: &str, at: Option<i64>) -> DbResult<()> {
    conn.execute(
        "UPDATE spaces SET deleted_at = ?2 WHERE vault_id = ?1",
        params![vault_id, at],
    )?;
    Ok(())
}

// Spaces deleted before `before`.
pub fn deleted_before(conn: &Connection, before: i64) -> DbResult<Vec<SpaceRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SPACE_COLUMNS} FROM spaces s WHERE s.deleted_at < ?1 ORDER BY s.slug"
    ))?;
    statement.query_map([before], space)?.collect()
}

// Removes the space's row and, by cascade, its members and linked repositories.
pub fn delete(conn: &Connection, vault_id: &str) -> DbResult<()> {
    conn.execute("DELETE FROM spaces WHERE vault_id = ?1", [vault_id])?;
    Ok(())
}

// The space's members: the owner, then editors, then viewers, each by name.
pub fn members(conn: &Connection, vault_id: &str) -> DbResult<Vec<MemberRow>> {
    let mut statement = conn.prepare(
        "SELECT u.id, u.name, u.display_name, u.email, u.guest, m.role
        FROM members m
        JOIN users u ON u.id = m.user_id
        WHERE m.vault_id = ?1
        ORDER BY
            CASE m.role WHEN 'owner' THEN 0 WHEN 'editor' THEN 1 ELSE 2 END,
            u.display_name COLLATE NOCASE,
            u.name",
    )?;
    statement
        .query_map([vault_id], |row| {
            Ok(MemberRow {
                user_id: row.get(0)?,
                user: row.get(1)?,
                name: row.get(2)?,
                email: row.get(3)?,
                guest: row.get(4)?,
                role: row.get(5)?,
            })
        })?
        .collect()
}

pub fn add_member(conn: &Connection, vault_id: &str, user_id: i64, role: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO members (vault_id, user_id, role, added_at) VALUES (?1, ?2, ?3, ?4)",
        params![vault_id, user_id, role, now()],
    )?;
    Ok(())
}

pub fn set_role(conn: &Connection, vault_id: &str, user_id: i64, role: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE members SET role = ?3 WHERE vault_id = ?1 AND user_id = ?2",
        params![vault_id, user_id, role],
    )?;
    Ok(())
}

pub fn remove_member(conn: &Connection, vault_id: &str, user_id: i64) -> DbResult<()> {
    conn.execute(
        "DELETE FROM members WHERE vault_id = ?1 AND user_id = ?2",
        params![vault_id, user_id],
    )?;
    Ok(())
}

// Links `repo` to the space; a name already linked, in any case, stays as it was.
pub fn add_repo(conn: &Connection, vault_id: &str, repo: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO space_repos (vault_id, repo, added_at) VALUES (?1, ?2, ?3)
        ON CONFLICT (vault_id, repo) DO NOTHING",
        params![vault_id, repo, now()],
    )?;
    Ok(())
}

// Unlinks `repo`, matched ignoring case.
pub fn remove_repo(conn: &Connection, vault_id: &str, repo: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM space_repos WHERE vault_id = ?1 AND repo = ?2",
        params![vault_id, repo],
    )?;
    Ok(())
}

// The space's linked repositories, in the order they were linked.
pub fn repos(conn: &Connection, vault_id: &str) -> DbResult<Vec<String>> {
    let mut statement =
        conn.prepare("SELECT repo FROM space_repos WHERE vault_id = ?1 ORDER BY rowid")?;
    statement.query_map([vault_id], |row| row.get(0))?.collect()
}

// `(vault_id, repo)` for every space `user_id` is a member of, each space's in link order.
pub fn repos_of_user(conn: &Connection, user_id: i64) -> DbResult<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT r.vault_id, r.repo
        FROM members m
        JOIN space_repos r ON r.vault_id = m.vault_id
        WHERE m.user_id = ?1
        ORDER BY r.vault_id, r.rowid",
    )?;
    statement
        .query_map([user_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

// The spaces `user_id` owns, deleted ones too.
pub fn owned_by(conn: &Connection, user_id: i64) -> DbResult<Vec<SpaceRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SPACE_COLUMNS}
        FROM members m
        JOIN spaces s ON s.vault_id = m.vault_id
        WHERE m.user_id = ?1 AND m.role = 'owner'"
    ))?;
    statement.query_map([user_id], space)?.collect()
}

// Who takes over the space from its owner `owner_id`: a full user, editors before viewers,
// the longest-standing first.
pub fn successor(conn: &Connection, vault_id: &str, owner_id: i64) -> DbResult<Option<i64>> {
    conn.query_row(
        "SELECT m.user_id
        FROM members m
        JOIN users u ON u.id = m.user_id
        WHERE m.vault_id = ?1 AND m.user_id != ?2 AND u.guest = 0
        ORDER BY CASE m.role WHEN 'editor' THEN 0 ELSE 1 END, m.added_at, m.user_id
        LIMIT 1",
        params![vault_id, owner_id],
        |row| row.get(0),
    )
    .optional()
}
