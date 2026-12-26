// A server's `changes` log and sync settings in `state.db` (docs/02 §2, §4).

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::Result;
use crate::store::hash::RevHash;
use crate::sync::effects::Logged;
use crate::sync::protocol::{ManifestEntry, ManifestMove};

// `sync_meta` keys: the server's epoch, and the newest `seq` pruned away.
const EPOCH: &str = "epoch";
const PRUNED_THROUGH: &str = "pruned_through";

pub(crate) fn append(tx: &Transaction, rows: &[Logged], at: i64) -> Result<()> {
    for row in rows {
        tx.execute(
            "INSERT INTO changes (path, hash, deleted, renamed_from, committed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                row.path,
                row.hash.as_ref().map(RevHash::as_str),
                row.hash.is_none(),
                row.renamed_from,
                at,
            ],
        )?;
    }
    Ok(())
}

// The server's epoch; `None` until the vault serves sync.
pub(crate) fn epoch(conn: &Connection) -> Result<Option<String>> {
    meta(conn, EPOCH)
}

pub(crate) fn set_epoch(conn: &Connection, epoch: &str) -> Result<()> {
    set_meta(conn, EPOCH, epoch)
}

// The newest `seq` whose row was pruned; a client behind it must resync.
pub(crate) fn pruned_through(conn: &Connection) -> Result<i64> {
    Ok(meta(conn, PRUNED_THROUGH)?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0))
}

// The newest `seq` ever logged, even once its row is pruned.
pub(crate) fn max_seq(conn: &Connection) -> Result<i64> {
    let seq: i64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM changes", [], |row| {
        row.get(0)
    })?;
    Ok(seq.max(pruned_through(conn)?))
}

// Drops the rows after `seq`, of a commit undone before any client could read them.
pub(crate) fn drop_after(tx: &Transaction, seq: i64) -> Result<()> {
    tx.execute("DELETE FROM changes WHERE seq > ?1", [seq])?;
    Ok(())
}

