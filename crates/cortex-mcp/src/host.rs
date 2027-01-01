use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use vault_core::{Projection, Vault, VaultQueue};

use crate::reply::{ToolError, ToolResult};

// Work for the vault a tool call acts on.
pub type VaultTask = Box<dyn FnOnce(&mut Vault) + Send>;

// Work for a side that may be seen through a guest's lens.
pub type LensTask = Box<dyn for<'a> FnOnce(&mut Vault, Option<&GuestLens<'a>>) + Send>;

// A side seen as one invitee sees a page shared with them (docs/06 §10, Agents): only the
// root's pages and visible attachments, at root-relative paths, with links projected.
pub struct GuestLens<'a> {
    pub projection: Projection<'a>,
    // Whether the invitee may edit owner note path `owner` (Can edit there).
    pub may_edit: &'a (dyn Fn(&str) -> bool + Sync),
    // Whether the invitee may comment on owner note path `owner` (Can comment or more), so
    // their agents may add review comments there.
    pub may_comment: &'a (dyn Fn(&str) -> bool + Sync),
}

pub type HostFuture<'a> = Pin<Box<dyn Future<Output = Result<(), VaultUnavailable>> + Send + 'a>>;

pub type SidesFuture<'a> = Pin<Box<dyn Future<Output = Vec<Side>> + Send + 'a>>;

// No vault is open, or its owner has stopped, so the task never ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultUnavailable;

// One vault a host serves (docs/02 §6, Sides Served; docs/06 §4, Tool Paths).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    // Starts the side's paths in tool calls and replies: "" for the unprefixed side, else
    // `@<name>/`.
    pub prefix: String,
    // The host's own name for the vault, handed back to `run`.
    pub key: u8,
    // Whether agents may write here; writes to a side that isn't fail with POLICY_DENIED.
    pub writable: bool,
}

// Starts each share root's prefix, `@shared/<root-slug>/`.
const SHARED_PREFIX: &str = "@shared/";

impl Side {
    // A host's one vault, its paths as they are.
    pub const ONLY: Side = Side {
        prefix: String::new(),
        key: 0,
        writable: true,
    };

    // `path` on this side as tool replies name it.
    pub fn name(&self, path: &str) -> String {
        format!("{}{path}", self.prefix)
    }

    // Whether `path` is the page shared with the user itself: a share root's top holds
    // nothing else.
    pub(crate) fn is_shared_root(&self, path: &str) -> bool {
        let root = self.prefix.strip_prefix(SHARED_PREFIX);
        root.is_some_and(|slug| !slug.is_empty()) && !path.contains('/')
    }
}

// Resolves the vaults tool calls act on and runs work on each one task at a time, so
// concurrent calls serialize. The server and the desktop app each supply their own: the
// app routes tasks to the threads owning its open vaults.
pub trait VaultHost: Send + Sync + 'static {
    // The vaults served now, at most one unprefixed. The first takes writes no path
    // addresses (kb_capture). Default: one vault, unprefixed.
    fn sides(&self) -> SidesFuture<'_> {
        Box::pin(async { vec![Side::ONLY] })
    }

    // Resolves once `task` has run on `side`, or with VaultUnavailable if it never will.
    fn run(&self, side: Side, task: VaultTask) -> HostFuture<'_>;

    // As `run`, handing the task the guest's lens when `side` is a page shared with the
    // user. Default: no side is, so the vault is seen as it is.
    fn run_lensed(&self, side: Side, task: LensTask) -> HostFuture<'_> {
        self.run(side, Box::new(move |vault| task(vault, None)))
    }
}

// The side a tool's `path` is on, among `sides`, and the path inside it:
// - A served prefix picks its side and is stripped.
// - Any other `@` path fails while a prefixed side is served.
// - Else the unprefixed side takes the path as it is.
pub(crate) fn resolve<'p>(sides: &[Side], path: &'p str) -> ToolResult<(Side, &'p str)> {
    let path = path.trim();
    let prefixed = sides.iter().filter(|side| !side.prefix.is_empty());
    if let Some(side) = prefixed
        .clone()
        .find(|side| path.starts_with(side.prefix.as_str()))
    {
        return Ok((side.clone(), &path[side.prefix.len()..]));
    }
    let unprefixed = sides.iter().find(|side| side.prefix.is_empty());
    match unprefixed {
        Some(side) if !(path.starts_with('@') && prefixed.clone().next().is_some()) => {
            Ok((side.clone(), path))
        }
        _ => {
            let served: Vec<&str> = prefixed.map(|side| side.prefix.as_str()).collect();
            Err(ToolError::Invalid(format!(
                "{path} names no vault this endpoint serves; prefix a path with one of {} or none",
                served.join(", "),
            )))
        }
    }
}

// A vault's own thread (`VaultService`), so tool calls share its one writer.
impl VaultHost for VaultQueue {
    fn run(&self, _: Side, task: VaultTask) -> HostFuture<'_> {
        Box::pin(async move {
            VaultQueue::run(self, task)
                .await
                .map_err(|_| VaultUnavailable)
        })
    }
}

// One vault behind a lock, each task on Tokio's blocking pool.
#[derive(Clone)]
pub struct SharedVault {
    vault: Arc<Mutex<Vault>>,
}

impl SharedVault {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault: Arc::new(Mutex::new(vault)),
        }
    }
}

impl VaultHost for SharedVault {
    fn run(&self, _: Side, task: VaultTask) -> HostFuture<'_> {
        let vault = Arc::clone(&self.vault);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                // A panicking task leaves no half-written file: every commit is atomic.
                let mut vault = vault.lock().unwrap_or_else(PoisonError::into_inner);
                task(&mut vault);
            })
            .await
            .map_err(|_| VaultUnavailable)
        })
    }
}
