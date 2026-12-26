// A client's sync state in its `state.db` (docs/02 §4, Client State): bases per path,
// queued moves, and how far it has read the server's log.

use std::collections::HashMap;

use rusqlite::{Connection, Transaction, params};

use crate::error::Result;
use crate::store::hash::RevHash;
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::log::{meta, set_meta};

// `sync_meta` keys: the epoch of the server last synced with, and the `seq` read up to.
const SERVER_EPOCH: &str = "server_epoch";
const CURSOR: &str = "cursor";

// A move made here, still to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingMove {
    pub id: i64,
    pub from: String,
    pub to: String,
}

// Where the next manifest starts: `since`, with the epoch it belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub since: i64,
    pub epoch: Option<String>,
}

// A commit's client effects, in its transaction. A queued move takes its base along; a
// path never synced has no base and nothing to send.
pub(crate) fn record(tx: &Transaction, effects: &SyncEffects) -> Result<()> {
    if effects.queue_moves {
        for (from, to) in &effects.moves {
            let (from, to) = (from.as_str(), to.as_str());
            let queued = tx.execute(
                "INSERT INTO sync_moves (from_path, to_path)
                 SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM sync_bases WHERE path = ?1)",
                [from, to],
            )?;
            if queued > 0 {
                tx.execute("DELETE FROM sync_bases WHERE path = ?1", [to])?;
                tx.execute(
                    "UPDATE sync_bases SET path = ?2 WHERE path = ?1",
                    [from, to],
                )?;
            }
        }
    }
    for (path, base) in &effects.bases {
        set_base(tx, path.as_str(), base.as_ref())?;
    }
    Ok(())
}

pub(crate) fn bases(conn: &Connection) -> Result<HashMap<String, Base>> {
    let mut statement = conn.prepare("SELECT path, hash, seq FROM sync_bases")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            Base {
                hash: RevHash::from_stored(row.get(1)?),
                seq: row.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn base(conn: &Connection, path: &str) -> Result<Option<Base>> {
    let mut statement = conn.prepare_cached("SELECT hash, seq FROM sync_bases WHERE path = ?1")?;
    let mut rows = statement.query_map([path], |row| {
        Ok(Base {
            hash: RevHash::from_stored(row.get(0)?),
            seq: row.get(1)?,
        })
    })?;
    Ok(rows.next().transpose()?)
}

pub(crate) fn set_base(conn: &Connection, path: &str, base: Option<&Base>) -> Result<()> {
    match base {
        Some(base) => conn.execute(
            "INSERT INTO sync_bases (path, hash, seq) VALUES (?1, ?2, ?3)
             ON CONFLICT (path) DO UPDATE SET hash = excluded.hash, seq = excluded.seq",
            params![path, base.hash.as_str(), base.seq],
        )?,
        None => conn.execute("DELETE FROM sync_bases WHERE path = ?1", [path])?,
    };
    Ok(())
}

// Moves `from`'s base to `to`, replacing any there.
pub(crate) fn move_base(conn: &mut Connection, from: &str, to: &str) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM sync_bases WHERE path = ?1", [to])?;
    tx.execute(
        "UPDATE sync_bases SET path = ?2 WHERE path = ?1",
        [from, to],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn pending_moves(conn: &Connection) -> Result<Vec<PendingMove>> {
    let mut statement =
        conn.prepare("SELECT id, from_path, to_path FROM sync_moves ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok(PendingMove {
            id: row.get(0)?,
            from: row.get(1)?,
            to: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// The newest queued move's id; 0 with none queued.
pub(crate) fn last_move(conn: &Connection) -> Result<i64> {
    let id = conn.query_row("SELECT COALESCE(MAX(id), 0) FROM sync_moves", [], |row| {
        row.get(0)
    })?;
    Ok(id)
}

// Unqueues the moves queued after `id`.
pub(crate) fn drop_moves_after(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM sync_moves WHERE id > ?1", [id])?;
    Ok(())
}

pub(crate) fn drop_move(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM sync_moves WHERE id = ?1", [id])?;
    Ok(())
}

pub(crate) fn cursor(conn: &Connection) -> Result<Cursor> {
    Ok(Cursor {
        since: meta(conn, CURSOR)?
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        epoch: meta(conn, SERVER_EPOCH)?,
    })
}

pub(crate) fn set_cursor(conn: &mut Connection, cursor: &Cursor) -> Result<()> {
    let tx = conn.transaction()?;
    set_meta(&tx, CURSOR, &cursor.since.to_string())?;
    match &cursor.epoch {
        Some(epoch) => set_meta(&tx, SERVER_EPOCH, epoch)?,
        None => {
            tx.execute("DELETE FROM sync_meta WHERE key = ?1", [SERVER_EPOCH])?;
        }
    }
    tx.commit()?;
    Ok(())
}
