use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::api::GitHubApi;
use crate::error::{Error, Result};
use crate::model::Capabilities;
use crate::remote::Remote;
use crate::schema::open_db;

const BLOCKED_UNTIL: &str = "blocked_until";
const OAUTH_SCOPES: &str = "oauth_scopes";
// The classic-token scope that lets project items move (docs/04 §2).
const PROJECT_SCOPE: &str = "project";

// The Work-tier mirror of one vault, `.cortex/github.db` (docs/04 §3), never synced.
// Synchronous: hosts run it on their own thread or `spawn_blocking`.
pub struct Mirror {
    pub(crate) conn: Connection,
    // `None` without a token: reads and queued writes work, refresh and replay don't.
    pub(crate) api: Option<Box<dyn GitHubApi>>,
}

impl Mirror {
    pub fn open(db_path: &Path, api: Option<Box<dyn GitHubApi>>) -> Result<Self> {
        Ok(Self {
            conn: open_db(db_path)?,
            api,
        })
    }

    // Whether Status moves are allowed: some mirrored project lets this token change its
    // items, and a classic token holds the `project` scope.
    pub fn capabilities(&self) -> Result<Capabilities> {
        let can_update: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects WHERE can_update = 1)",
            [],
            |row| row.get(0),
        )?;
        let scoped = meta(&self.conn, OAUTH_SCOPES)?
            .is_none_or(|scopes| scopes.split(',').any(|scope| scope.trim() == PROJECT_SCOPE));
        Ok(Capabilities {
            status_moves: can_update && scoped,
        })
    }
}

// A client for one refresh or replay, holding off while a known rate limit lasts.
pub(crate) fn remote<'a>(
    conn: &Connection,
    api: Option<&'a dyn GitHubApi>,
    now: i64,
) -> Result<Remote<'a>> {
    let api = api.ok_or(Error::NoToken)?;
    let blocked = meta(conn, BLOCKED_UNTIL)?.and_then(|until| until.parse().ok());
    Ok(Remote::new(api, now, blocked))
}

// Keeps what GitHub said about its limits and the token's scopes for the next run.
pub(crate) fn keep(conn: &Connection, remote: &Remote) -> Result<()> {
    if let Some(until) = remote.blocked_until() {
        set_meta(conn, BLOCKED_UNTIL, &until.to_string())?;
    }
    if let Some(scopes) = remote.scopes() {
        set_meta(conn, OAUTH_SCOPES, &scopes)?;
    }
    Ok(())
}

fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    let value = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value)
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}
