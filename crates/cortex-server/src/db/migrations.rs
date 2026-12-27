use rusqlite::{Connection, TransactionBehavior};

use crate::db::DbResult;

// Forward-only; index = target user_version - 1. Never edit a shipped entry; Phase 7
// tables (invites, spaces, members, shares, links) come as new entries.
const MIGRATIONS: &[&str] = &[
    // Identity and backup for Phase 2. Tokens and codes are kept only as SHA-256 hashes;
    // `selector` and `id` are the public halves a presented token is looked up by.
    "CREATE TABLE users (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        email TEXT NOT NULL,
        vault_id TEXT NOT NULL UNIQUE,
        admin INTEGER NOT NULL CHECK (admin IN (0, 1)),
        created_at INTEGER NOT NULL
    );
    CREATE TABLE devices (
        device_id TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        selector TEXT NOT NULL UNIQUE,
        token_hash TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        last_seen_at INTEGER,
        revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1))
    );
    CREATE INDEX devices_by_user ON devices (user_id);
    CREATE TABLE agent_tokens (
        id TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        token_hash TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        last_used_at INTEGER,
        revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1))
    );
    CREATE INDEX agent_tokens_by_user ON agent_tokens (user_id);
    CREATE TABLE pairing_codes (
        code_hash TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        expires_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE backup_remotes (
        vault_id TEXT PRIMARY KEY,
        url TEXT NOT NULL
    ) WITHOUT ROWID;",
    // Phase 7a: guests (no vault), display names, email sign-in and invite codes, Peers.
    // - `users` is rebuilt to make `vault_id` nullable, keeping ids so references hold.
    // - Emails are unique case-insensitively; new ones are stored lower-cased.
    "CREATE TABLE users_v2 (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        display_name TEXT NOT NULL,
        email TEXT NOT NULL,
        vault_id TEXT UNIQUE,
        admin INTEGER NOT NULL CHECK (admin IN (0, 1)),
        guest INTEGER NOT NULL DEFAULT 0 CHECK (guest IN (0, 1)),
        created_at INTEGER NOT NULL,
        CHECK ((guest = 1) = (vault_id IS NULL)),
        CHECK (NOT (guest = 1 AND admin = 1))
    );
    INSERT INTO users_v2 (id, name, display_name, email, vault_id, admin, guest, created_at)
    SELECT id, name, name, email, vault_id, admin, 0, created_at
    FROM users;
    DROP TABLE users;
    ALTER TABLE users_v2 RENAME TO users;
    CREATE UNIQUE INDEX users_by_email ON users (lower(email));
    CREATE TABLE login_codes (
        code_hash TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        kind TEXT NOT NULL CHECK (kind IN ('invite', 'signin')),
        expires_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX login_codes_by_user ON login_codes (user_id, kind);
    CREATE TABLE peers (
        id TEXT PRIMARY KEY,
        owner INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        email TEXT NOT NULL,
        github_login TEXT,
        created_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE UNIQUE INDEX peers_by_owner_email ON peers (owner, lower(email));",
    // Phase 7b: shared spaces and their members (docs/06 §2, §4). A space's vault id is
    // `s-<slug>`; a deleted one keeps its row (and folder) until purged after 30 days.
    "CREATE TABLE spaces (
        vault_id TEXT PRIMARY KEY,
        slug TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        agent_access TEXT NOT NULL DEFAULT 'read_write'
            CHECK (agent_access IN ('read_write', 'read_only', 'none')),
        archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
        deleted_at INTEGER,
        created_at INTEGER NOT NULL,
        CHECK (vault_id = 's-' || slug)
    ) WITHOUT ROWID;
    CREATE TABLE members (
        vault_id TEXT NOT NULL REFERENCES spaces (vault_id) ON DELETE CASCADE,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
        added_at INTEGER NOT NULL,
        PRIMARY KEY (vault_id, user_id)
    ) WITHOUT ROWID;
    CREATE INDEX members_by_user ON members (user_id);
    CREATE UNIQUE INDEX members_one_owner ON members (vault_id) WHERE role = 'owner';",
    // Phase 7c: invite-only page shares (docs/06 §10). A share root's vault id is
    // `p-<page_id>`; `vault_id` is the owner's personal vault.
    // - `page_paths`: where each shared page was last found, and its title then.
    // - `share_keys`: each guest's projection key (Link Projection).
    // - `share_bases`: the owner's version behind each projected hash a guest was served, so
    //   a push merges on the base the guest had.
    // - `share_uploads`: attachments a guest uploaded, by the name they gave and the fresh
    //   one they were stored under.
    "CREATE TABLE shares (
        page_id TEXT NOT NULL,
        vault_id TEXT NOT NULL,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        level TEXT NOT NULL CHECK (level IN ('view', 'comment', 'edit')),
        state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'suspended')),
        suspended_at INTEGER,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (page_id, user_id)
    ) WITHOUT ROWID;
    CREATE INDEX shares_by_user ON shares (user_id);
    CREATE INDEX shares_by_vault ON shares (vault_id, page_id);
    CREATE TABLE page_paths (
        vault_id TEXT NOT NULL,
        page_id TEXT NOT NULL,
        path TEXT NOT NULL,
        title TEXT NOT NULL,
        PRIMARY KEY (vault_id, page_id)
    ) WITHOUT ROWID;
    CREATE TABLE share_keys (
        user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
        key BLOB NOT NULL
    );
    CREATE TABLE share_bases (
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        projected TEXT NOT NULL,
        raw TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (user_id, projected)
    ) WITHOUT ROWID;
    CREATE INDEX share_bases_by_time ON share_bases (at);
    CREATE TABLE share_uploads (
        vault_id TEXT NOT NULL,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        guest_name TEXT NOT NULL,
        owner_name TEXT NOT NULL,
        PRIMARY KEY (vault_id, user_id, guest_name)
    ) WITHOUT ROWID;",
    // Phase 7c: a guest's upload is seen only through the share root it came through
    // (docs/06 §10, Visible Attachments). Rows from before name no root, so they are dropped.
    "DROP TABLE share_uploads;
    CREATE TABLE share_uploads (
        vault_id TEXT NOT NULL,
        page_id TEXT NOT NULL,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        guest_name TEXT NOT NULL,
        owner_name TEXT NOT NULL,
        PRIMARY KEY (vault_id, page_id, user_id, guest_name)
    ) WITHOUT ROWID;",
    // Phase 7d: public links (docs/06 §10, Public Links). Codes, sessions and comment author
    // keys are kept only as hashes; `key` is the link's projection key (Link Projection).
    // - `password_strong`: the password passed the custom-name check when it was set.
    // - `upload_bytes`: what the link's uploads add up to (Decided Defaults 24).
    // - `link_sessions`: a password link's unlocked browsers, ended with the link.
    // - `link_comment_keys`: the author key hash a comment made through the link carries.
    // - `link_pages`: pages created through the link per UTC day.
    // - `link_bases`, `link_uploads`: as `share_bases` and `share_uploads`, per link.
    // - `comment_ops`: comment operations already applied, by their client-made id.
    "CREATE TABLE share_links (
        link_id TEXT PRIMARY KEY,
        page_id TEXT NOT NULL,
        vault_id TEXT NOT NULL,
        code_hash TEXT NOT NULL UNIQUE,
        slug TEXT NOT NULL DEFAULT '',
        name TEXT UNIQUE,
        password_hash TEXT,
        password_strong INTEGER NOT NULL DEFAULT 0 CHECK (password_strong IN (0, 1)),
        show_preview INTEGER NOT NULL DEFAULT 0 CHECK (show_preview IN (0, 1)),
        scope TEXT NOT NULL DEFAULT 'anyone' CHECK (scope IN ('anyone', 'invited')),
        level TEXT NOT NULL CHECK (level IN ('read', 'comment', 'write')),
        expires_at INTEGER,
        state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'suspended')),
        suspended_at INTEGER,
        key BLOB NOT NULL,
        upload_bytes INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        CHECK (name IS NULL OR password_hash IS NOT NULL OR scope = 'invited')
    ) WITHOUT ROWID;
    CREATE INDEX share_links_by_page ON share_links (vault_id, page_id);
    CREATE TABLE link_sessions (
        session_hash TEXT PRIMARY KEY,
        link_id TEXT NOT NULL REFERENCES share_links (link_id) ON DELETE CASCADE,
        expires_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX link_sessions_by_link ON link_sessions (link_id);
    CREATE TABLE link_comment_keys (
        link_id TEXT NOT NULL REFERENCES share_links (link_id) ON DELETE CASCADE,
        comment_id TEXT NOT NULL,
        key_hash TEXT NOT NULL,
        PRIMARY KEY (link_id, comment_id, key_hash)
    ) WITHOUT ROWID;
    CREATE TABLE link_pages (
        link_id TEXT NOT NULL REFERENCES share_links (link_id) ON DELETE CASCADE,
        day INTEGER NOT NULL,
        pages INTEGER NOT NULL,
        PRIMARY KEY (link_id, day)
    ) WITHOUT ROWID;
    CREATE TABLE link_bases (
        link_id TEXT NOT NULL REFERENCES share_links (link_id) ON DELETE CASCADE,
        projected TEXT NOT NULL,
        raw TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (link_id, projected)
    ) WITHOUT ROWID;
    CREATE INDEX link_bases_by_time ON link_bases (at);
    CREATE TABLE link_uploads (
        link_id TEXT NOT NULL REFERENCES share_links (link_id) ON DELETE CASCADE,
        guest_name TEXT NOT NULL,
        owner_name TEXT NOT NULL,
        PRIMARY KEY (link_id, guest_name)
    ) WITHOUT ROWID;
    CREATE TABLE comment_ops (
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        vault_id TEXT NOT NULL,
        op_id TEXT NOT NULL,
        reply TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (user_id, vault_id, op_id)
    ) WITHOUT ROWID;
    CREATE INDEX comment_ops_by_time ON comment_ops (at);",
    // Password sign-in (docs/06 §3): an Argon2id hash per user. Users from before have none
    // until an invite, a reset link or `cortex-server password` sets one. Pairing codes are
    // gone, so their table is dropped.
    "ALTER TABLE users ADD COLUMN password_hash TEXT;
    DROP TABLE pairing_codes;",
    // GitHub repositories linked to a space, `owner/name` as first typed. Unique ignoring
    // ASCII case, as GitHub matches names; the rowid keeps the order they were linked in.
    "CREATE TABLE space_repos (
        vault_id TEXT NOT NULL REFERENCES spaces (vault_id) ON DELETE CASCADE,
        repo TEXT NOT NULL COLLATE NOCASE,
        added_at INTEGER NOT NULL,
        PRIMARY KEY (vault_id, repo)
    );",
    // Device codes (docs/06 §3, More Devices): one a signed-in user makes to sign another of
    // their devices in. `login_codes` is rebuilt so its kind allows them; open codes stay.
    "CREATE TABLE login_codes_v2 (
        code_hash TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        kind TEXT NOT NULL CHECK (kind IN ('invite', 'signin', 'device')),
        expires_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    INSERT INTO login_codes_v2 (code_hash, user_id, kind, expires_at)
    SELECT code_hash, user_id, kind, expires_at
    FROM login_codes;
    DROP TABLE login_codes;
    ALTER TABLE login_codes_v2 RENAME TO login_codes;
    CREATE INDEX login_codes_by_user ON login_codes (user_id, kind);",
    // Markers of the vault lists (docs/02 §4, Asking Before Removing), each random and never
    // removed. A new one is made whenever a space or shared page may join someone's list, so a
    // restored server doesn't know the marker a device got with a root the backup lacks.
    "CREATE TABLE list_markers (
        id INTEGER PRIMARY KEY,
        marker TEXT NOT NULL UNIQUE
    );
    INSERT INTO list_markers (marker) VALUES (lower(hex(randomblob(16))));
    CREATE TRIGGER marker_of_member AFTER INSERT ON members
    BEGIN
        INSERT INTO list_markers (marker) VALUES (lower(hex(randomblob(16))));
    END;
    CREATE TRIGGER marker_of_restored_space AFTER UPDATE OF deleted_at ON spaces
    WHEN NEW.deleted_at IS NULL AND OLD.deleted_at IS NOT NULL
    BEGIN
        INSERT INTO list_markers (marker) VALUES (lower(hex(randomblob(16))));
    END;
    CREATE TRIGGER marker_of_share AFTER INSERT ON shares
    BEGIN
        INSERT INTO list_markers (marker) VALUES (lower(hex(randomblob(16))));
    END;
    CREATE TRIGGER marker_of_resumed_share AFTER UPDATE OF state ON shares
    WHEN NEW.state = 'active' AND OLD.state <> 'active'
    BEGIN
        INSERT INTO list_markers (marker) VALUES (lower(hex(randomblob(16))));
    END;",
];

