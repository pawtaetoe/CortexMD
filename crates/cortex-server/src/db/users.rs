use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{DbResult, now};

// A user: `name` is the slug that names their devices and handoffs, `display_name` the
// name people see. A guest has no vault: their `vault_id` is empty, so read it through
// `vault()`. (It stays a `String` for the app's tests, which pair against this crate.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRow {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub email: String,
    pub vault_id: String,
    pub admin: bool,
    pub guest: bool,
    pub created_at: i64,
}

impl UserRow {
    // Their personal vault; none for a guest.
    pub fn vault(&self) -> Option<&str> {
        (!self.guest).then_some(self.vault_id.as_str())
    }
}

// A user as the admin's People list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRow {
    pub user: UserRow,
    // Live devices.
    pub devices: i64,
    pub invite_pending: bool,
}

pub struct NewUser<'a> {
    pub name: &'a str,
    pub display_name: &'a str,
    pub email: &'a str,
    pub vault_id: Option<&'a str>,
    pub admin: bool,
}

const COLUMNS: &str = "id, name, display_name, email, vault_id, admin, guest, created_at";

fn user(row: &Row) -> DbResult<UserRow> {
    Ok(UserRow {
        id: row.get(0)?,
        name: row.get(1)?,
        display_name: row.get(2)?,
        email: row.get(3)?,
        vault_id: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
        admin: row.get(5)?,
        guest: row.get(6)?,
        created_at: row.get(7)?,
    })
}

pub fn any(conn: &Connection) -> DbResult<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get(0))
}

pub fn all(conn: &Connection) -> DbResult<Vec<UserRow>> {
    let mut statement = conn.prepare(&format!("SELECT {COLUMNS} FROM users ORDER BY id"))?;
    statement.query_map([], user)?.collect()
}

pub fn people(conn: &Connection) -> DbResult<Vec<PersonRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS},
            (SELECT count(*) FROM devices d WHERE d.user_id = users.id AND d.revoked = 0),
            EXISTS (
                SELECT 1 FROM login_codes c
                WHERE c.user_id = users.id AND c.kind = 'invite' AND c.expires_at > ?1
            )
        FROM users
        ORDER BY id"
    ))?;
    statement
        .query_map([now()], |row| {
            Ok(PersonRow {
                user: user(row)?,
                devices: row.get(8)?,
                invite_pending: row.get(9)?,
            })
        })?
        .collect()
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

// `email` must already be lower-cased, as the unique index compares `lower(email)`.
pub fn by_email(conn: &Connection, email: &str) -> DbResult<Option<UserRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM users WHERE lower(email) = ?1"),
        [email],
        user,
    )
    .optional()
}

pub fn name_taken(conn: &Connection, name: &str) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE name = ?1)",
        [name],
        |row| row.get(0),
    )
}

// A guest is a user without a vault.
pub fn insert(conn: &Connection, new: &NewUser) -> DbResult<i64> {
    conn.execute(
        "INSERT INTO users (name, display_name, email, vault_id, admin, guest, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            new.name,
            new.display_name,
            new.email,
            new.vault_id,
            new.admin,
            new.vault_id.is_none(),
            now(),
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

// Whether a user `id` was there to rename.
pub fn set_display_name(conn: &Connection, id: i64, display_name: &str) -> DbResult<bool> {
    let changed = conn.execute(
        "UPDATE users SET display_name = ?2 WHERE id = ?1",
        params![id, display_name],
    )?;
    Ok(changed == 1)
}

// The user at `email` (lower-cased) and their password hash, if they have one.
pub fn password_by_email(conn: &Connection, email: &str) -> DbResult<Option<(i64, String)>> {
    conn.query_row(
        "SELECT id, password_hash FROM users
        WHERE lower(email) = ?1 AND password_hash IS NOT NULL",
        [email],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

// `id`'s password hash; `None` without one or without the user.
pub fn password_hash(conn: &Connection, id: i64) -> DbResult<Option<String>> {
    conn.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        [id],
        |row| row.get(0),
    )
    .optional()
    .map(Option::flatten)
}

// The ids of the users who have a password.
pub fn with_password(conn: &Connection) -> DbResult<HashSet<i64>> {
    let mut statement = conn.prepare("SELECT id FROM users WHERE password_hash IS NOT NULL")?;
    statement.query_map([], |row| row.get(0))?.collect()
}

// Whether a user `id` was there to set the password of.
pub fn set_password_hash(conn: &Connection, id: i64, password_hash: &str) -> DbResult<bool> {
    let changed = conn.execute(
        "UPDATE users SET password_hash = ?2 WHERE id = ?1",
        params![id, password_hash],
    )?;
    Ok(changed == 1)
}

// Gives a guest the vault `vault_id`; whether they were a guest.
pub fn promote(conn: &Connection, id: i64, vault_id: &str) -> DbResult<bool> {
    let changed = conn.execute(
        "UPDATE users SET guest = 0, vault_id = ?2 WHERE id = ?1 AND guest = 1",
        params![id, vault_id],
    )?;
    Ok(changed == 1)
}

// Deletes the user and, by cascade, their devices, agent tokens, codes and peers.
pub fn delete(conn: &Connection, id: i64) -> DbResult<()> {
    conn.execute("DELETE FROM users WHERE id = ?1", [id])?;
    Ok(())
}
