// The check of a guest's links before their text is stored (docs/06 §10, Link Projection), run
// away from the vault's thread for the MCP tools and the server's routes.
use tokio::sync::Semaphore;
use tokio::task::spawn_blocking;
use vault_core::{LinkCheck, RevHash};

// Times one save is worked out: a page may change while its text is checked.
pub const MAX_TRIES: usize = 4;

// Checks run at once, as each may hold many times its page in memory.
static CHECKS: Semaphore = Semaphore::const_new(2);

// The id to let `check`'s text be stored with, once it passed.
pub async fn passed(check: LinkCheck) -> Option<RevHash> {
    // Never closed, so this only waits.
    let _turn = CHECKS.acquire().await.ok()?;
    let ran = spawn_blocking(move || check.passes().then(|| check.id())).await;
    ran.unwrap_or_else(|error| {
        tracing::error!(%error, "A check of a guest's links failed");
        None
    })
}