// The newest row of `path`: its hash (`None` for a tombstone) and `seq`.
pub(crate) fn latest(conn: &Connection, path: &str) -> Result<Option<(Option<RevHash>, i64)>> {
    let row = conn
        .query_row(
            "SELECT hash, seq FROM changes WHERE path = ?1 ORDER BY seq DESC LIMIT 1",
            [path],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?;
    Ok(row.map(|(hash, seq)| (hash.map(RevHash::from_stored), seq)))
}

// Each path whose newest row is after `since`, at that row, oldest first.
pub(crate) fn entries_since(conn: &Connection, since: i64) -> Result<Vec<ManifestEntry>> {
    let mut statement = conn.prepare(
        "SELECT c.path, c.hash, c.seq FROM changes c
         WHERE c.seq > ?1
           AND c.seq = (SELECT MAX(d.seq) FROM changes d WHERE d.path = c.path)
         ORDER BY c.seq",
    )?;
    let rows = statement.query_map([since], |row| {
        let hash: Option<String> = row.get(1)?;
        Ok(ManifestEntry {
            path: row.get(0)?,
            deleted: hash.is_none(),
            hash,
            seq: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// Moves after `since`, oldest first.
pub(crate) fn moves_since(conn: &Connection, since: i64) -> Result<Vec<ManifestMove>> {
    let mut statement = conn.prepare(
        "SELECT renamed_from, path, seq FROM changes
         WHERE seq > ?1 AND renamed_from IS NOT NULL
         ORDER BY seq",
    )?;
    let rows = statement.query_map([since], |row| {
        Ok(ManifestMove {
            from: row.get(0)?,
            to: row.get(1)?,
            seq: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// Every live path's newest hash.
pub(crate) fn live(conn: &Connection) -> Result<HashMap<String, RevHash>> {
    Ok(entries_since(conn, 0)?
        .into_iter()
        .filter_map(|entry| Some((entry.path, RevHash::from_stored(entry.hash?))))
        .collect())
}

// Drops rows past retention and returns the hashes no row needs any more:
// - A version replaced before `cutoff`: no client may still hold it as its base.
// - A tombstone older than `cutoff`.
// Records the newest dropped `seq`, so clients behind it resync.
pub(crate) fn prune(conn: &mut Connection, cutoff: i64) -> Result<Vec<RevHash>> {
    let tx = conn.transaction()?;
    // SQLite's DELETE takes an alias only with AS.
    let expired = "FROM changes AS c WHERE
        EXISTS (SELECT 1 FROM changes n WHERE n.path = c.path AND n.seq > c.seq AND n.committed_at < ?1)
        OR (c.deleted = 1 AND c.committed_at < ?1
            AND c.seq = (SELECT MAX(d.seq) FROM changes d WHERE d.path = c.path))";
    let (newest, hashes) = {
        let newest: Option<i64> =
            tx.query_row(&format!("SELECT MAX(c.seq) {expired}"), [cutoff], |row| {
                row.get(0)
            })?;
        let mut statement = tx.prepare(&format!(
            "SELECT DISTINCT c.hash {expired} AND c.hash IS NOT NULL"
        ))?;
        let rows = statement.query_map([cutoff], |row| row.get::<_, String>(0))?;
        (newest, rows.collect::<rusqlite::Result<Vec<_>>>()?)
    };
    let Some(newest) = newest else {
        return Ok(Vec::new());
    };
    tx.execute(&format!("DELETE {expired}"), [cutoff])?;
    let through = pruned_through(&tx)?.max(newest);
    set_meta(&tx, PRUNED_THROUGH, &through.to_string())?;
    let mut unused = Vec::new();
    for hash in hashes {
        let kept: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM changes WHERE hash = ?1)",
            [&hash],
            |row| row.get(0),
        )?;
        if !kept {
            unused.push(RevHash::from_stored(hash));
        }
    }
    tx.commit()?;
    Ok(unused)
}

pub(crate) fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    let value = conn
        .query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::store::state_db::StateDb;
    use crate::{Actor, ActorKind, Vault, VaultError, VaultPath};

    // A log of `(path, content, committed_at)` rows; `None` content is a tombstone.
    fn logged(rows: &[(&str, Option<&str>, i64)]) -> (tempfile::TempDir, StateDb) {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        let tx = db.conn_mut().transaction().unwrap();
        for &(path, content, at) in rows {
            let row = Logged {
                path: path.to_owned(),
                hash: content.map(|text| RevHash::of(text.as_bytes())),
                renamed_from: None,
            };
            append(&tx, &[row], at).unwrap();
        }
        tx.commit().unwrap();
        (dir, db)
    }

    fn seqs(conn: &Connection) -> Vec<i64> {
        let mut statement = conn
            .prepare("SELECT seq FROM changes ORDER BY seq")
            .unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(rusqlite::Result::unwrap).collect()
    }

    #[test]
    fn prune_drops_only_versions_replaced_and_deletions_made_before_the_cutoff() {
        let (_dir, mut db) = logged(&[
            ("replaced-before.md", Some("old"), 10),
            ("replaced-at.md", Some("still needed"), 10),
            ("deleted-before.md", Some("shared"), 10),
            ("deleted-at.md", Some("deleted at"), 10),
            ("untouched.md", Some("shared"), 10),
            ("replaced-before.md", Some("new"), 99),
            ("replaced-at.md", Some("newer"), 100),
            ("deleted-before.md", None, 99),
            ("deleted-at.md", None, 100),
        ]);

        let unused = prune(db.conn_mut(), 100).unwrap();

        assert_eq!(unused, [RevHash::of(b"old")]);
        assert_eq!(seqs(db.conn()), [2, 4, 5, 6, 7, 9]);
        // Clients behind the newest dropped row must resync.
        assert_eq!(pruned_through(db.conn()).unwrap(), 8);
    }

    #[test]
    fn pruning_the_newest_row_resyncs_only_the_devices_behind_it() {
        let home = tempfile::tempdir().unwrap();
        let (root, cache) = (home.path().join("vault"), home.path().join("cache"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        let actor = Actor::new("alice", ActorKind::Sync);
        let page = |path: &str| VaultPath::parse(path).unwrap();
        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        vault
            .save(&page("kept.md"), b"kept\n", None, &actor)
            .unwrap();
        let rev = vault
            .save(&page("gone.md"), b"gone\n", None, &actor)
            .unwrap();
        let writer = vault.writer_mut().unwrap();
        writer.delete(&page("gone.md"), &rev, &actor).unwrap();
        let conn = vault.writer().unwrap().state().conn();
        conn.execute("UPDATE changes SET committed_at = 1", [])
            .unwrap();
        drop(vault);

        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        let epoch = vault.sync_manifest(0, None).unwrap().epoch;

        // The deletion at seq 3 was the newest row.
        let first = vault.sync_manifest(3, Some(&epoch)).unwrap();
        assert_eq!((first.full, first.seq, first.entries.len()), (false, 3, 0));
        let next = vault.sync_manifest(first.seq, Some(&epoch)).unwrap();
        assert_eq!((next.full, next.seq), (false, 3));
        assert!(matches!(
            vault.sync_manifest(2, Some(&epoch)),
            Err(VaultError::ResyncRequired),
        ));
        assert_eq!(vault.sync_manifest(0, None).unwrap().seq, 3);

        vault.save(&page("new.md"), b"new\n", None, &actor).unwrap();
        let after = vault.sync_manifest(3, Some(&epoch)).unwrap();
        let entries: Vec<_> = after
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.seq))
            .collect();
        assert_eq!(entries, [("new.md", 4)]);
    }

    #[test]
    fn prune_with_nothing_expired_asks_no_client_to_resync() {
        let (_dir, mut db) = logged(&[("a.md", Some("one"), 10), ("a.md", Some("two"), 100)]);

        assert_eq!(prune(db.conn_mut(), 100).unwrap(), Vec::<RevHash>::new());

        assert_eq!(seqs(db.conn()), [1, 2]);
        assert_eq!(pruned_through(db.conn()).unwrap(), 0);
    }
}
