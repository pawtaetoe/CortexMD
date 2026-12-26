use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

use crate::error::Result;

// A second connection (a host's reader beside its replay thread) waits this long for a write.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

// Forward-only; index = target user_version - 1. Never edit a shipped entry (docs/05 §3).
// - Issue numbers are stored as printed: `123`, or `local-<uuid>` until pushed.
// - `labels` and `assignees` on an issue are JSON arrays of names, as GitHub lists them.
// - `meta`: `blocked_until` (rate limit, Unix seconds) and the token's `oauth_scopes`.
// - `outbox.conflict_json`: the remote `updated_at` and each conflicting field.
// - `outbox.maybe_sent`: a create or comment an earlier attempt may have sent.
// - `pull_requests.review`, `.checks`: GitHub's review decision and head commit checks, if any.
pub(crate) const MIGRATIONS: &[&str] = &[
    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE repos (name TEXT PRIMARY KEY COLLATE NOCASE, node_id TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE issues (
        repo TEXT NOT NULL COLLATE NOCASE,
        number TEXT NOT NULL,
        node_id TEXT,
        title TEXT NOT NULL,
        body TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('open', 'closed')),
        author TEXT,
        labels TEXT NOT NULL,
        assignees TEXT NOT NULL,
        milestone TEXT,
        issue_type TEXT,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    ) WITHOUT ROWID;
    CREATE INDEX issues_by_updated ON issues (repo, updated_at);
    CREATE TABLE comments (
        id TEXT PRIMARY KEY,
        repo TEXT NOT NULL COLLATE NOCASE,
        number TEXT NOT NULL,
        author TEXT,
        body TEXT NOT NULL,
        created_at TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX comments_by_issue ON comments (repo, number, created_at);
    CREATE TABLE labels (
        repo TEXT NOT NULL COLLATE NOCASE,
        name TEXT NOT NULL,
        color TEXT NOT NULL,
        PRIMARY KEY (repo, name)
    ) WITHOUT ROWID;
    CREATE TABLE milestones (
        repo TEXT NOT NULL COLLATE NOCASE,
        number INTEGER NOT NULL,
        title TEXT NOT NULL,
        state TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    ) WITHOUT ROWID;
    CREATE TABLE issue_types (
        repo TEXT NOT NULL COLLATE NOCASE,
        name TEXT NOT NULL,
        PRIMARY KEY (repo, name)
    ) WITHOUT ROWID;
    CREATE TABLE sub_issues (
        parent_repo TEXT NOT NULL COLLATE NOCASE,
        parent_number TEXT NOT NULL,
        child_repo TEXT NOT NULL COLLATE NOCASE,
        child_number TEXT NOT NULL,
        PRIMARY KEY (parent_repo, parent_number, child_repo, child_number)
    ) WITHOUT ROWID;
    CREATE INDEX sub_issues_by_child ON sub_issues (child_repo, child_number);
    CREATE TABLE projects (
        id TEXT PRIMARY KEY,
        owner TEXT NOT NULL,
        number INTEGER NOT NULL,
        title TEXT NOT NULL,
        can_update INTEGER NOT NULL CHECK (can_update IN (0, 1))
    ) WITHOUT ROWID;
    CREATE TABLE project_repos (
        project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
        repo TEXT NOT NULL COLLATE NOCASE,
        PRIMARY KEY (project_id, repo)
    ) WITHOUT ROWID;
    CREATE INDEX project_repos_by_repo ON project_repos (repo);
    CREATE TABLE project_fields (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        data_type TEXT NOT NULL,
        options TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX project_fields_by_project ON project_fields (project_id);
    CREATE TABLE project_items (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
        repo TEXT COLLATE NOCASE,
        number TEXT,
        updated_at TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX project_items_by_project ON project_items (project_id);
    CREATE INDEX project_items_by_issue ON project_items (repo, number);
    CREATE TABLE project_field_values (
        item_id TEXT NOT NULL REFERENCES project_items (id) ON DELETE CASCADE,
        field_id TEXT NOT NULL REFERENCES project_fields (id) ON DELETE CASCADE,
        value TEXT NOT NULL,
        PRIMARY KEY (item_id, field_id)
    ) WITHOUT ROWID;
    CREATE TABLE sync_cursors (scope TEXT PRIMARY KEY, updated_at TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE outbox (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        op_id TEXT NOT NULL UNIQUE,
        origin TEXT NOT NULL CHECK (origin IN ('human', 'agent')),
        kind TEXT NOT NULL,
        target TEXT NOT NULL COLLATE NOCASE,
        payload_json TEXT NOT NULL,
        base_updated_at TEXT,
        status TEXT NOT NULL CHECK (status IN ('pending', 'sent', 'conflict', 'failed')),
        error TEXT,
        conflict_json TEXT,
        created_at INTEGER NOT NULL,
        attempts INTEGER NOT NULL DEFAULT 0,
        next_attempt_at INTEGER NOT NULL DEFAULT 0,
        maybe_sent INTEGER NOT NULL DEFAULT 0 CHECK (maybe_sent IN (0, 1))
    );
    CREATE INDEX outbox_by_status ON outbox (status, seq);
    CREATE INDEX outbox_by_target ON outbox (target);",
    "CREATE TABLE pull_requests (
        repo TEXT NOT NULL COLLATE NOCASE,
        number INTEGER NOT NULL,
        node_id TEXT NOT NULL,
        title TEXT NOT NULL,
        body TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('open', 'closed', 'merged')),
        draft INTEGER NOT NULL CHECK (draft IN (0, 1)),
        author TEXT,
        head TEXT NOT NULL,
        base TEXT NOT NULL,
        review TEXT CHECK (review IN ('approved', 'changes_requested', 'review_required')),
        checks TEXT CHECK (checks IN ('success', 'failure', 'pending')),
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    ) WITHOUT ROWID;
    CREATE INDEX pull_requests_by_updated ON pull_requests (repo, updated_at);
    CREATE TABLE pr_comments (
        id TEXT PRIMARY KEY,
        repo TEXT NOT NULL COLLATE NOCASE,
        number INTEGER NOT NULL,
        author TEXT,
        body TEXT NOT NULL,
        created_at TEXT NOT NULL,
        FOREIGN KEY (repo, number) REFERENCES pull_requests (repo, number) ON DELETE CASCADE
    ) WITHOUT ROWID;
    CREATE INDEX pr_comments_by_pull ON pr_comments (repo, number, created_at);",
];

// Opens `github.db` (WAL), bringing its schema up to date in one transaction.
pub(crate) fn open_db(path: &Path) -> Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    migrate(&mut conn, MIGRATIONS)?;
    Ok(conn)
}

pub(crate) fn migrate(conn: &mut Connection, migrations: &[&str]) -> Result<()> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let tx = conn.transaction()?;
    for (version, sql) in (1_i64..).zip(migrations).skip(current as usize) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(conn: &Connection) -> i64 {
        conn.pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_new_db_gets_every_migration_and_reopening_runs_none_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("github.db");
        let conn = open_db(&file).unwrap();
        assert_eq!(version(&conn), MIGRATIONS.len() as i64);
        conn.execute(
            "INSERT INTO sync_cursors (scope, updated_at) VALUES ('repo:o/r', 'x')",
            [],
        )
        .unwrap();
        drop(conn);

        let conn = open_db(&file).unwrap();
        let kept: String = conn
            .query_row("SELECT updated_at FROM sync_cursors", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, "x");
    }

    #[test]
    fn a_mirror_from_before_pull_requests_upgrades_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("github.db");
        let mut conn = Connection::open(&file).unwrap();
        migrate(&mut conn, &MIGRATIONS[..1]).unwrap();
        conn.execute_batch(
            "INSERT INTO issues (repo, number, title, body, state, labels, assignees, created_at,
                 updated_at)
             VALUES ('o/r', '1', 'Kept', '', 'open', '[]', '[]', 'a', 'b');
             INSERT INTO sync_cursors (scope, updated_at) VALUES ('repo:o/r', 'b');",
        )
        .unwrap();
        drop(conn);

        let conn = open_db(&file).unwrap();
        assert_eq!(version(&conn), 2);
        let kept: String = conn
            .query_row("SELECT title FROM issues", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, "Kept");
        conn.execute_batch(
            "INSERT INTO pull_requests (repo, number, node_id, title, body, state, draft, head,
                 base, created_at, updated_at)
             VALUES ('o/r', 2, 'PR_2', 'Fix', '', 'merged', 0, 'fix', 'main', 'a', 'b');
             INSERT INTO pr_comments (id, repo, number, body, created_at)
             VALUES ('c', 'O/R', 2, 'Nice', 'b');",
        )
        .unwrap();
        // A comment on a pull request the mirror doesn't hold is refused.
        let orphan = conn.execute(
            "INSERT INTO pr_comments (id, repo, number, body, created_at)
             VALUES ('d', 'o/r', 3, 'Lost', 'b')",
            [],
        );
        assert!(orphan.is_err());
        let bad_state = conn.execute(
            "UPDATE pull_requests SET state = 'draft' WHERE number = 2",
            [],
        );
        assert!(bad_state.is_err());
    }

    #[test]
    fn later_migrations_apply_on_top_and_a_failing_one_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("t.db")).unwrap();
        let first = ["CREATE TABLE a (x INTEGER);"];
        migrate(&mut conn, &first).unwrap();
        assert_eq!(version(&conn), 1);

        let broken = [first[0], "CREATE TABLE b (y INTEGER);", "NOT SQL;"];
        assert!(migrate(&mut conn, &broken).is_err());
        assert_eq!(version(&conn), 1);
        let has_b: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'b')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!has_b);

        let fixed = [first[0], "CREATE TABLE b (y INTEGER);"];
        migrate(&mut conn, &fixed).unwrap();
        assert_eq!(version(&conn), 2);
    }
}
