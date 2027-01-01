// A client's sync state in its `state.db` (docs/02 §4, Client State): bases per path,
// queued moves, and how far it has read the server's log.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, Transaction, params};

use crate::error::Result;
use crate::index::indexer::vault_files;
use crate::notes::actor::ActorKind;
use crate::notes::folder::CORTEX_DIR;
use crate::notes::path::{VIEWS_SUFFIX, VaultPath};
use crate::store::hash::RevHash;
use crate::sync::effects::{Base, SyncEffects};
use crate::sync::log::{meta, set_meta};
use crate::sync::protocol::{Manifest, ManifestEntry};

// `sync_meta` keys: the epoch of the server last synced with, and the `seq` read up to.
const SERVER_EPOCH: &str = "server_epoch";
const CURSOR: &str = "cursor";
// The log's row at the cursor, as `<seq> <hash> <path>`, the hash `-` for a deletion. An app from
// before it moves the cursor alone, so the `seq` tells whether it still belongs there.
const CURSOR_ROW: &str = "cursor_row";
const NO_HASH: &str = "-";
// The files the last round held for the user's answer, one a line.
const HELD: &str = "held";
// Set while the server went back and what that takes from this copy isn't settled.
const WENT_BACK: &str = "server_went_back";
// Set until the app has dealt with the server's other vaults since.
const WENT_BACK_UNHANDLED: &str = "server_went_back_unhandled";

// A move made here, still to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingMove {
    pub id: i64,
    pub from: String,
    pub to: String,
}

// Where the next manifest starts: `since`, with the epoch it belongs to and the log's row there,
// where the manifest had it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub since: i64,
    pub epoch: Option<String>,
    pub row: Option<CursorRow>,
}

// `hash`: None for a deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CursorRow {
    pub path: String,
    pub hash: Option<String>,
}

impl CursorRow {
    // The newest row `manifest` reaches; None when that was pruned, or isn't shown to a guest.
    pub fn newest(manifest: &Manifest) -> Option<Self> {
        let newest = |entry: &&ManifestEntry| entry.seq == manifest.seq;
        manifest.entries.iter().find(newest).map(|entry| Self {
            path: entry.path.clone(),
            hash: entry.hash.clone(),
        })
    }

    fn parse(text: &str, since: i64) -> Option<Self> {
        let mut parts = text.splitn(3, ' ');
        let (seq, hash, path) = (parts.next()?, parts.next()?, parts.next()?);
        (seq.parse() == Ok(since)).then(|| Self {
            path: path.to_owned(),
            hash: (hash != NO_HASH).then(|| hash.to_owned()),
        })
    }
}

// Whether the closed copy at `root` is `user`'s, going by `manifest`, the full one of their
// vault:
// - The last vault it synced with to the end is that one.
// - No one else synced it, as far as its history tells.
// - Sync left no page in it that the vault never had.
// Read-only, as the copy may be someone else's.
pub fn is_copy_of(root: &Path, user: &str, manifest: &Manifest) -> Result<bool> {
    let conn = read_only(root)?;
    if cursor(&conn)?.epoch.as_deref() != Some(manifest.epoch.as_str()) {
        return Ok(false);
    }
    let sync = ActorKind::Sync.as_str();
    let shared: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM history WHERE actor = ?1 AND user <> ?2)",
        [sync, user],
        |row| row.get(0),
    )?;
    if shared {
        return Ok(false);
    }
    let known: HashSet<&str> = manifest.entries.iter().map(|entry| &*entry.path).collect();
    // A page moved here has its base at the new path, which the server hears of later.
    let mut statement = conn.prepare(
        "SELECT path FROM sync_bases
         UNION SELECT path FROM history WHERE actor = ?1
         EXCEPT SELECT to_path FROM sync_moves",
    )?;
    let synced = statement.query_map([sync], |row| row.get::<_, String>(0))?;
    for path in synced {
        if !known.contains(path?.as_str()) {
            return Ok(false);
        }
    }
    Ok(true)
}

