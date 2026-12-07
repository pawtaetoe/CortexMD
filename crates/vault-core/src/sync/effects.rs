use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;

// A client's base for one path: the server version both sides last agreed on, and the
// `seq` of the server's `changes` row it came from (docs/02 §4, Client State).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub hash: RevHash,
    pub seq: i64,
}

// What a commit also records for sync, in its commit-point transaction:
// - `moves`: notes the commit moves, `(from, to)`. A server logs them as renames; with
//   `queue_moves`, a client queues them for the server and moves each base along.
// - `bases`: a client's bases set (`Some`) or dropped (`None`).
#[derive(Debug, Default)]
pub(crate) struct SyncEffects {
    pub moves: Vec<(VaultPath, VaultPath)>,
    pub queue_moves: bool,
    pub bases: Vec<(VaultPath, Option<Base>)>,
}

impl SyncEffects {
    // The path a commit moves to `path` from, if it moves one there.
    pub fn moved_from(&self, path: &VaultPath) -> Option<&VaultPath> {
        self.moves
            .iter()
            .find(|(_, to)| to == path)
            .map(|(from, _)| from)
    }
}

// One row for a server's `changes`: a version of `path`, or its tombstone (`hash: None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Logged {
    pub path: String,
    pub hash: Option<RevHash>,
    pub renamed_from: Option<String>,
}
