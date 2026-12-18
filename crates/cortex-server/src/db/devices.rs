use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{DbResult, now};

// `last_seen_at` is rewritten at most this often, so requests don't each write.
const SEEN_RESOLUTION_SECS: i64 = 60;

// A paired device, as `devices list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRow {
    pub device_id: String,
    pub user: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub revoked: bool,
}

// What checking a presented device token needs.
pub struct DeviceCredential {
    pub device_id: String,
    pub user_id: i64,
    pub token_hash: String,
    pub revoked: bool,
}

pub struct NewDevice<'a> {
    pub device_id: &'a str,
    pub user_id: i64,
    pub name: &'a str,
    pub selector: &'a str,
    pub token_hash: &'a str,
}

pub fn insert(conn: &Connection, device: &NewDevice) -> DbResult<()> {
    conn.execute(
        "INSERT INTO devices (device_id, user_id, name, selector, token_hash, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            device.device_id,
            device.user_id,
            device.name,
            device.selector,
            device.token_hash,
            now(),
        ],
    )?;
    Ok(())
}

pub fn exists(conn: &Connection, device_id: &str) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM devices WHERE device_id = ?1)",
        [device_id],
        |row| row.get(0),
    )
}

// Whether the device exists and isn't revoked.
pub fn is_live(conn: &Connection, device_id: &str) -> DbResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM devices WHERE device_id = ?1 AND revoked = 0)",
        [device_id],
        |row| row.get(0),
    )
}

pub fn credential(conn: &Connection, selector: &str) -> DbResult<Option<DeviceCredential>> {
    conn.query_row(
        "SELECT device_id, user_id, token_hash, revoked FROM devices WHERE selector = ?1",
        [selector],
        |row| {
            Ok(DeviceCredential {
                device_id: row.get(0)?,
                user_id: row.get(1)?,
                token_hash: row.get(2)?,
                revoked: row.get(3)?,
            })
        },
    )
    .optional()
}

// Every device, revoked ones too; or only `user_id`'s live ones.
pub fn all(conn: &Connection, of_user: Option<i64>) -> DbResult<Vec<DeviceRow>> {
    let mut statement = conn.prepare(
        "SELECT d.device_id, u.name, d.name, d.created_at, d.last_seen_at, d.revoked
        FROM devices d
        JOIN users u ON u.id = d.user_id
        WHERE ?1 IS NULL OR (d.user_id = ?1 AND d.revoked = 0)
        ORDER BY d.created_at, d.device_id",
    )?;
    statement
        .query_map([of_user], |row| {
            Ok(DeviceRow {
                device_id: row.get(0)?,
                user: row.get(1)?,
                name: row.get(2)?,
                created_at: row.get(3)?,
                last_seen_at: row.get(4)?,
                revoked: row.get(5)?,
            })
        })?
        .collect()
}

// Revokes a live device by that id, of `user_id` if given; its user, or `None` if there was
// no such live device.
pub fn revoke(conn: &Connection, device_id: &str, user_id: Option<i64>) -> DbResult<Option<i64>> {
    conn.query_row(
        "UPDATE devices SET revoked = 1
        WHERE device_id = ?1 AND revoked = 0 AND (?2 IS NULL OR user_id = ?2)
        RETURNING user_id",
        params![device_id, user_id],
        |row| row.get(0),
    )
    .optional()
}

// Revokes every live device of `user_id`.
pub fn revoke_all_of(conn: &Connection, user_id: i64) -> DbResult<()> {
    conn.execute(
        "UPDATE devices SET revoked = 1 WHERE user_id = ?1 AND revoked = 0",
        params![user_id],
    )?;
    Ok(())
}

pub fn touch(conn: &Connection, device_id: &str) -> DbResult<()> {
    let at = now();
    conn.execute(
        "UPDATE devices SET last_seen_at = ?2
        WHERE device_id = ?1 AND (last_seen_at IS NULL OR last_seen_at < ?3)",
        params![device_id, at, at - SEEN_RESOLUTION_SECS],
    )?;
    Ok(())
}
