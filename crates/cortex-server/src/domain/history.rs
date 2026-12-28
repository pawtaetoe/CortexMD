// A note's Git history, for versions older than a client's 30-day local history
// (docs/02 §1, docs/03 §4). Blocking: async callers run it on a blocking thread.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use vault_core::{Departure, RevHash, VaultPath};

use crate::domain::git::{CommitChanges, Git, GitResult, HISTORY_PAGE, LogEntry};
use crate::domain::shares::ShareView;

// Entries a Recent Changes page holds (docs/06 §8).
pub const RECENT_CHANGES: usize = 50;
// Pages of hidden changes one read passes over before answering with none.
const HIDDEN_PAGES_SKIPPED: usize = 10;
// Files of one long commit looked up in Git's log at once, as each is an argument to it.
const MAX_CHECKED: usize = 500;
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    versions(git, repo, path, log, more, |bytes| bytes)
}

// How anyone but the vault's owner sees a note's history: a guest, or a space's member.
pub struct HistoryView {
    // What a guest's versions are projected through; a member reads them as stored.
    pub projected: Option<ShareView>,
    // Git's whole history of the path is an earlier note's: the note is gone, or new there
    // since the last commit.
    pub earlier: bool,
}

// `page` for all but the owner: only versions since the note was last missing, as an earlier
// note at its path isn't theirs to read. Each hash is taken of the version as `seen` shows it.
pub fn page_since_missing(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    before: Option<&str>,
    seen: impl Fn(Vec<u8>) -> Vec<u8>,
) -> GitResult<HistoryPage> {
    let mut log = since_missing(git, repo, path)?;
    if let Some(before) = before {
        let at = log
            .iter()
            .position(|entry| entry.commit.starts_with(before));
        log = log.split_off(at.map_or(log.len(), |at| at + 1));
    }
    let more = log.len() > HISTORY_PAGE;
    log.truncate(HISTORY_PAGE);
    versions(git, repo, path, log, more, seen)
}

fn since_missing(git: &Git, repo: &Path, path: &VaultPath) -> GitResult<Vec<LogEntry>> {
    let mut logs = git.log_since_missing(repo, &[path.as_str().to_owned()], None)?;
    Ok(logs.remove(path.as_str()).unwrap_or_default())
}

// The page of `log`'s versions, each hash taken of the version as `seen` shows it.
fn versions(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    log: Vec<LogEntry>,
    more: bool,
    seen: impl Fn(Vec<u8>) -> Vec<u8>,
) -> GitResult<HistoryPage> {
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
    pub deleted: bool,
    pub user: String,
    pub actor: String,
}

// The files whose changes anyone but the vault's owner sees. Read before the changes are.
#[derive(Default)]
pub struct VisibleFiles {
    // Each path there now, with the path to show it at; not those new at their path since the
    // last commit.
    pub present: HashMap<String, String>,
    // Each path's departures, oldest first; `deleted` only where the reader may see it.
    pub departures: HashMap<String, Vec<Departure>>,
}

impl VisibleFiles {
    fn shows(&self, change: &VaultChange) -> bool {
        match change.deleted {
            true => self.shows_deletion(change),
            false => self.present.contains_key(&change.path),
        }
    }

    // A commit records the path's last departure before it. One in the commit's own second may
    // have come after it, so then each it could be must be a deletion to show.
    fn shows_deletion(&self, change: &VaultChange) -> bool {
        let Some(departures) = self.departures.get(&change.path) else {
            return false;
        };
        let earlier = departures.iter().rfind(|left| left.at < change.time);
        let beside = departures.iter().filter(|left| left.at == change.time);
        let mut possible = beside.chain(earlier).peekable();
        possible.peek().is_some() && possible.all(|left| left.deleted)
    }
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
    let commits = page_of_commits(git, repo, before, under)?;
    let changes = commits.into_iter().flat_map(files_changed);
    Ok(changes.take(RECENT_CHANGES).collect())
}

// The newest commits before `before`, whole, up to `RECENT_CHANGES` files in all; the first
// however many it has.
fn page_of_commits(
    git: &Git,
    repo: &Path,
    before: Option<&str>,
    under: &[String],
) -> GitResult<Vec<CommitChanges>> {
    let mut commits = git.changes(repo, before, RECENT_CHANGES, under)?;
    let mut files = 0;
    let fitting = commits.iter().take_while(|commit| {
        files += commit.files.len();
        files <= RECENT_CHANGES
    });
    let count = fitting.count().max(1);
    commits.truncate(count);
    Ok(commits)
}

fn files_changed(commit: CommitChanges) -> impl Iterator<Item = VaultChange> {
    let (user, actor) = match (commit.user, commit.actor) {
        (Some(user), Some(actor)) => (user, actor),
        _ => from_author(&commit.author),
    };
    commit.files.into_iter().map(move |file| VaultChange {
        commit: commit.commit.clone(),
        time: commit.time,
        path: file.path,
        deleted: file.deleted,
        user: user.clone(),
        actor: actor.clone(),
    })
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

// `version` for all but the owner: only at the commits `page_since_missing` lists.
pub fn version_since_missing(
    git: &Git,
    repo: &Path,
    path: &VaultPath,
    commit: &str,
) -> GitResult<Option<Vec<u8>>> {
    let log = since_missing(git, repo, path)?;
    match log.iter().find(|entry| entry.commit.starts_with(commit)) {
        Some(entry) => version(git, repo, path, &entry.commit),
        None => Ok(None),
    }
}

// `recent_changes` for all but the owner: only those `visible` shows, and of a file there now
// only since it was last missing.
pub fn changes_since_missing(
    git: &Git,
    repo: &Path,
    mut before: Option<String>,
    under: &[String],
    visible: &VisibleFiles,
) -> GitResult<Vec<VaultChange>> {
    // A page of only hidden changes is skipped, so the reader's cursor can move on.
    for _ in 0..HIDDEN_PAGES_SKIPPED {
        let commits = page_of_commits(git, repo, before.as_deref(), under)?;
        let Some(last) = commits.last() else {
            break;
        };
        before = Some(last.commit.clone());
        // Cut to a page only once filtered, or hidden files would crowd out one to show.
        let page = commits
            .into_iter()
            .flat_map(files_changed)
            .filter(|change| visible.shows(change))
            .take(MAX_CHECKED)
            .collect();
        let mut shown = keep_since_missing(git, repo, page)?;
        shown.truncate(RECENT_CHANGES);
        for change in &mut shown {
            if let Some(path) = visible.present.get(&change.path) {
                change.path.clone_from(path);
            }
        }
        if !shown.is_empty() {
            return Ok(shown);
        }
    }
    Ok(Vec::new())
}

// The deletions in `changes`, newest first, and the changes made since the file at their path was
// last missing. Only a deletion after the oldest can hide one, so no commit before it is read.
fn keep_since_missing(
    git: &Git,
    repo: &Path,
    changes: Vec<VaultChange>,
) -> GitResult<Vec<VaultChange>> {
    let paths: BTreeSet<String> = changes.iter().map(|change| change.path.clone()).collect();
    let oldest = changes.last().map(|change| &*change.commit);
    let logs = git.log_since_missing(repo, &Vec::from_iter(paths), oldest)?;
    let kept: HashSet<(&str, &str)> = logs
        .iter()
        .flat_map(|(path, log)| {
            log.iter()
                .map(|entry| (path.as_str(), entry.commit.as_str()))
        })
        .collect();
    Ok(changes
        .into_iter()
        .filter(|change| {
            change.deleted || kept.contains(&(change.path.as_str(), change.commit.as_str()))
        })
        .collect())
}
