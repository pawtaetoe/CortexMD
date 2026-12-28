// A server's `changes` log and sync settings in `state.db` (docs/02 §2, §4).

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::Result;
use crate::notes::path::fold;
use crate::store::hash::RevHash;
use crate::sync::effects::{Base, Logged};
use crate::sync::protocol::{ManifestEntry, ManifestMove};

// `sync_meta` keys: the server's epoch, the newest `seq` pruned away, and the newest whose
// deletions are in Git.
const EPOCH: &str = "epoch";
const PRUNED_THROUGH: &str = "pruned_through";
const COMMITTED_THROUGH: &str = "committed_through";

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

// The newest `seq` after `since` logged by `at`, in unix seconds; 0 if none was.
pub(crate) fn newest_by(conn: &Connection, since: i64, at: i64) -> Result<i64> {
    let seq = conn
        .query_row(
            "SELECT seq FROM changes
             WHERE seq > ?1 AND committed_at <= ?2
             ORDER BY seq DESC LIMIT 1",
            [since, at],
            |row| row.get(0),
        )
        .optional()?;
    Ok(seq.unwrap_or(0))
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

// Whether the log lost the row `base` came from. The path is left out, as a base follows its
// page's moves:
// - Another row is in its place, and `base` isn't the version after it (`follows`).
// - None is, though it isn't past retention.
pub(crate) fn lost(conn: &Connection, base: &Base) -> Result<bool> {
    let hash: Option<Option<String>> = conn
        .query_row(
            "SELECT hash FROM changes WHERE seq = ?1",
            [base.seq],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match hash {
        Some(hash) => hash.as_deref() != Some(base.hash.as_str()) && !follows(conn, base)?,
        None => base.seq > pruned_through(conn)?,
    })
}

// Whether the page of the row at `base.seq` has `base` as its very next version. Servers up to
// 0.5.1 gave a file another app changed that older row until they logged it. After a restore
// it hides no lost text: the server got that same text again since.
fn follows(conn: &Connection, base: &Base) -> Result<bool> {
    let next: Option<Option<String>> = conn
        .query_row(
            "SELECT hash FROM changes
             WHERE path = (SELECT path FROM changes WHERE seq = ?1) AND seq > ?1
             ORDER BY seq LIMIT 1",
            [base.seq],
            |row| row.get(0),
        )
        .optional()?;
    Ok(next.flatten().as_deref() == Some(base.hash.as_str()))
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

// The paths deleted or moved away since the last Git commit, even if back by now.
pub(crate) fn uncommitted_deletions(conn: &Connection) -> Result<HashSet<String>> {
    let committed = meta(conn, COMMITTED_THROUGH)?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0_i64);
    let mut statement =
        conn.prepare("SELECT DISTINCT path FROM changes WHERE seq > ?1 AND deleted = 1")?;
    let rows = statement.query_map([committed], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// A path's file gone from it, at `at` in unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Departure {
    pub at: i64,
    // Known to be a deletion, not a move or a change of capitals.
    pub deleted: bool,
}

// Each path's departures, oldest first. The row just before one tells what it was:
// - A move: the new path, naming this one.
// - A change of capitals: the new spelling.
// - Unknown, once that row is pruned.
pub(crate) fn departures(conn: &Connection) -> Result<HashMap<String, Vec<Departure>>> {
    let mut statement = conn.prepare(
        "SELECT c.path, c.committed_at, p.path, p.deleted, p.renamed_from
         FROM changes c LEFT JOIN changes p ON p.seq = c.seq - 1
         WHERE c.deleted = 1
         ORDER BY c.seq",
    )?;
    let mut rows = statement.query([])?;
    let mut departures: HashMap<String, Vec<Departure>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let deleted = match row.get::<_, Option<String>>(2)? {
            Some(previous) => {
                let renamed_from: Option<String> = row.get(4)?;
                let respelled =
                    !row.get::<_, bool>(3)? && previous != path && fold(&previous) == fold(&path);
                renamed_from.as_ref() != Some(&path) && !respelled
            }
            None => false,
        };
        let at = row.get(1)?;
        departures
            .entry(path)
            .or_default()
            .push(Departure { at, deleted });
    }
    Ok(departures)
}

pub(crate) fn set_committed_through(conn: &Connection, seq: i64) -> Result<()> {
    set_meta(conn, COMMITTED_THROUGH, &seq.to_string())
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
    // `old.seq` is a path's newest row before the cutoff:
    // - Every row below it was replaced by then.
    // - It goes too, only as a tombstone that is still the path's newest.
    let dropped = {
        let mut statement = tx.prepare(
            "DELETE FROM changes WHERE seq IN (
                 SELECT c.seq
                 FROM (SELECT path, MAX(seq) AS seq FROM changes
                       WHERE committed_at < ?1
                       GROUP BY path) AS old
                 JOIN changes AS c ON c.path = old.path AND c.seq <= old.seq
                 WHERE c.seq < old.seq
                    OR (c.deleted = 1
                        AND NOT EXISTS (SELECT 1 FROM changes AS n
                                        WHERE n.path = c.path AND n.seq > c.seq))
             )
             RETURNING seq, hash",
        )?;
        let rows = statement.query_map([cutoff], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let Some(newest) = dropped.iter().map(|&(seq, _)| seq).max() else {
        return Ok(Vec::new());
    };
    let hashes: BTreeSet<String> = dropped.into_iter().filter_map(|(_, hash)| hash).collect();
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
    use std::collections::BTreeSet;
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
    fn a_version_is_lost_unless_its_row_has_it_or_is_past_retention() {
        let (_dir, mut db) = logged(&[
            ("a.md", Some("one"), 10),
            ("a.md", Some("two"), 10),
            ("a.md", Some("three"), 100),
            ("b.md", None, 100),
        ]);
        prune(db.conn_mut(), 100).unwrap();
        assert_eq!(seqs(db.conn()), [2, 3, 4]);

        let lost = |seq, text: &str| {
            let hash = RevHash::of(text.as_bytes());
            lost(db.conn(), &Base { hash, seq }).unwrap()
        };
        assert!(!lost(1, "one"), "pruned, so nothing tells");
        assert!(!lost(2, "two"), "replaced since");
        assert!(!lost(3, "three"));
        assert!(lost(3, "another"));
        assert!(lost(4, "three"), "a deletion is there");
        assert!(lost(5, "three"), "past the end");
    }

    // As servers up to 0.5.1 gave out a file another app changed, before they logged it.
    #[test]
    fn a_version_isnt_lost_if_its_page_got_it_right_after_the_row_named() {
        let (_dir, db) = logged(&[
            ("a.md", Some("one"), 10),
            ("b.md", Some("other page"), 10),
            ("a.md", Some("two"), 10),
            ("a.md", Some("three"), 10),
            ("b.md", None, 10),
            ("b.md", Some("made again"), 10),
        ]);
        let lost = |seq, text: &str| {
            let hash = RevHash::of(text.as_bytes());
            lost(db.conn(), &Base { hash, seq }).unwrap()
        };
        assert!(!lost(1, "two"));
        assert!(!lost(5, "made again"), "over a deletion");
        assert!(lost(1, "three"), "not the very next");
        assert!(lost(3, "one"), "before it");
        assert!(lost(1, "other page"), "another page's");
        assert!(lost(2, "made again"), "a deletion is next");
        assert!(lost(4, "four"), "nothing is next");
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

    #[test]
    fn deletions_count_as_uncommitted_until_a_git_commit_succeeds() {
        let home = tempfile::tempdir().unwrap();
        let (root, cache) = (home.path().join("vault"), home.path().join("cache"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        let actor = Actor::new("alice", ActorKind::Sync);
        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        for name in ["kept.md", "deleted.md", "outside.md"] {
            let page = VaultPath::parse(name).unwrap();
            vault.sync_push(&page, b"old\n", None, &actor).unwrap();
        }
        let deleted = VaultPath::parse("deleted.md").unwrap();
        let old = RevHash::of(b"old\n");
        vault.sync_delete(&deleted, &old, &actor).unwrap();
        // Another app's deletion, not logged before the page is back.
        fs::remove_file(root.join("outside.md")).unwrap();
        for name in ["deleted.md", "outside.md"] {
            let page = VaultPath::parse(name).unwrap();
            vault.sync_push(&page, b"new\n", None, &actor).unwrap();
        }
        let both = HashSet::from(["deleted.md".to_owned(), "outside.md".to_owned()]);
        assert_eq!(vault.uncommitted_deletions().unwrap(), both);

        let failed = vault.with_git_commit(|_, _| Err::<(), _>("no space"));
        assert_eq!(failed.unwrap(), Err("no space"));
        assert_eq!(vault.uncommitted_deletions().unwrap(), both);

        let given = vault.with_git_commit(|_, deleted| Ok::<_, ()>(deleted.clone()));
        assert_eq!(given.unwrap(), Ok(both));
        assert_eq!(vault.uncommitted_deletions().unwrap(), HashSet::new());
    }

    #[test]
    fn a_paths_deletions_are_each_listed_oldest_first() {
        let (_dir, db) = logged(&[
            ("once.md", Some("text"), 10),
            ("twice.md", Some("text"), 10),
            ("live.md", Some("text"), 10),
            ("once.md", None, 20),
            ("twice.md", None, 21),
            ("twice.md", Some("again"), 22),
            ("twice.md", None, 23),
        ]);

        let deleted = |at| Departure { at, deleted: true };
        let expected = HashMap::from([
            ("once.md".to_owned(), vec![deleted(20)]),
            ("twice.md".to_owned(), vec![deleted(21), deleted(23)]),
        ]);
        assert_eq!(departures(db.conn()).unwrap(), expected);
    }

    #[test]
    fn a_departure_whose_row_before_was_pruned_is_not_called_a_deletion() {
        let (_dir, mut db) = logged(&[("old.md", Some("text"), 10)]);
        let moved = |path: &str, from: Option<&str>, text: Option<&str>| Logged {
            path: path.to_owned(),
            hash: text.map(|text| RevHash::of(text.as_bytes())),
            renamed_from: from.map(str::to_owned),
        };
        let tx = db.conn_mut().transaction().unwrap();
        let rows = [
            moved("new.md", Some("old.md"), Some("text")),
            moved("old.md", None, None),
            moved("new.md", None, Some("edited")),
        ];
        append(&tx, &rows, 20).unwrap();
        // Keeps the departure past retention, but not the move it came of.
        append(&tx, &[moved("old.md", None, Some("again"))], 200).unwrap();
        tx.commit().unwrap();
        prune(db.conn_mut(), 100).unwrap();
        assert_eq!(seqs(db.conn()), [3, 4, 5]);

        let unknown = Departure {
            at: 20,
            deleted: false,
        };
        let expected = HashMap::from([("old.md".to_owned(), vec![unknown])]);
        assert_eq!(departures(db.conn()).unwrap(), expected);
    }

    #[test]
    fn pages_only_moved_or_spelled_otherwise_are_not_deletions() {
        let home = tempfile::tempdir().unwrap();
        let (root, cache) = (home.path().join("vault"), home.path().join("cache"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        let actor = Actor::new("alice", ActorKind::Sync);
        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        let path = |text: &str| VaultPath::parse(text).unwrap();
        for name in ["plan.md", "plan/sub.md", "trip.md", "gone.md"] {
            vault.save(&path(name), b"text\n", None, &actor).unwrap();
        }
        for (from, to) in [("plan.md", "work.md"), ("trip.md", "Trip.md")] {
            vault.sync_move(&path(from), &path(to), &actor).unwrap();
        }
        let rev = vault.read(&path("gone.md")).unwrap().1;
        vault.bin_page(&path("gone.md"), &rev, &actor).unwrap();

        let mut departures = vault.departures().unwrap();
        departures.retain(|_, of| of.iter().any(|departure| departure.deleted));
        assert_eq!(Vec::from_iter(departures.keys()), ["gone.md"]);
    }

    // `sync_manifest_joined` rests on it: were a move the newest row, a late member of a quiet
    // vault would be refused every round.
    #[test]
    fn each_move_is_followed_by_the_deletion_of_its_old_name_in_the_same_second() {
        let home = tempfile::tempdir().unwrap();
        let (root, cache) = (home.path().join("vault"), home.path().join("cache"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        let actor = Actor::new("alice", ActorKind::Sync);
        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        let path = |text: &str| VaultPath::parse(text).unwrap();
        for name in ["one.md", "plan.md", "plan/sub.md", "trip.md", "trip/day.md"] {
            vault.save(&path(name), b"text\n", None, &actor).unwrap();
        }
        let link = b"[[plan]]\n";
        vault.save(&path("links.md"), link, None, &actor).unwrap();

        vault
            .sync_move(&path("one.md"), &path("two.md"), &actor)
            .unwrap();
        let rev = vault.read(&path("plan.md")).unwrap().1;
        vault
            .move_note(&path("plan.md"), &path("work.md"), &rev, &actor)
            .unwrap();
        vault
            .sync_move(&path("trip.md"), &path("Trip.md"), &actor)
            .unwrap();

        // Each move's old name, with the path deleted right after it.
        let conn = vault.writer().unwrap().state().conn();
        let mut statement = conn
            .prepare(
                "SELECT m.renamed_from, d.path FROM changes m
                 LEFT JOIN changes d ON d.seq = m.seq + 1 AND d.deleted = 1
                                    AND d.committed_at = m.committed_at
                 WHERE m.renamed_from IS NOT NULL
                 ORDER BY m.seq",
            )
            .unwrap();
        let moves = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        let moves: Vec<(String, Option<String>)> = moves.map(rusqlite::Result::unwrap).collect();
        let old = ["one.md", "plan.md", "plan/sub.md", "trip.md", "trip/day.md"];
        assert_eq!(
            moves,
            old.map(|name| (name.to_owned(), Some(name.to_owned()))),
        );
    }

    // Pruning drops the old name's deletion but keeps the move, now the log's newest row.
    #[test]
    fn a_late_member_isnt_refused_over_a_move_left_newest_by_pruning() {
        let [from, to] = ["a.md", "b.md"].map(|at| VaultPath::parse(at).unwrap());
        let (_home, mut vault) = reopened_aged(|vault, actor| {
            vault.save(&from, b"one\n", None, actor).unwrap();
            vault.sync_move(&from, &to, actor).unwrap();
        });
        vault.serve_sync().unwrap();
        assert_eq!(seqs(vault.writer().unwrap().state().conn()), [2]);

        let asked = |since, epoch| vault.sync_manifest_joined(since, epoch, &[], RECENT);
        let full = asked(0, None).unwrap();
        assert_eq!((full.seq, full.entries.len()), (3, 1));
        let next = asked(full.seq, Some(&full.epoch)).unwrap();
        assert!(next.entries.is_empty() && next.moves.is_empty());
    }

    // Reopens a served vault after `work`, with every change logged long ago.
    fn reopened_aged(work: impl FnOnce(&mut Vault, &Actor)) -> (tempfile::TempDir, Vault) {
        let home = tempfile::tempdir().unwrap();
        let (root, cache) = (home.path().join("vault"), home.path().join("cache"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        let mut vault = Vault::open(&root, &cache).unwrap();
        vault.serve_sync().unwrap();
        work(&mut vault, &Actor::new("alice", ActorKind::Sync));
        let conn = vault.writer().unwrap().state().conn();
        conn.execute("UPDATE changes SET committed_at = 1", [])
            .unwrap();
        drop(vault);
        let vault = Vault::open(&root, &cache).unwrap();
        (home, vault)
    }

    #[test]
    fn a_vault_opens_with_an_old_page_deleted_and_made_again() {
        let page = VaultPath::parse("a.md").unwrap();

        let (_home, vault) = reopened_aged(|vault, actor| {
            let rev = vault.save(&page, b"one\n", None, actor).unwrap();
            let writer = vault.writer_mut().unwrap();
            writer.delete(&page, &rev, actor).unwrap();
            vault.save(&page, b"two\n", None, actor).unwrap();
        });

        assert_eq!(vault.read(&page).unwrap().0, b"two\n");
    }

    #[test]
    fn a_vault_opens_with_an_old_page_moved_away_and_back() {
        let page = VaultPath::parse("a.md").unwrap();
        let away = VaultPath::parse("b.md").unwrap();

        let (_home, vault) = reopened_aged(|vault, actor| {
            vault.save(&page, b"one\n", None, actor).unwrap();
            vault.sync_move(&page, &away, actor).unwrap();
            vault.sync_move(&away, &page, actor).unwrap();
        });

        assert_eq!(vault.read(&page).unwrap().0, b"one\n");
    }

    const CUTOFF: i64 = 100;
    const OLD: i64 = 10;
    const RECENT: i64 = 200;

    #[derive(Debug)]
    struct Row {
        seq: i64,
        path: &'static str,
        content: Option<&'static str>,
        at: i64,
    }

    // The `seq`s of `rows` past retention, straight from the rule above `prune`.
    fn expired(rows: &[Row]) -> BTreeSet<i64> {
        let newer = |row: &Row| {
            let (path, seq) = (row.path, row.seq);
            rows.iter().filter(move |n| n.path == path && n.seq > seq)
        };
        rows.iter()
            .filter(|row| {
                let replaced = newer(row).any(|n| n.at < CUTOFF);
                let gone = row.content.is_none() && row.at < CUTOFF && newer(row).next().is_none();
                replaced || gone
            })
            .map(|row| row.seq)
            .collect()
    }

    // Every log of three rows over two paths, clocks set back included.
    #[test]
    fn pruning_keeps_every_live_page_and_all_a_device_not_told_to_resync_needs() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = StateDb::open(&dir.path().join("state.db")).unwrap();
        db.conn().pragma_update(None, "synchronous", "OFF").unwrap();
        let mut choices = Vec::new();
        for path in ["a.md", "b.md"] {
            for content in [None, Some("x"), Some("y")] {
                choices.extend([OLD, RECENT].map(|at| (path, content, at)));
            }
        }
        let kinds = choices.len();
        for case in 0..kinds.pow(3) {
            let rows: Vec<Row> = (0..3)
                .map(|place| {
                    let (path, content, at) = choices[case / kinds.pow(place) % kinds];
                    let seq = i64::from(place) + 1;
                    Row {
                        seq,
                        path,
                        content,
                        at,
                    }
                })
                .collect();
            let tx = db.conn_mut().transaction().unwrap();
            tx.execute_batch(
                "DELETE FROM changes; DELETE FROM sync_meta; DELETE FROM sqlite_sequence",
            )
            .unwrap();
            for row in &rows {
                let logged = Logged {
                    path: row.path.to_owned(),
                    hash: row.content.map(|text| RevHash::of(text.as_bytes())),
                    renamed_from: None,
                };
                append(&tx, &[logged], row.at).unwrap();
            }
            tx.commit().unwrap();
            let before = entries_since(db.conn(), 0).unwrap();

            let unused = prune(db.conn_mut(), CUTOFF);

            let unused = unused.unwrap_or_else(|error| panic!("{error:?} on {rows:?}"));
            let dropped = expired(&rows);
            let kept: Vec<i64> = rows
                .iter()
                .map(|row| row.seq)
                .filter(|seq| !dropped.contains(seq))
                .collect();
            assert_eq!(seqs(db.conn()), kept, "{rows:?}");
            let through = pruned_through(db.conn()).unwrap();
            assert_eq!(through, dropped.last().copied().unwrap_or(0), "{rows:?}");
            let contents = |of: &dyn Fn(i64) -> bool| -> BTreeSet<&str> {
                let rows = rows.iter().filter(|row| of(row.seq));
                rows.filter_map(|row| row.content).collect()
            };
            let hashes: BTreeSet<String> = contents(&|seq| dropped.contains(&seq))
                .difference(&contents(&|seq| kept.contains(&seq)))
                .map(|text| RevHash::of(text.as_bytes()).as_str().to_owned())
                .collect();
            assert_eq!(unused.len(), hashes.len(), "{rows:?}");
            let unused: BTreeSet<String> = unused.iter().map(|h| h.as_str().to_owned()).collect();
            assert_eq!(unused, hashes, "{rows:?}");
            // A full manifest loses old deletions only, which it shows by leaving them out.
            let after = entries_since(db.conn(), 0).unwrap();
            for entry in &before {
                let still = after
                    .iter()
                    .any(|a| a.path == entry.path && a.seq == entry.seq);
                assert!(still || (entry.deleted && entry.seq <= through), "{rows:?}");
            }
            assert!(after.iter().all(|a| before.iter().any(|b| b.seq == a.seq)));
        }
    }
}
