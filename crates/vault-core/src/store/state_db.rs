use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::Result;
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::path::VaultPath;
use crate::notes::portable::SlugRename;
use crate::store::hash::RevHash;
use crate::sync::client_state;
use crate::sync::effects::{Base, Logged, SyncEffects};
use crate::sync::log;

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
    // The newest version of each note the writer knows, its blob kept in history, so an
    // edit made by another app can still be undone. Exact paths; notes only.
    "CREATE TABLE note_heads (path TEXT PRIMARY KEY, hash TEXT NOT NULL) WITHOUT ROWID;
    CREATE INDEX note_heads_by_hash ON note_heads (hash);",
    // Startup renames whose links may still use the old name (docs/03 §2), recorded at the
    // rename's commit point. `op`: its journal op until that finishes. `listed`: once the
    // notes linking to it are in `link_referrers`, each with the version then read.
    "CREATE TABLE link_renames (
        id INTEGER PRIMARY KEY,
        from_slug TEXT NOT NULL,
        to_slug TEXT NOT NULL,
        exact INTEGER NOT NULL CHECK (exact IN (0, 1)),
        op INTEGER,
        listed INTEGER NOT NULL DEFAULT 0 CHECK (listed IN (0, 1))
    );
    CREATE TABLE link_referrers (
        rename INTEGER NOT NULL REFERENCES link_renames (id),
        path TEXT NOT NULL,
        hash TEXT NOT NULL,
        PRIMARY KEY (rename, path)
    ) WITHOUT ROWID;
    CREATE INDEX link_referrers_by_path ON link_referrers (path);",
    // Sync (docs/02 §4):
    // - `changes`: on a server, one row per committed write, delete or move, by `seq`.
    // - `sync_meta`: the server's `epoch` and `pruned_through`; a client's `server_epoch`
    //   and `cursor`.
    // - `sync_bases`: on a client, the version both sides last agreed on, per path.
    // - `sync_moves`: on a client, moves made here and not yet sent.
    "CREATE TABLE changes (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        path TEXT NOT NULL,
        hash TEXT,
        deleted INTEGER NOT NULL CHECK (deleted IN (0, 1)),
        renamed_from TEXT,
        committed_at INTEGER NOT NULL,
        CHECK ((deleted = 1) = (hash IS NULL))
    );
    CREATE INDEX changes_by_path ON changes (path, seq);
    CREATE INDEX changes_by_hash ON changes (hash);
    CREATE TABLE sync_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE sync_bases (
        path TEXT PRIMARY KEY,
        hash TEXT NOT NULL,
        seq INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE sync_moves (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        from_path TEXT NOT NULL,
        to_path TEXT NOT NULL
    );",
    // Pages with versions saved through a public link, by page id (docs/06 §10, Outside
    // Text), so the owner's agents are told their text is data.
    "CREATE TABLE external_pages (page_id TEXT PRIMARY KEY) WITHOUT ROWID;",
    // `external`: the version was of a page flagged by its path, so the flag can follow the
    // text to where it comes back.
    "ALTER TABLE history ADD COLUMN external INTEGER NOT NULL DEFAULT 0;
    UPDATE history SET external = 1 WHERE path IN (SELECT page_id FROM external_pages);
    CREATE INDEX history_external ON history (hash) WHERE external = 1;",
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
    // A batch restored, each page from its old path to where it lands.
    Restore(i64, Vec<(VaultPath, VaultPath)>),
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
    // `Some(at)`: another app replaced it, at `at`, rather than the op's actor.
    pub outside: Option<i64>,
}

// A note's head after an op: its new hash, or `None` once it is gone.
pub type Head = (VaultPath, Option<RevHash>);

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

// What an op's commit point records beside its journal steps.
pub struct OpRecord<'a> {
    pub archived: &'a [Archived],
    pub heads: &'a [Head],
    pub bin: &'a BinChange,
    // A startup rename, whose links are pending from then on.
    pub link: Option<&'a SlugRename>,
    pub replaced_at: i64,
    // A server's `changes` rows for the op; empty elsewhere.
    pub log: &'a [Logged],
    // A client's bases and queued moves.
    pub sync: &'a SyncEffects,
}

