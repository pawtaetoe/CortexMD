// What a sync server and client exchange (docs/02 §4), the same over HTTP and in process.

use serde::{Deserialize, Serialize};

use crate::notes::path::fold;
use crate::store::hash::RevHash;

// This build's version, sent as `server_version` and checked against `min_client_version`.
pub const SYNC_VERSION: &str = env!("CARGO_PKG_VERSION");
// The oldest client a server built from this source still syncs with.
pub const MIN_CLIENT_VERSION: &str = "0.1.0";
// How long tombstones, replaced versions and their blobs are kept (docs/02 §4).
pub const SYNC_RETENTION_SECS: i64 = 90 * 24 * 60 * 60;
// Headers of `/sync/file`: the body's SHA-256, the base a push was made on, and the
// `changes` row a served file came from.
pub const CONTENT_SHA256_HEADER: &str = "x-content-sha256";
pub const BASE_HASH_HEADER: &str = "x-base-hash";
pub const SEQ_HEADER: &str = "x-seq";

// The paths changed since a client's `since`, or every path when `full`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub server_version: String,
    pub min_client_version: String,
    pub epoch: String,
    // The newest `seq` on the server: the client's next `since`.
    pub seq: i64,
    // Every live path and every kept tombstone, not only those after `since`.
    pub full: bool,
    // Each path once, at its newest row.
    pub entries: Vec<ManifestEntry>,
    // Moves after `since`, oldest first; none in a full manifest.
    pub moves: Vec<ManifestMove>,
    // The log no longer has a version the client asked about: an older copy was restored. Left
    // out when it has them all, and for a client that didn't ask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base_lost: bool,
}

impl Manifest {
    // Leaves only the deletes and creates of renames in case, for an app that didn't ask for
    // their moves: apps up to 0.5.1 stop syncing at one.
    pub fn drop_case_moves(&mut self) {
        self.moves
            .retain(|moved| fold(&moved.from) != fold(&moved.to));
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub path: String,
    pub hash: Option<String>,
    pub deleted: bool,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestMove {
    pub from: String,
    pub to: String,
    pub seq: i64,
}

// A file as the server has it, with the `changes` row it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub bytes: Vec<u8>,
    pub hash: RevHash,
    pub seq: i64,
}

// What a server did with a push or a delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    // Stored as sent (`hash: None` once deleted), at row `seq`.
    Accepted {
        hash: Option<RevHash>,
        seq: i64,
    },
    // Stored as `bytes`, merged with the server's version or normalized; the client adopts
    // it as both file and base.
    Merged {
        bytes: Vec<u8>,
        hash: RevHash,
        seq: i64,
    },
}

// The JSON answer to a push, delete or move over HTTP. A merged file's bytes are fetched
// after, so the answer stays small.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushReply {
    pub merged: bool,
    pub hash: Option<String>,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRequest {
    pub from: String,
    pub to: String,
}

impl From<&Pushed> for PushReply {
    fn from(pushed: &Pushed) -> Self {
        match pushed {
            Pushed::Accepted { hash, seq } => Self {
                merged: false,
                hash: hash.as_ref().map(|hash| hash.as_str().to_owned()),
                seq: *seq,
            },
            Pushed::Merged { hash, seq, .. } => Self {
                merged: true,
                hash: Some(hash.as_str().to_owned()),
                seq: *seq,
            },
        }
    }
}

// Whether dotted `version` is `min` or newer; a part that isn't a number counts as 0.
pub fn version_at_least(version: &str, min: &str) -> bool {
    let parts = |text: &str| -> Vec<u64> {
        text.split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    let (mut have, mut need) = (parts(version), parts(min));
    let len = have.len().max(need.len());
    have.resize(len, 0);
    need.resize(len, 0);
    have >= need
}

#[cfg(test)]
mod tests {
    use super::*;

    // As a server up to 0.5.1 answers, and as an app up to 0.5.1 must go on being answered.
    #[test]
    fn a_manifest_without_a_loss_reads_and_writes_as_before() {
        let before = concat!(
            r#"{"server_version":"0.5.1","min_client_version":"0.1.0","epoch":"e","seq":1,"#,
            r#""full":true,"entries":[{"path":"a.md","hash":null,"deleted":true,"seq":1}],"#,
            r#""moves":[]}"#,
        );
        let manifest: Manifest = serde_json::from_str(before).unwrap();
        assert!(!manifest.base_lost);
        assert_eq!(serde_json::to_string(&manifest).unwrap(), before);
    }

    #[test]
    fn versions_compare_part_by_part() {
        assert!(version_at_least("0.1.0", "0.1.0"));
        assert!(version_at_least("0.10.0", "0.9.9"));
        assert!(version_at_least("1.0", "0.9.9"));
        assert!(!version_at_least("0.1.0", "0.1.1"));
        assert!(!version_at_least("0.9", "0.10"));
    }
}
