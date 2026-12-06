use std::path::Path;

use rusqlite::{Connection, params};

use crate::actor::{Actor, ActorKind};
use crate::error::Result;
use crate::hash::RevHash;
use crate::path::VaultPath;

// Forward-only; index = target user_version - 1. Never edit a shipped entry.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE history (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL,
        hash TEXT NOT NULL,
        replaced_at INTEGER NOT NULL,
        user TEXT NOT NULL,
        actor TEXT NOT NULL
    );
    CREATE INDEX history_by_path ON history (path, replaced_at DESC);
    CREATE INDEX history_by_hash ON history (hash);",
    "CREATE TABLE journal (op_id INTEGER PRIMARY KEY, steps TEXT NOT NULL);",
    // `restore`: 1 when the replacing write restored a past version.
    // `replaced_by`: hash the replacing write produced; NULL for deletes and older rows.
    "ALTER TABLE history ADD COLUMN restore INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE history ADD COLUMN replaced_by TEXT;",
    // Pages moved to the Bin: one batch per page with its sub-pages, `top` marking the page
    // itself. Their bytes are the history blobs of `hash`.
    "CREATE TABLE bin (
        id INTEGER PRIMARY KEY,
        batch INTEGER NOT NULL,
        path TEXT NOT NULL,
        hash TEXT NOT NULL,
        title TEXT NOT NULL,
        top INTEGER NOT NULL,
        binned_at INTEGER NOT NULL
    );
    CREATE INDEX bin_by_batch ON bin (batch);",
    // Bin batch ids, never reused even after a batch leaves.
    "CREATE TABLE bin_batches (id INTEGER PRIMARY KEY AUTOINCREMENT);",
];

// A page in a Bin batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binned {
    pub path: VaultPath,
    pub hash: RevHash,
    pub title: String,
    // The page that was binned, rather than one of its sub-pages.
    pub top: bool,
}

// What a commit does to the Bin, in its own transaction.
#[derive(Clone, Debug, Default)]
pub enum BinChange {
    #[default]
    None,
    // A new batch of the pages being deleted.
    Add(Vec<Binned>),
    // A batch restored or removed.
    Remove(i64),
}

// One Bin batch, by its top page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinEntry {
    pub batch: i64,
    pub pages: Vec<Binned>,
    pub binned_at: i64,
}

// A replaced version to record in history.
pub struct Archived {
    pub path: VaultPath,
    pub hash: RevHash,
    // What replaced it; `None` for a delete.
    pub replaced_by: Option<RevHash>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub hash: RevHash,
    pub replaced_at: i64,
    pub user: String,
    pub actor: ActorKind,
    // The write that replaced this version restored a past one.
    pub restore: bool,
    // What that write produced; `None` for a delete or a row from before this was kept.
    pub replaced_by: Option<RevHash>,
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