// What an op's commit point replaces that the op itself doesn't tell, kept so it can be
// undone; `None` where the op leaves it alone.
#[derive(Default)]
pub(crate) struct Before {
    bases: Vec<(VaultPath, Option<Base>)>,
    // The newest queued move and `changes` row.
    last_move: Option<i64>,
    last_change: Option<i64>,
    // The Bin batch it restores.
    binned: Option<BinEntry>,
}

// A startup rename whose links are still to be pointed at its new name.
#[derive(Debug)]
pub struct LinkRename {
    pub id: i64,
    pub slug: SlugRename,
    // Whether its linking notes are listed yet.
    pub listed: bool,
}

// A note still to point its links at rename `rename`, and its version when listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkReferrer {
    pub rename: i64,
    pub path: String,
    pub hash: RevHash,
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
        conn.pragma_update(None, "foreign_keys", "ON")?;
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

    // Commit point of a multi-file op: journal steps, history rows, note heads, the Bin
    // change and a startup rename's pending links in one transaction. A batch added to the
    // Bin gets a new id.
    pub fn begin_op(&mut self, steps_json: &str, op: &OpRecord, actor: &Actor) -> Result<i64> {
        let tx = self.conn.transaction()?;
        tx.execute("INSERT INTO journal (steps) VALUES (?1)", [steps_json])?;
        let op_id = tx.last_insert_rowid();
        if let Some(link) = op.link {
            tx.execute(
                "INSERT INTO link_renames (from_slug, to_slug, exact, op) VALUES (?1, ?2, ?3, ?4)",
                params![link.from, link.to, link.exact, op_id],
            )?;
        }
        // A page flagged by its path keeps the flag at its new one.
        for (from, to) in &op.sync.moves {
            tx.execute(
                "INSERT OR IGNORE INTO external_pages (page_id)
                 SELECT ?1 FROM external_pages WHERE page_id = ?2",
                [to.as_str(), from.as_str()],
            )?;
        }
        match op.bin {
            BinChange::None => {}
            BinChange::Add(pages) => add_bin_batch(&tx, pages, op.replaced_at)?,
            BinChange::Restore(batch, landed) => {
                for (from, to) in landed {
                    tx.execute(
                        "INSERT OR IGNORE INTO external_pages (page_id)
                         SELECT ?1 FROM bin b JOIN history v USING (path, hash)
                         WHERE b.batch = ?2 AND b.path = ?3 AND v.external = 1",
                        params![to.as_str(), batch, from.as_str()],
                    )?;
                }
                tx.execute("DELETE FROM bin WHERE batch = ?1", [batch])?;
            }
        }
        record(&tx, op.archived, op.heads, op.replaced_at, actor)?;
        log::append(&tx, op.log, op.replaced_at)?;
        client_state::record(&tx, op.sync)?;
        tx.commit()?;
        Ok(op_id)
    }

    // What `begin_op` is about to replace, read under the same write lock.
    pub(crate) fn before(&self, op: &OpRecord) -> Result<Before> {
        let mut before = Before::default();
        let mut based: Vec<&VaultPath> = op.sync.bases.iter().map(|(path, _)| path).collect();
        if op.sync.queue_moves {
            based.extend(op.sync.moves.iter().flat_map(|(from, to)| [from, to]));
            before.last_move = Some(client_state::last_move(&self.conn)?);
        }
        for path in based {
            let base = client_state::base(&self.conn, path.as_str())?;
            before.bases.push((path.clone(), base));
        }
        if !op.log.is_empty() {
            before.last_change = Some(log::max_seq(&self.conn)?);
        }
        if let BinChange::Restore(batch, _) = op.bin {
            before.binned = self.bin()?.into_iter().find(|entry| entry.batch == *batch);
        }
        Ok(before)
    }

    // Takes back what `begin_op` last recorded, `bin` its Bin change, and journals
    // `steps_json` in place of its steps. Its history rows stay, as in `undo_op`.
    pub(crate) fn begin_undo(
        &mut self,
        op_id: i64,
        steps_json: &str,
        heads: &[Head],
        bin: &BinChange,
        before: &Before,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE journal SET steps = ?2 WHERE op_id = ?1",
            params![op_id, steps_json],
        )?;
        record_heads(&tx, heads)?;
        settle_flags(&tx, heads)?;
        if let BinChange::Add(_) = bin {
            tx.execute(
                "DELETE FROM bin WHERE batch = (SELECT MAX(id) FROM bin_batches)",
                [],
            )?;
        }
        if let Some(entry) = &before.binned {
            insert_binned(&tx, entry.batch, &entry.pages, entry.binned_at)?;
        }
        if let Some(last) = before.last_change {
            log::drop_after(&tx, last)?;
        }
        if let Some(last) = before.last_move {
            client_state::drop_moves_after(&tx, last)?;
        }
        for (path, base) in &before.bases {
            client_state::set_base(&tx, path.as_str(), base.as_ref())?;
        }
        tx.commit()?;
        Ok(())
    }

    // A client's sync effects for a commit that changed no file.
    pub(crate) fn record_sync(&mut self, effects: &SyncEffects) -> Result<()> {
        let tx = self.conn.transaction()?;
        client_state::record(&tx, effects)?;
        tx.commit()?;
        Ok(())
    }

    // `changes` rows outside any op: files found changed on disk.
    pub(crate) fn log(&mut self, rows: &[Logged], at: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        log::append(&tx, rows, at)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    // Takes in changes another app made, which touch no file: their history rows and heads,
    // each outside delete as a one-page Bin batch, and Bin batches whose page came back.
    pub fn adopt(
        &mut self,
        archived: &[Archived],
        heads: &[Head],
        binned: &[Binned],
        forget: &[i64],
        now: i64,
        user: &str,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let actor = Actor::new(user, ActorKind::Outside);
        record(&tx, archived, heads, now, &actor)?;
        for (path, hash) in heads {
            if let Some(hash) = hash {
                flag_arrived(&tx, path, hash)?;
            }
        }
        for page in binned {
            add_bin_batch(&tx, std::slice::from_ref(page), now)?;
        }
        for batch in forget {
            tx.execute("DELETE FROM bin WHERE batch = ?1", [batch])?;
        }
        tx.commit()?;
        Ok(())
    }

    // The newest version of `path` the writer knows, if any.
    pub fn head(&self, path: &VaultPath) -> Result<Option<RevHash>> {
        let hash = self
            .conn
            .query_row(
                "SELECT hash FROM note_heads WHERE path = ?1",
                [path.as_str()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(hash.map(RevHash::from_stored))
    }

    // Every note head, by path.
    pub fn heads(&self) -> Result<HashMap<String, RevHash>> {
        let mut statement = self.conn.prepare("SELECT path, hash FROM note_heads")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (path, hash) = row?;
            Ok((path, RevHash::from_stored(hash)))
        })
        .collect()
    }

    // When `path`'s history last changed, or `None` if it has none.
    pub fn last_replaced_at(&self, path: &VaultPath) -> Result<Option<i64>> {
        let at = self.conn.query_row(
            "SELECT MAX(replaced_at) FROM history WHERE path = ?1",
            [path.as_str()],
            |row| row.get::<_, Option<i64>>(0),
        )?;
        Ok(at)
    }

    // The newest one-page Bin batch holding exactly this text, at any path, if any.
    pub fn lone_bin_batch_with(&self, hash: &RevHash) -> Result<Option<i64>> {
        let batch = self
            .conn
            .query_row(
                "SELECT batch FROM bin b WHERE hash = ?1
                 AND (SELECT COUNT(*) FROM bin c WHERE c.batch = b.batch) = 1
                 ORDER BY binned_at DESC, batch DESC LIMIT 1",
                [hash.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(batch)
    }

    // Whether a note other than `path` has this text as its head.
    pub fn has_head_elsewhere(&self, hash: &RevHash, path: &VaultPath) -> Result<bool> {
        let found = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM note_heads WHERE hash = ?1 AND path <> ?2)",
            [hash.as_str(), path.as_str()],
            |row| row.get(0),
        )?;
        Ok(found)
    }

    // Whether history, the Bin or a note head still needs the blob of `hash`.
    pub fn blob_referenced(&self, hash: &RevHash) -> Result<bool> {
        let found = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM history WHERE hash = ?1)
             OR EXISTS (SELECT 1 FROM bin WHERE hash = ?1)
             OR EXISTS (SELECT 1 FROM note_heads WHERE hash = ?1)",
            [hash.as_str()],
            |row| row.get(0),
        )?;
        Ok(found)
    }

    // Op ids are reused once their row goes, so a finished rename lets go of its op.
    pub fn finish_op(&mut self, op_id: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM journal WHERE op_id = ?1", [op_id])?;
        tx.execute("UPDATE link_renames SET op = NULL WHERE op = ?1", [op_id])?;
        tx.commit()?;
        Ok(())
    }

    // Ends a rename op that was undone on disk, setting the heads it changed back and dropping
    // the `moves` it queued and its `changes` rows; it has no links to point.
    pub(crate) fn undo_op(
        &mut self,
        op_id: i64,
        heads: &[Head],
        moves: &[(VaultPath, VaultPath)],
        before: &Before,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM journal WHERE op_id = ?1", [op_id])?;
        tx.execute("DELETE FROM link_renames WHERE op = ?1", [op_id])?;
        record_heads(&tx, heads)?;
        settle_flags(&tx, heads)?;
        for (from, to) in moves {
            client_state::undo_move(&tx, from.as_str(), to.as_str())?;
        }
        if let Some(last) = before.last_change {
            log::drop_after(&tx, last)?;
        }
        tx.commit()?;
        Ok(())
    }

    // Finished startup renames whose links are pending, in the order made.
    pub fn link_renames(&self) -> Result<Vec<LinkRename>> {
        let mut statement = self.conn.prepare(
            "SELECT id, from_slug, to_slug, exact, listed FROM link_renames
             WHERE op IS NULL ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(LinkRename {
                id: row.get(0)?,
                slug: SlugRename {
                    from: row.get(1)?,
                    to: row.get(2)?,
                    exact: row.get(3)?,
                },
                listed: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Records the notes linking to each rename, as `(rename, [(path, hash)])`, and marks the
    // renames listed, all at once.
    pub fn list_referrers(&mut self, listed: &[(i64, Vec<(String, RevHash)>)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (rename, referrers) in listed {
            for (path, hash) in referrers {
                tx.execute(
                    "INSERT OR IGNORE INTO link_referrers (rename, path, hash) VALUES (?1, ?2, ?3)",
                    params![rename, path, hash.as_str()],
                )?;
            }
            tx.execute("UPDATE link_renames SET listed = 1 WHERE id = ?1", [rename])?;
        }
        drop_unreferred(&tx)?;
        tx.commit()?;
        Ok(())
    }

    // Notes still to point their links at a rename, by path.
    pub fn link_referrers(&self) -> Result<Vec<LinkReferrer>> {
        let mut statement = self
            .conn
            .prepare("SELECT rename, path, hash FROM link_referrers ORDER BY path, rename")?;
        let rows = statement.query_map([], |row| {
            Ok(LinkReferrer {
                rename: row.get(0)?,
                path: row.get(1)?,
                hash: RevHash::from_stored(row.get(2)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // A note done with, its links pointed or left; renames no note waits on go with it.
    pub fn drop_referrer(&mut self, path: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM link_referrers WHERE path = ?1", [path])?;
        drop_unreferred(&tx)?;
        tx.commit()?;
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

    pub fn mark_external(&self, page_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO external_pages (page_id) VALUES (?1)",
            [page_id],
        )?;
        Ok(())
    }

    pub fn unmark_external(&self, page_id: &str) -> Result<()> {
        unmark_external(&self.conn, page_id)
    }

    pub fn is_external(&self, page_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM external_pages WHERE page_id = ?1)",
            [page_id],
            |row| row.get(0),
        )?)
    }

    // Flags `path` again if its past version `hash` was flagged by path.
    pub fn flag_as_before(&self, path: &VaultPath, hash: &RevHash) -> Result<()> {
        flag_as_before(&self.conn, path, hash)
    }

    pub fn flag_arrived(&self, path: &VaultPath, hash: &RevHash) -> Result<()> {
        flag_arrived(&self.conn, path, hash)
    }

    // Whether `path`'s past version `hash` was flagged by path.
    pub fn was_external(&self, path: &VaultPath, hash: &RevHash) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM history WHERE path = ?1 AND hash = ?2 AND external = 1)",
            [path.as_str(), hash.as_str()],
            |row| row.get(0),
        )?)
    }

    // The path of every note with a past version kept, in the vault still or not.
    pub fn past_paths(&self) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare("SELECT DISTINCT path FROM history")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
                 AND NOT EXISTS (SELECT 1 FROM bin b WHERE b.hash = h.hash)
                 AND NOT EXISTS (SELECT 1 FROM note_heads c WHERE c.hash = h.hash)",
            )?;
            let rows = statement.query_map([cutoff], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.execute("DELETE FROM history WHERE replaced_at < ?1", [cutoff])?;
        tx.commit()?;
        Ok(orphaned.into_iter().map(RevHash::from_stored).collect())
    }
}

// A new Bin batch of `pages`.
fn add_bin_batch(tx: &Transaction, pages: &[Binned], binned_at: i64) -> Result<()> {
    tx.execute("INSERT INTO bin_batches DEFAULT VALUES", [])?;
    insert_binned(tx, tx.last_insert_rowid(), pages, binned_at)
}

fn insert_binned(tx: &Transaction, batch: i64, pages: &[Binned], binned_at: i64) -> Result<()> {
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
                binned_at,
            ],
        )?;
    }
    Ok(())
}