// The files of the copy at `root`, open or closed, whose changes the server lacks: edited,
// added, moved or deleted since they last synced, or `unconfirmed`. Read-only.
pub fn unsent_files(root: &Path) -> Result<Vec<VaultPath>> {
    let conn = read_only(root)?;
    let mut synced = bases(&conn)?;
    let unconfirmed = unconfirmed(&conn)?;
    let moves = pending_moves(&conn)?;
    let mut unsent: BTreeSet<String> = moves.into_iter().map(|moved| moved.to).collect();
    for path in vault_files(root)? {
        let hash = RevHash::of(&fs::read(root.join(path.as_str()))?);
        let base = synced.remove(path.as_str());
        if unconfirmed.contains(path.as_str()) || base.is_none_or(|base| base.hash != hash) {
            unsent.insert(path.as_str().to_owned());
        }
    }
    // Those left synced once and are gone from the folder.
    unsent.extend(synced.into_keys());
    let paths = unsent.iter().filter_map(|path| VaultPath::parse(path).ok());
    Ok(paths.collect())
}

fn read_only(root: &Path) -> Result<Connection> {
    let file = root.join(CORTEX_DIR).join("state.db");
    Ok(Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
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

// The base at `path` came back from a refused move. Its `seq` may be another page's, where
// several were refused in a row, so it no longer tells whether the server went back.
pub(crate) fn forget_seq(conn: &Connection, path: &str) -> Result<()> {
    conn.execute("UPDATE sync_bases SET seq = 0 WHERE path = ?1", [path])?;
    Ok(())
}

// Moves the bases of page `from`'s views file and of all under it to `to`, its name in another
// case. Views files and sub-pages deleted here have no move of their own.
pub(crate) fn respell_bases(conn: &Connection, from: &str, to: &str) -> Result<()> {
    respell_folder_bases(conn, slug(from), slug(to))?;
    respell_views_base(conn, from, to)
}

// Moves the bases of all in the folder `from` to `to`, its name in another case.
pub(crate) fn respell_folder_bases(conn: &Connection, from: &str, to: &str) -> Result<()> {
    conn.execute(
        "UPDATE OR IGNORE sync_bases SET path = ?2 || substr(path, length(?1) + 1)
         WHERE substr(path, 1, length(?1) + 1) = ?1 || '/'",
        [from, to],
    )?;
    Ok(())
}

// Moves the base of page `from`'s views file to that of `to`, its name in another case.
pub(crate) fn respell_views_base(conn: &Connection, from: &str, to: &str) -> Result<()> {
    conn.execute(
        "UPDATE OR IGNORE sync_bases SET path = ?2 || ?3 WHERE path = ?1 || ?3",
        [slug(from), slug(to), VIEWS_SUFFIX],
    )?;
    Ok(())
}

fn slug(page: &str) -> &str {
    page.strip_suffix(".md").unwrap_or(page)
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

// Whether a move queued after `id` starts or ends at `path`.
pub(crate) fn moved_after(conn: &Connection, id: i64, path: &str) -> Result<bool> {
    let mut statement = conn.prepare_cached(
        "SELECT 1 FROM sync_moves WHERE id > ?1 AND (from_path = ?2 OR to_path = ?2)",
    )?;
    Ok(statement.exists((id, path))?)
}

// Unqueues the moves queued after `id`.
pub(crate) fn drop_moves_after(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM sync_moves WHERE id > ?1", [id])?;
    Ok(())
}

// Takes back a queued move of a rename that was undone, its base with it.
pub(crate) fn undo_move(tx: &Transaction, from: &str, to: &str) -> Result<()> {
    let dropped = tx.execute(
        "DELETE FROM sync_moves WHERE id =
             (SELECT MAX(id) FROM sync_moves WHERE from_path = ?1 AND to_path = ?2)",
        [from, to],
    )?;
    if dropped > 0 {
        tx.execute(
            "UPDATE sync_bases SET path = ?1 WHERE path = ?2",
            [from, to],
        )?;
    }
    Ok(())
}

pub(crate) fn drop_move(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM sync_moves WHERE id = ?1", [id])?;
    Ok(())
}

pub(crate) fn cursor(conn: &Connection) -> Result<Cursor> {
    let since = meta(conn, CURSOR)?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Ok(Cursor {
        since,
        epoch: meta(conn, SERVER_EPOCH)?,
        row: meta(conn, CURSOR_ROW)?.and_then(|row| CursorRow::parse(&row, since)),
    })
}

pub(crate) fn set_cursor(conn: &mut Connection, cursor: &Cursor) -> Result<()> {
    let tx = conn.transaction()?;
    write_cursor(&tx, cursor)?;
    tx.commit()?;
    Ok(())
}

fn write_cursor(tx: &Transaction, cursor: &Cursor) -> Result<()> {
    let row = cursor.row.as_ref().map(|row| {
        let hash = row.hash.as_deref().unwrap_or(NO_HASH);
        format!("{} {hash} {}", cursor.since, row.path)
    });
    set_meta(tx, CURSOR, &cursor.since.to_string())?;
    set_or_clear(tx, CURSOR_ROW, row.as_deref())?;
    set_or_clear(tx, SERVER_EPOCH, cursor.epoch.as_deref())
}

// The server went back: nothing the copy read up to `before` is a place in its log any more, so
// the bases lose theirs and the next manifest is a full one. Unless another round got there
// first.
pub(crate) fn note_went_back(conn: &mut Connection, before: &Cursor, after: &Cursor) -> Result<()> {
    if cursor(conn)? != *before {
        return Ok(());
    }
    let tx = conn.transaction()?;
    tx.execute("UPDATE sync_bases SET seq = 0", [])?;
    write_cursor(&tx, after)?;
    set_went_back(&tx, true)?;
    set_went_back_unhandled(&tx, true)?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn went_back(conn: &Connection) -> Result<bool> {
    Ok(meta(conn, WENT_BACK)?.is_some())
}

pub(crate) fn set_went_back(conn: &Connection, on: bool) -> Result<()> {
    set_flag(conn, WENT_BACK, on)
}

pub(crate) fn went_back_unhandled(conn: &Connection) -> Result<bool> {
    Ok(meta(conn, WENT_BACK_UNHANDLED)?.is_some())
}

pub(crate) fn set_went_back_unhandled(conn: &Connection, on: bool) -> Result<()> {
    set_flag(conn, WENT_BACK_UNHANDLED, on)
}

fn set_flag(conn: &Connection, key: &str, on: bool) -> Result<()> {
    set_or_clear(conn, key, on.then_some("1"))
}

fn set_or_clear(conn: &Connection, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(value) => set_meta(conn, key, value)?,
        None => {
            conn.execute("DELETE FROM sync_meta WHERE key = ?1", [key])?;
        }
    }
    Ok(())
}

// Notes the files a round held, none once they are answered.
pub(crate) fn set_held(conn: &Connection, paths: &[&str]) -> Result<()> {
    let paths = paths.join("\n");
    set_or_clear(conn, HELD, (!paths.is_empty()).then_some(&paths))
}

// The files that may be left on this device alone, though they are as last synced:
// - Those the last round held.
// - Once the server went back, those it hasn't been seen to have since.
fn unconfirmed(conn: &Connection) -> Result<HashSet<String>> {
    let held = meta(conn, HELD)?.unwrap_or_default();
    let mut paths: HashSet<String> = held.lines().map(str::to_owned).collect();
    if went_back(conn)? {
        let bases = bases(conn)?.into_iter();
        paths.extend(
            bases
                .filter(|(_, base)| base.seq == 0)
                .map(|(path, _)| path),
        );
    }
    Ok(paths)
}

// `unconfirmed`, of the copy at `root`, open or closed. Read-only.
pub fn unconfirmed_files(root: &Path) -> Result<HashSet<String>> {
    unconfirmed(&read_only(root)?)
}

// Gives each `(path, hash, base)` still based on `hash` the new base.
pub(crate) fn rebase<'a>(
    conn: &mut Connection,
    files: impl Iterator<Item = (&'a str, &'a RevHash, Option<&'a Base>)>,
) -> Result<()> {
    let tx = conn.transaction()?;
    for (path, hash, new) in files {
        if base(&tx, path)?.is_some_and(|base| base.hash == *hash) {
            set_base(&tx, path, new)?;
        }
    }
    tx.commit()?;
    Ok(())
}

// Whether `path` once had `hash` here, replaced since, as far as history is kept.
pub(crate) fn replaced_here(conn: &Connection, path: &str, hash: &RevHash) -> Result<bool> {
    let replaced = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM history WHERE path = ?1 AND hash = ?2)",
        [path, hash.as_str()],
        |row| row.get(0),
    )?;
    Ok(replaced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::state_db::StateDb;
    use crate::sync::protocol::{MIN_CLIENT_VERSION, ManifestEntry, SYNC_VERSION};

    const ALICE: &str = "alice";
    const EPOCH: &str = "alices";

    // A copy last synced with the vault of `epoch`, having `page` from there.
    struct Copy {
        root: tempfile::TempDir,
        state: StateDb,
    }

    impl Copy {
        fn synced(epoch: Option<&str>, page: &str) -> Self {
            let root = tempfile::tempdir().unwrap();
            let cortex = root.path().join(CORTEX_DIR);
            fs::create_dir(&cortex).unwrap();
            let mut state = StateDb::open(&cortex.join("state.db")).unwrap();
            let base = Base {
                hash: RevHash::of(b"text"),
                seq: 1,
            };
            set_base(state.conn(), page, Some(&base)).unwrap();
            let cursor = Cursor {
                since: 1,
                epoch: epoch.map(str::to_owned),
                row: None,
            };
            set_cursor(state.conn_mut(), &cursor).unwrap();
            Self { root, state }
        }

        // A version of `page` that `actor` replaced for `user`.
        fn replaced(self, page: &str, user: &str, actor: ActorKind) -> Self {
            self.state
                .conn()
                .execute(
                    "INSERT INTO history (path, hash, replaced_at, user, actor)
                     VALUES (?1, 'h', 1, ?2, ?3)",
                    [page, user, actor.as_str()],
                )
                .unwrap();
            self
        }

        fn moved(self, from: &str, to: &str) -> Self {
            self.state
                .conn()
                .execute(
                    "INSERT INTO sync_moves (from_path, to_path) VALUES (?1, ?2)",
                    [from, to],
                )
                .unwrap();
            self
        }

        // Going by Alice's vault, which has `a.md` and had `gone.md`.
        fn goes_to_alice(self) -> bool {
            let Self { root, state } = self;
            drop(state);
            let entry = |path: &str, hash: Option<&str>| ManifestEntry {
                path: path.to_owned(),
                hash: hash.map(str::to_owned),
                deleted: hash.is_none(),
                seq: 2,
            };
            let manifest = Manifest {
                server_version: SYNC_VERSION.to_owned(),
                min_client_version: MIN_CLIENT_VERSION.to_owned(),
                epoch: EPOCH.to_owned(),
                seq: 2,
                full: true,
                entries: vec![entry("a.md", Some("h")), entry("gone.md", None)],
                moves: Vec::new(),
                base_lost: false,
            };
            is_copy_of(root.path(), ALICE, &manifest).unwrap()
        }
    }

    #[test]
    fn a_copy_only_its_user_synced_is_theirs() {
        let copy = Copy::synced(Some(EPOCH), "a.md")
            .replaced("a.md", ALICE, ActorKind::Sync)
            .replaced("typed.md", "local", ActorKind::Human);
        assert!(copy.goes_to_alice());
    }

    #[test]
    fn a_page_deleted_on_the_server_since_leaves_the_copy_theirs() {
        assert!(Copy::synced(Some(EPOCH), "gone.md").goes_to_alice());
    }

    #[test]
    fn a_page_moved_offline_leaves_the_copy_theirs() {
        let copy = Copy::synced(Some(EPOCH), "new.md").moved("a.md", "new.md");
        assert!(copy.goes_to_alice());
    }

    #[test]
    fn a_copy_last_synced_with_another_vault_isnt_theirs() {
        assert!(!Copy::synced(Some("bobs"), "a.md").goes_to_alice());
    }

    #[test]
    fn a_copy_never_synced_to_the_end_is_no_ones() {
        assert!(!Copy::synced(None, "a.md").goes_to_alice());
    }

    #[test]
    fn a_copy_someone_else_synced_too_isnt_theirs() {
        let copy = Copy::synced(Some(EPOCH), "a.md").replaced("a.md", "bob", ActorKind::Sync);
        assert!(!copy.goes_to_alice());
    }

    // Left by a round of Bob's that was cut off.
    #[test]
    fn a_copy_with_a_page_from_another_vault_isnt_theirs() {
        assert!(!Copy::synced(Some(EPOCH), "bobs.md").goes_to_alice());
    }

    // Left by Alice's sync removing a page that came from another vault.
    #[test]
    fn a_copy_sync_removed_a_strange_page_from_isnt_theirs() {
        let copy = Copy::synced(Some(EPOCH), "a.md").replaced("bobs.md", ALICE, ActorKind::Sync);
        assert!(!copy.goes_to_alice());
    }

    // The unsent files of `copy`, whose `a.md` last synced as `text`, holding `files` now.
    fn unsent(copy: &Copy, files: &[(&str, &str)]) -> Vec<String> {
        for (path, text) in files {
            fs::write(copy.root.path().join(path), text).unwrap();
        }
        let unsent = unsent_files(copy.root.path()).unwrap();
        unsent
            .into_iter()
            .map(|path| path.as_str().to_owned())
            .collect()
    }

    #[test]
    fn a_page_as_last_synced_is_sent() {
        let copy = Copy::synced(Some(EPOCH), "a.md");
        assert!(unsent(&copy, &[("a.md", "text")]).is_empty());
    }

    #[test]
    fn pages_edited_or_added_since_are_unsent() {
        let copy = Copy::synced(Some(EPOCH), "a.md");
        let files = [("a.md", "edited"), ("new.md", "text")];
        assert_eq!(unsent(&copy, &files), ["a.md", "new.md"]);
    }

    #[test]
    fn a_page_deleted_since_is_unsent() {
        let copy = Copy::synced(Some(EPOCH), "a.md");
        assert_eq!(unsent(&copy, &[]), ["a.md"]);
    }

    #[test]
    fn a_page_moved_since_is_unsent_once() {
        let copy = Copy::synced(Some(EPOCH), "new.md").moved("a.md", "new.md");
        assert_eq!(unsent(&copy, &[("new.md", "text")]), ["new.md"]);
    }

    #[test]
    fn a_folder_without_its_state_tells_nothing_and_stays_as_it_is() {
        let root = tempfile::tempdir().unwrap();
        let manifest = Manifest {
            server_version: SYNC_VERSION.to_owned(),
            min_client_version: MIN_CLIENT_VERSION.to_owned(),
            epoch: EPOCH.to_owned(),
            seq: 0,
            full: true,
            entries: Vec::new(),
            moves: Vec::new(),
            base_lost: false,
        };
        assert!(is_copy_of(root.path(), ALICE, &manifest).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}
