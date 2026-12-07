// A note's Git history, for versions older than a client's 30-day local history
// (docs/02 §1, docs/03 §4). Blocking: async callers run it on a blocking thread.

use std::path::Path;

use vault_core::{RevHash, VaultPath};

use crate::domain::git::{Git, GitResult};

// One commit of a note, with the note's `rev_hash` there (`None` where it was deleted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteVersion {
    pub commit: String,
    pub time: i64,
    pub author: String,
    pub hash: Option<RevHash>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryPage {
    pub entries: Vec<NoteVersion>,
    // Pass as `before` for the next page; `None` on the last.
    pub next_before: Option<String>,
}

// A page of the note's commits, newest first, older than `before` if given.
pub fn page(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    before: Option<&str>,
) -> GitResult<HistoryPage> {
    let (log, more) = git.log(repo, path.as_str(), before)?;
    let commits: Vec<&str> = log.iter().map(|entry| entry.commit.as_str()).collect();
    let blobs = git.blobs(repo, path.as_str(), &commits)?;
    let next_before = more
        .then(|| log.last().map(|entry| entry.commit.clone()))
        .flatten();
    let entries = log
        .into_iter()
        .zip(blobs)
        .map(|(entry, blob)| NoteVersion {
            commit: entry.commit,
            time: entry.time,
            author: entry.author,
            hash: blob.map(|bytes| RevHash::of(&bytes)),
        })
        .collect();
    Ok(HistoryPage {
        entries,
        next_before,
    })
}

// The note's bytes at `commit`, `None` if it wasn't there.
pub fn version(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    commit: &str,
) -> GitResult<Option<Vec<u8>>> {
    // No repository until the worker's first commit.
    if !repo.join(".git").exists() {
        return Ok(None);
    }
    Ok(git
        .blobs(repo, path.as_str(), &[commit])?
        .into_iter()
        .next()
        .flatten())
}
