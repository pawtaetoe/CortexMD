// A note's Git history, for versions older than a client's 30-day local history
// (docs/02 §1, docs/03 §4). Blocking: async callers run it on a blocking thread.

use std::path::Path;

use vault_core::{RevHash, VaultPath};

use crate::domain::git::{Git, GitResult};

// Entries a Recent Changes page holds (docs/06 §8).
pub const RECENT_CHANGES: usize = 50;
// How an agent's commits name their author.
const AGENT_SUFFIX: &str = "'s agent";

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
    page_seen(git, repo, path, before, |bytes| bytes)
}

// `page`, with each version's hash taken of it as `seen` shows it (a guest's projection).
pub fn page_seen(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    before: Option<&str>,
    seen: impl Fn(Vec<u8>) -> Vec<u8>,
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
            hash: blob.map(|bytes| RevHash::of(&seen(bytes))),
        })
        .collect();
    Ok(HistoryPage {
        entries,
        next_before,
    })
}

// One file one commit changed, and who changed it (docs/06 §8, Activity).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultChange {
    pub commit: String,
    pub time: i64,
    pub path: String,
    pub user: String,
    pub actor: String,
}

// What `recent_changes` keeps to for note `page`: the page and its sub-page folder.
pub fn page_and_below(page: &VaultPath) -> Vec<String> {
    let slug = page.as_str().strip_suffix(".md").unwrap_or(page.as_str());
    vec![page.as_str().to_owned(), slug.to_owned()]
}

// The newest `RECENT_CHANGES` files changed, one per file per commit, in commits older
// than `before` if given; with `under` (`page_and_below`), only files there. A page ends at
// a commit's end, unless one commit alone is longer.
pub fn recent_changes(
    git: &Git,
    repo: &Path,
    before: Option<&str>,
    under: &[String],
) -> GitResult<Vec<VaultChange>> {
    let mut changes = Vec::new();
    for commit in git.changes(repo, before, RECENT_CHANGES, under)? {
        let room = RECENT_CHANGES - changes.len();
        if commit.paths.len() > room && !changes.is_empty() {
            break;
        }
        let (user, actor) = match (commit.user, commit.actor) {
            (Some(user), Some(actor)) => (user, actor),
            _ => from_author(&commit.author),
        };
        changes.extend(commit.paths.into_iter().take(room).map(|path| VaultChange {
            commit: commit.commit.clone(),
            time: commit.time,
            path,
            user: user.clone(),
            actor: actor.clone(),
        }));
        if changes.len() == RECENT_CHANGES {
            break;
        }
    }
    Ok(changes)
}

// The user and actor of a commit made before trailers were written, from its author name
// (`alice` or `alice's agent`).
fn from_author(author: &str) -> (String, String) {
    match author.strip_suffix(AGENT_SUFFIX) {
        Some(user) => (user.to_owned(), "agent".to_owned()),
        None => (author.to_owned(), "human".to_owned()),
    }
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