    // Commit point of a multi-file op: journal steps, history rows and the Bin change in one
    // transaction. A batch added to the Bin gets a new id.
    pub fn begin_op(
        &mut self,
        steps_json: &str,
        archived: &[Archived],
        bin: &BinChange,
        replaced_at: i64,
        actor: &Actor,
    ) -> Result<i64> {
        let tx = self.conn.transaction()?;
        tx.execute("INSERT INTO journal (steps) VALUES (?1)", [steps_json])?;
        let op_id = tx.last_insert_rowid();
        match bin {
            BinChange::None => {}
            BinChange::Add(pages) => {
                tx.execute("INSERT INTO bin_batches DEFAULT VALUES", [])?;
                let batch = tx.last_insert_rowid();
                for page in pages {
                    tx.execute(
                        "INSERT INTO bin (batch, path, hash, title, top, binned_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            batch,
                            page.path.as_str(),
                            page.hash.as_str(),
                            page.title,
                            page.top,
                            replaced_at,
                        ],
                    )?;
                }
            }
            BinChange::Remove(batch) => {
                tx.execute("DELETE FROM bin WHERE batch = ?1", [batch])?;
            }
        }
        for entry in archived {
            tx.execute(
                "INSERT INTO history (path, hash, replaced_at, user, actor, restore, replaced_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    entry.path.as_str(),
                    entry.hash.as_str(),
                    replaced_at,
                    actor.user,
                    actor.kind.as_str(),
                    actor.restore,
                    entry.replaced_by.as_ref().map(RevHash::as_str),
                ],
            )?;
        }
        tx.commit()?;
        Ok(op_id)
    }

    pub fn finish_op(&self, op_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM journal WHERE op_id = ?1", [op_id])?;
        Ok(())
    }

    pub fn pending_ops(&self) -> Result<Vec<(i64, String)>> {
        let mut statement = self
            .conn
            .prepare("SELECT op_id, steps FROM journal ORDER BY op_id")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn history(&self, path: &VaultPath) -> Result<Vec<HistoryEntry>> {
        let mut statement = self.conn.prepare(
            "SELECT hash, replaced_at, user, actor, restore, replaced_by FROM history
             WHERE path = ?1 ORDER BY replaced_at DESC, id DESC",
        )?;
        let rows = statement.query_map([path.as_str()], |row| {
            let actor: String = row.get(3)?;
            Ok(HistoryEntry {
                hash: RevHash::from_stored(row.get(0)?),
                replaced_at: row.get(1)?,
                user: row.get(2)?,
                actor: ActorKind::parse(&actor).unwrap_or(ActorKind::Human),
                restore: row.get(4)?,
                replaced_by: row.get::<_, Option<String>>(5)?.map(RevHash::from_stored),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Every Bin batch, most recently binned first, each with its top page first.
    pub fn bin(&self) -> Result<Vec<BinEntry>> {
        let mut statement = self.conn.prepare(
            "SELECT batch, path, hash, title, top, binned_at FROM bin
             ORDER BY binned_at DESC, batch DESC, top DESC, path",
        )?;
        let rows = statement.query_map([], |row| {
            let path: String = row.get(1)?;
            Ok((
                row.get::<_, i64>(0)?,
                path,
                RevHash::from_stored(row.get(2)?),
                row.get::<_, String>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;
        let mut entries: Vec<BinEntry> = Vec::new();
        for row in rows {
            let (batch, path, hash, title, top, binned_at) = row?;
            // A row whose path no longer parses is skipped rather than failing the list.
            let Ok(path) = VaultPath::parse(&path) else {
                continue;
            };
            let page = Binned {
                path,
                hash,
                title,
                top,
            };
            match entries.last_mut() {
                Some(entry) if entry.batch == batch => entry.pages.push(page),
                _ => entries.push(BinEntry {
                    batch,
                    pages: vec![page],
                    binned_at,
                }),
            }
        }
        Ok(entries)
    }

    // Removes a batch without touching any file; false if there was none.
    pub fn forget_binned(&self, batch: i64) -> Result<bool> {
        let removed = self
            .conn
            .execute("DELETE FROM bin WHERE batch = ?1", [batch])?;
        Ok(removed > 0)
    }

    // Drops history entries and Bin batches older than `cutoff`; returns blob hashes no
    // longer referenced by either.
    pub fn prune_history(&mut self, cutoff: i64) -> Result<Vec<RevHash>> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM bin WHERE binned_at < ?1", [cutoff])?;
        let orphaned = {
            let mut statement = tx.prepare(
                "SELECT DISTINCT hash FROM history h WHERE replaced_at < ?1
                 AND NOT EXISTS (SELECT 1 FROM history k WHERE k.hash = h.hash AND k.replaced_at >= ?1)
                 AND NOT EXISTS (SELECT 1 FROM bin b WHERE b.hash = h.hash)",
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

    fn archive(db: &mut StateDb, hash: &RevHash, at: i64, actor: &Actor) -> i64 {
        let archived = [Archived {
            path: note(),
            hash: hash.clone(),
            replaced_by: None,
        }];
        db.begin_op("[]", &archived, &BinChange::None, at, actor)
            .unwrap()
    }

    #[test]
    fn reopening_keeps_data_and_schema() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state.db");
        let actor = Actor::new("me", ActorKind::Agent);
        let op_id = archive(
            &mut StateDb::open(&file).unwrap(),
            &RevHash::of(b"v1"),
            10,
            &actor,
        );

        let db = StateDb::open(&file).unwrap();
        let history = db.history(&note()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor, ActorKind::Agent);
        assert_eq!(db.pending_ops().unwrap(), vec![(op_id, "[]".to_owned())]);
        db.finish_op(op_id).unwrap();
        assert!(db.pending_ops().unwrap().is_empty());
    }

    #[test]
    fn prune_returns_only_unreferenced_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let actor = Actor::new("me", ActorKind::Human);
        let (old, shared) = (RevHash::of(b"old"), RevHash::of(b"shared"));
        archive(&mut db, &old, 10, &actor);
        archive(&mut db, &shared, 10, &actor);
        archive(&mut db, &shared, 100, &actor);

        assert_eq!(db.prune_history(50).unwrap(), vec![old]);
        assert_eq!(db.history(&note()).unwrap().len(), 1);
    }

    #[test]
    fn prune_drops_old_bin_batches_and_keeps_the_blobs_of_newer_ones() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let actor = Actor::new("me", ActorKind::Human);
        let binned = |hash: &RevHash| {
            BinChange::Add(vec![Binned {
                path: note(),
                hash: hash.clone(),
                title: "X".to_owned(),
                top: true,
            }])
        };
        let (old, kept) = (RevHash::of(b"old"), RevHash::of(b"kept"));
        db.begin_op("[]", &[], &binned(&old), 10, &actor).unwrap();
        // History of `kept` is old, but its Bin batch is not.
        archive(&mut db, &kept, 10, &actor);
        db.begin_op("[]", &[], &binned(&kept), 100, &actor).unwrap();

        assert_eq!(db.prune_history(50).unwrap(), Vec::<RevHash>::new());
        let bin = db.bin().unwrap();
        assert_eq!(bin.len(), 1);
        assert_eq!(bin[0].pages[0].hash, kept);
    }
}