// Foreign keys are off while migrating, as rebuilding a table would otherwise cascade its
// deletion to the rows that reference it; they are checked before committing.
pub fn migrate(conn: &mut Connection) -> DbResult<()> {
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let migrated = migrate_unchecked(conn);
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrated
}

fn migrate_unchecked(conn: &mut Connection) -> DbResult<()> {
    // Immediate, so the CLI and the server never both migrate from the same version.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (version, sql) in (1_i64..).zip(MIGRATIONS).skip(current as usize) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
    }
    let broken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_check)",
        [],
        |row| row.get(0),
    )?;
    if broken {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
            Some("a migration left rows referencing missing ones".to_owned()),
        ));
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrating_twice_keeps_the_latest_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        migrate(&mut conn).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }

    #[test]
    fn a_v1_database_keeps_its_users_devices_and_tokens() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute_batch(
            "INSERT INTO users (id, name, email, vault_id, admin, created_at)
            VALUES (7, 'alice', 'Alice@Example.com', '00000000000000aa', 1, 100);
            INSERT INTO devices (device_id, user_id, name, selector, token_hash, created_at)
            VALUES ('alice-laptop', 7, 'Laptop', 'sel', 'hash', 101);
            INSERT INTO agent_tokens (id, user_id, name, token_hash, created_at)
            VALUES ('tok', 7, 'claude', 'hash', 102);",
        )
        .unwrap();

        migrate(&mut conn).unwrap();

        let user: (String, String, String, Option<String>, bool, bool, i64) = conn
            .query_row(
                "SELECT name, display_name, email, vault_id, admin, guest, created_at
                FROM users WHERE id = 7",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            user,
            (
                "alice".to_owned(),
                "alice".to_owned(),
                "Alice@Example.com".to_owned(),
                Some("00000000000000aa".to_owned()),
                true,
                false,
                100,
            ),
        );
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        };
        assert_eq!(count("devices"), 1);
        assert_eq!(count("agent_tokens"), 1);
        // No password yet, and pairing codes are gone.
        let password: Option<String> = conn
            .query_row("SELECT password_hash FROM users WHERE id = 7", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(password, None);
        let pairing: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'pairing_codes')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!pairing);

        // References still point at the rebuilt table and cascade from it.
        let enforced: bool = conn
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert!(enforced);
        conn.execute("DELETE FROM users WHERE id = 7", []).unwrap();
        assert_eq!(count("devices"), 0);
        assert_eq!(count("agent_tokens"), 0);
    }

    #[test]
    fn a_database_from_before_links_keeps_its_spaces_and_links_them_once_per_name() {
        let mut conn = Connection::open_in_memory().unwrap();
        // Up to password sign-in, the version before linked repositories.
        let before = 7;
        let tx = conn.transaction().unwrap();
        for sql in &MIGRATIONS[..before] {
            tx.execute_batch(sql).unwrap();
        }
        tx.pragma_update(None, "user_version", before as i64)
            .unwrap();
        tx.execute(
            "INSERT INTO spaces (vault_id, slug, name, created_at) VALUES ('s-team', 'team', 'Team', 0)",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        migrate(&mut conn).unwrap();

        let link = |repo: &str| {
            conn.execute(
                "INSERT INTO space_repos (vault_id, repo, added_at) VALUES ('s-team', ?1, 0)",
                [repo],
            )
        };
        assert!(link("Owner/App").is_ok());
        assert!(link("owner/app").is_err());
        assert!(link("owner/api").is_ok());
        conn.execute("DELETE FROM spaces WHERE vault_id = 's-team'", [])
            .unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM space_repos", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_database_from_before_device_codes_keeps_its_open_codes_and_takes_device_ones() {
        let mut conn = Connection::open_in_memory().unwrap();
        // Up to linked repositories, the version before device codes.
        let before = 8;
        let tx = conn.transaction().unwrap();
        for sql in &MIGRATIONS[..before] {
            tx.execute_batch(sql).unwrap();
        }
        tx.pragma_update(None, "user_version", before as i64)
            .unwrap();
        tx.execute_batch(
            "INSERT INTO users (id, name, display_name, email, vault_id, admin, created_at)
            VALUES (7, 'alice', 'Alice', 'alice@example.com', 'v1', 1, 0);
            INSERT INTO login_codes (code_hash, user_id, kind, expires_at)
            VALUES ('invite-hash', 7, 'invite', 100);",
        )
        .unwrap();
        tx.commit().unwrap();

        migrate(&mut conn).unwrap();

        let kind: String = conn
            .query_row(
                "SELECT kind FROM login_codes WHERE code_hash = 'invite-hash'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "invite");
        let insert = |hash: &str, kind: &str| {
            conn.execute(
                "INSERT INTO login_codes (code_hash, user_id, kind, expires_at)
                VALUES (?1, 7, ?2, 100)",
                [hash, kind],
            )
        };
        assert!(insert("device-hash", "device").is_ok());
        assert!(insert("other-hash", "pairing").is_err());
        conn.execute("DELETE FROM users WHERE id = 7", []).unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM login_codes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn emails_are_unique_whatever_their_case() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO users (name, display_name, email, vault_id, admin, created_at)
            VALUES ('alice', 'Alice', 'Alice@Example.com', 'v1', 1, 0)",
            [],
        )
        .unwrap();
        let clash = conn.execute(
            "INSERT INTO users (name, display_name, email, guest, admin, created_at)
            VALUES ('alice-2', 'Alice', 'alice@example.com', 1, 0, 0)",
            [],
        );
        assert!(clash.is_err());
    }

    #[test]
    fn a_guest_has_no_vault_and_a_full_user_has_one() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let insert = |name: &str, vault_id: Option<&str>, guest: bool| {
            conn.execute(
                "INSERT INTO users (name, display_name, email, vault_id, admin, guest, created_at)
                VALUES (?1, ?1, ?1 || '@example.com', ?2, 0, ?3, 0)",
                rusqlite::params![name, vault_id, guest],
            )
        };
        assert!(insert("guest", None, true).is_ok());
        assert!(insert("full", Some("v1"), false).is_ok());
        assert!(insert("guest-with-vault", Some("v2"), true).is_err());
        assert!(insert("full-without-vault", None, false).is_err());
    }
}