// Listed renames with no note left to point at them.
fn drop_unreferred(tx: &Transaction) -> Result<()> {
    tx.execute(
        "DELETE FROM link_renames WHERE listed = 1
         AND NOT EXISTS (SELECT 1 FROM link_referrers r WHERE r.rename = link_renames.id)",
        [],
    )?;
    Ok(())
}

// History rows, in order, so a row recorded first sorts as older; then the heads.
fn record(
    tx: &Transaction,
    archived: &[Archived],
    heads: &[Head],
    replaced_at: i64,
    actor: &Actor,
) -> Result<()> {
    for entry in archived {
        let (at, kind, restore) = match entry.outside {
            Some(at) => (at, ActorKind::Outside, false),
            None => (replaced_at, actor.kind, actor.restore),
        };
        tx.execute(
            "INSERT INTO history
             (path, hash, replaced_at, user, actor, restore, replaced_by, external)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
             EXISTS (SELECT 1 FROM external_pages WHERE page_id = ?1))",
            params![
                entry.path.as_str(),
                entry.hash.as_str(),
                at,
                actor.user,
                kind.as_str(),
                restore,
                entry.replaced_by.as_ref().map(RevHash::as_str),
            ],
        )?;
    }
    record_heads(tx, heads)?;
    settle_flags(tx, heads)
}

