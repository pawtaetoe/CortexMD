use std::path::Path;

use rusqlite::{Connection, params};

use crate::actor::{Actor, ActorKind};
use crate::error::Result;
use crate::hash::RevHash;
use crate::path::VaultPath;

// Forward-only; index = target user_version - 1. Never edit a shipped entry.
const MIGRATIONS: &[&str] = &["CREATE TABLE history (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL,
        hash TEXT NOT NULL,
        replaced_at INTEGER NOT NULL,
        user TEXT NOT NULL,
        actor TEXT NOT NULL
    );
    CREATE INDEX history_by_path ON history (path, replaced_at DESC);
    CREATE INDEX history_by_hash ON history (hash);"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub hash: RevHash,
    pub replaced_at: i64,
    pub user: String,
    pub actor: ActorKind,
}

// Durable per-vault state in `.cortex/state.db` (WAL, synchronous=FULL).
pub struct StateDb {
    conn: Connection,
}

impl StateDb {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let mut db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<()> {
        let current: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        let tx = self.conn.transaction()?;
        for (version, sql) in (1_i64..).zip(MIGRATIONS).skip(current as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn record_history(
        &self,
        path: &VaultPath,
        hash: &RevHash,
        replaced_at: i64,
        actor: &Actor,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO history (path, hash, replaced_at, user, actor) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![path.as_str(), hash.as_str(), replaced_at, actor.user, actor.kind.as_str()],
        )?;
        Ok(())
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        let mut statement = self.conn.prepare(
            "SELECT hash, replaced_at, user, actor FROM history
             WHERE path = ?1 ORDER BY replaced_at DESC, id DESC",
        )?;
        let rows = statement.query_map([path.as_str()], |row| {
            let actor: String = row.get(3)?;
            Ok(HistoryEntry {
                hash: RevHash::from_stored(row.get(0)?),
                replaced_at: row.get(1)?,
                user: row.get(2)?,
                actor: ActorKind::parse(&actor).unwrap_or(ActorKind::Human),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Drops entries older than `cutoff`; returns blob hashes no longer referenced.
    pub fn prune_history(&mut self, cutoff: i64) -> Result<Vec<RevHash>> {
        let tx = self.conn.transaction()?;
        let orphaned = {
            let mut statement = tx.prepare(
                "SELECT DISTINCT hash FROM history h WHERE replaced_at < ?1
                 AND NOT EXISTS (SELECT 1 FROM history k WHERE k.hash = h.hash AND k.replaced_at >= ?1)",
            )?;
            let rows = statement.query_map([cutoff], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.execute("DELETE FROM history WHERE replaced_at < ?1", [cutoff])?;
        tx.commit()?;
        Ok(orphaned.into_iter().map(RevHash::from_stored).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> VaultPath {
        VaultPath::parse("projects/x.md").unwrap()
    }

    #[test]
    fn reopening_keeps_data_and_schema() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state.db");
        let actor = Actor::new("me", ActorKind::Agent);
        StateDb::open(&file)
            .unwrap()
            .record_history(&note(), &RevHash::of(b"v1"), 10, &actor)
            .unwrap();
        let history = StateDb::open(&file).unwrap().history(&note()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor, ActorKind::Agent);
    }

    #[test]
    fn prune_returns_only_unreferenced_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let actor = Actor::new("me", ActorKind::Human);
        let (old, shared) = (RevHash::of(b"old"), RevHash::of(b"shared"));
        db.record_history(&note(), &old, 10, &actor).unwrap();
        db.record_history(&note(), &shared, 10, &actor).unwrap();
        db.record_history(&note(), &shared, 100, &actor).unwrap();

        assert_eq!(db.prune_history(50).unwrap(), vec![old]);
        assert_eq!(db.history(&note()).unwrap().len(), 1);
    }
}
