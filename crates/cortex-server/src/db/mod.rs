// `/data/server.db`: the server directory (docs/02 §2, Server Directory). Not per vault;
// WAL with `synchronous=FULL`, migrated forward with `PRAGMA user_version`. Each table's
// queries are in its own module, as functions over a connection or transaction.

pub mod agent_tokens;
pub mod backup_remotes;
pub mod comment_ops;
pub mod devices;
pub mod links;
pub mod login_codes;
mod migrations;
pub mod pairing_codes;
pub mod peers;
pub mod shares;
pub mod spaces;
pub mod users;

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, Transaction, TransactionBehavior};

pub type DbResult<T> = rusqlite::Result<T>;

// The CLI and the server may write at once; a writer waits this long for the other.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub struct ServerDb {
    conn: Connection,
}

impl ServerDb {
    pub fn open(path: &Path) -> DbResult<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        migrations::migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    // Runs `work` in one immediate transaction, committed only if it succeeds.
    pub fn in_transaction<T, E: From<rusqlite::Error>>(
        &mut self,
        work: impl FnOnce(&Transaction) -> Result<T, E>,
    ) -> Result<T, E> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = work(&tx)?;
        tx.commit()?;
        Ok(result)
    }
}

// Seconds since the Unix epoch.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}