// Flags by path after a commit:
// - A path left empty loses its flag, so a new page there starts without one.
// - A note back at a flagged version of its own is flagged.
fn settle_flags(tx: &Transaction, heads: &[Head]) -> Result<()> {
    for (path, hash) in heads {
        match hash {
            Some(hash) => flag_as_before(tx, path, hash)?,
            None => unmark_external(tx, path.as_str())?,
        }
    }
    Ok(())
}

fn unmark_external(conn: &Connection, page_id: &str) -> Result<()> {
    conn.execute("DELETE FROM external_pages WHERE page_id = ?1", [page_id])?;
    Ok(())
}

fn flag_as_before(conn: &Connection, path: &VaultPath, hash: &RevHash) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO external_pages (page_id)
         SELECT path FROM history WHERE path = ?1 AND hash = ?2 AND external = 1",
        [path.as_str(), hash.as_str()],
    )?;
    Ok(())
}

// Flags `path`, which got the text `hash` from outside this app, if that is a flagged page's
// text or was one's when it went: another app's move, seen in either order, or its copy.
fn flag_arrived(conn: &Connection, path: &VaultPath, hash: &RevHash) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO external_pages (page_id)
         SELECT ?1 WHERE EXISTS (
             SELECT 1 FROM history WHERE hash = ?2 AND external = 1 AND replaced_by IS NULL
         ) OR EXISTS (
             SELECT 1 FROM note_heads n JOIN external_pages e ON e.page_id = n.path
             WHERE n.hash = ?2
         )",
        [path.as_str(), hash.as_str()],
    )?;
    Ok(())
}

fn record_heads(tx: &Transaction, heads: &[Head]) -> Result<()> {
    for (path, hash) in heads {
        match hash {
            Some(hash) => tx.execute(
                "INSERT INTO note_heads (path, hash) VALUES (?1, ?2)
                 ON CONFLICT (path) DO UPDATE SET hash = excluded.hash",
                [path.as_str(), hash.as_str()],
            )?,
            None => tx.execute("DELETE FROM note_heads WHERE path = ?1", [path.as_str()])?,
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> VaultPath {
        VaultPath::parse("projects/x.md").unwrap()
    }

    fn begin(
        db: &mut StateDb,
        archived: &[Archived],
        heads: &[Head],
        bin: &BinChange,
        replaced_at: i64,
        actor: &Actor,
    ) -> i64 {
        let op = OpRecord {
            archived,
            heads,
            bin,
            link: None,
            replaced_at,
            log: &[],
            sync: &SyncEffects::default(),
        };
        db.begin_op("[]", &op, actor).unwrap()
    }

    fn archive(db: &mut StateDb, hash: &RevHash, at: i64, actor: &Actor) -> i64 {
        let archived = [Archived {
            path: note(),
            hash: hash.clone(),
            replaced_by: None,
            outside: None,
        }];
        begin(db, &archived, &[], &BinChange::None, at, actor)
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

        let mut db = StateDb::open(&file).unwrap();
        let history = db.history(&note()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor, ActorKind::Agent);
        assert_eq!(db.pending_ops().unwrap(), vec![(op_id, "[]".to_owned())]);
        db.finish_op(op_id).unwrap();
        assert!(db.pending_ops().unwrap().is_empty());
    }

    #[test]
    fn a_renames_links_stay_pending_until_no_note_waits_on_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let actor = Actor::new("me", ActorKind::Human);
        let link = SlugRename {
            from: "a:b".to_owned(),
            to: "a-b".to_owned(),
            exact: false,
        };
        let renaming = |db: &mut StateDb| {
            let op = OpRecord {
                archived: &[],
                heads: &[],
                bin: &BinChange::None,
                link: Some(&link),
                replaced_at: 1,
                log: &[],
                sync: &SyncEffects::default(),
            };
            db.begin_op("[]", &op, &actor).unwrap()
        };
        // An undone rename moved nothing, so it has no links to point.
        let undone = renaming(&mut db);
        db.undo_op(undone, &[], &[], &Before::default()).unwrap();
        assert!(db.link_renames().unwrap().is_empty());

        // Pending once its op finishes, not before.
        let op_id = renaming(&mut db);
        assert!(db.link_renames().unwrap().is_empty());
        db.finish_op(op_id).unwrap();
        let pending = db.link_renames().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!((&pending[0].slug, pending[0].listed), (&link, false));
        // A later op given the same id and undone leaves it be.
        let reused = begin(&mut db, &[], &[], &BinChange::None, 2, &actor);
        assert_eq!(reused, op_id);
        db.undo_op(reused, &[], &[], &Before::default()).unwrap();
        assert_eq!(db.link_renames().unwrap().len(), 1);

        let id = pending[0].id;
        let hash = RevHash::of(b"[[a:b]]\n");
        let notes = vec![("x.md".to_owned(), hash.clone()), ("y.md".to_owned(), hash)];
        db.list_referrers(&[(id, notes)]).unwrap();
        assert!(db.link_renames().unwrap()[0].listed);
        let paths: Vec<_> = db
            .link_referrers()
            .unwrap()
            .into_iter()
            .map(|r| r.path)
            .collect();
        assert_eq!(paths, ["x.md", "y.md"]);
        db.drop_referrer("x.md").unwrap();
        assert_eq!(db.link_renames().unwrap().len(), 1);
        db.drop_referrer("y.md").unwrap();
        assert!(db.link_renames().unwrap().is_empty());

        // A rename no note links to is done once listed.
        let op_id = renaming(&mut db);
        db.finish_op(op_id).unwrap();
        let id = db.link_renames().unwrap()[0].id;
        db.list_referrers(&[(id, Vec::new())]).unwrap();
        assert!(db.link_renames().unwrap().is_empty());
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
        begin(&mut db, &[], &[], &binned(&old), 10, &actor);
        // History of `kept` is old, but its Bin batch is not.
        archive(&mut db, &kept, 10, &actor);
        begin(&mut db, &[], &[], &binned(&kept), 100, &actor);

        assert_eq!(db.prune_history(50).unwrap(), Vec::<RevHash>::new());
        let bin = db.bin().unwrap();
        assert_eq!(bin.len(), 1);
        assert_eq!(bin[0].pages[0].hash, kept);
    }

    #[test]
    fn prune_keeps_an_old_version_that_is_a_note_head_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let actor = Actor::new("me", ActorKind::Human);
        let restored = RevHash::of(b"restored");
        archive(&mut db, &restored, 10, &actor);
        let heads = [(note(), Some(restored.clone()))];
        begin(&mut db, &[], &heads, &BinChange::None, 100, &actor);

        assert_eq!(db.prune_history(50).unwrap(), Vec::<RevHash>::new());
        assert_eq!(db.head(&note()).unwrap(), Some(restored));
    }

    #[test]
    fn an_outside_row_is_dated_by_it_and_sorts_before_the_ops_own() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let (old, theirs) = (RevHash::of(b"old"), RevHash::of(b"theirs"));
        let archived = [
            Archived {
                path: note(),
                hash: old.clone(),
                replaced_by: Some(theirs.clone()),
                outside: Some(100),
            },
            Archived {
                path: note(),
                hash: theirs.clone(),
                replaced_by: Some(RevHash::of(b"mine")),
                outside: None,
            },
        ];
        let actor = Actor::new("me", ActorKind::Human);
        begin(&mut db, &archived, &[], &BinChange::None, 100, &actor);

        let history = db.history(&note()).unwrap();
        let kinds: Vec<_> = history.iter().map(|entry| entry.actor).collect();
        assert_eq!(kinds, vec![ActorKind::Human, ActorKind::Outside]);
        assert_eq!(history[1].hash, old);
        assert!(!history[1].restore);
    }

    #[test]
    fn adopting_bins_outside_deletes_and_forgets_pages_that_came_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let hash = RevHash::of(b"x");
        let page = Binned {
            path: note(),
            hash: hash.clone(),
            title: "X".to_owned(),
            top: true,
        };
        let deleted = Archived {
            path: note(),
            hash: hash.clone(),
            replaced_by: None,
            outside: Some(5),
        };
        db.adopt(&[deleted], &[(note(), None)], &[page], &[], 7, "me")
            .unwrap();
        let batch = db.lone_bin_batch_with(&hash).unwrap().unwrap();
        assert_eq!(db.bin().unwrap()[0].binned_at, 7);
        assert_eq!(db.history(&note()).unwrap()[0].replaced_at, 5);

        db.adopt(&[], &[(note(), Some(hash.clone()))], &[], &[batch], 8, "me")
            .unwrap();
        assert!(db.bin().unwrap().is_empty());
        assert_eq!(db.head(&note()).unwrap(), Some(hash));
    }
}
