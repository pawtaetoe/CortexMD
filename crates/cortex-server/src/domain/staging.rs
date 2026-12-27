// What the Git worker commits, and as whom (docs/02 §5): notes and `.attachments/`,
// never `.cortex/`, and no attachment over 25 MB, so the repository stays small.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use vault_core::{ATTACHMENTS_PREFIX, Actor, ActorKind};

use crate::domain::git::{Git, GitResult, StatusEntry};

// Attachments larger than this still sync but have no Git history (docs/02 §5).
pub const MAX_COMMITTED_ATTACHMENT_BYTES: u64 = 25 * 1024 * 1024;
// Domain for authors with no known address; `.invalid` never resolves.
const UNKNOWN_EMAIL_DOMAIN: &str = "users.cortexmd.invalid";
// Commit trailers naming the writing user and actor.
pub const USER_TRAILER: &str = "Cortex-User";
pub const ACTOR_TRAILER: &str = "Cortex-Actor";

// Whose writes a commit holds: a user and how they wrote (`human`, `agent`, `sync` or
// `outside`), recorded in the commit as `(user, actor)` (docs/06 §8, Attribution).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Author {
    pub user: String,
    pub actor: &'static str,
}

impl Author {
    pub fn of(actor: &Actor) -> Self {
        Self {
            user: actor.user.clone(),
            actor: actor.kind.as_str(),
        }
    }

    pub fn human(user: &str) -> Self {
        Self {
            user: user.to_owned(),
            actor: ActorKind::Human.as_str(),
        }
    }

    // `alice` or `alice's agent`.
    pub fn display_name(&self) -> String {
        if self.actor == ActorKind::Agent.as_str() {
            format!("{}'s agent", self.user)
        } else {
            self.user.clone()
        }
    }

    // The trailers recording who wrote a commit, read back by Recent Changes.
    pub fn trailers(&self) -> String {
        format!(
            "{USER_TRAILER}: {}\n{ACTOR_TRAILER}: {}",
            self.user, self.actor
        )
    }

    // `Name <email>` for `git commit --author`; `email` is the user's, if known. A writer
    // with no account, like "Guest via link", gets an address made of safe characters only.
    pub fn signature(&self, email: Option<&str>) -> String {
        let email = email.map(str::to_owned).unwrap_or_else(|| {
            let local: String = self
                .user
                .chars()
                .map(
                    |char| match char.is_ascii_alphanumeric() || matches!(char, '.' | '_' | '-') {
                        true => char,
                        false => '-',
                    },
                )
                .collect();
            format!("{local}@{UNKNOWN_EMAIL_DOMAIN}")
        });
        format!("{} <{email}>", self.display_name())
    }
}

// Whether a changed path is committed. `size` is the file's size, `None` once deleted.
pub fn should_stage(path: &str, size: Option<u64>) -> bool {
    if let Some(attachment) = path.strip_prefix(ATTACHMENTS_PREFIX) {
        return !attachment.is_empty()
            && size.is_none_or(|bytes| bytes <= MAX_COMMITTED_ATTACHMENT_BYTES);
    }
    path.ends_with(".md") && !path.split('/').any(|segment| segment.starts_with('.'))
}

// The paths to commit, grouped by author: each path's latest writer from `authors`, or of
// a folder holding it (a moved folder is announced by its own path), else `fallback`.
pub fn group_by_author(
    paths: Vec<String>,
    authors: &HashMap<String, Author>,
    fallback: &Author,
) -> BTreeMap<Author, Vec<String>> {
    let mut groups: BTreeMap<Author, Vec<String>> = BTreeMap::new();
    for path in paths {
        let author = authors.get(&path).or_else(|| {
            authors
                .iter()
                .filter(|(folder, _)| {
                    path.strip_prefix(folder.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
                })
                .max_by_key(|(folder, _)| folder.len())
                .map(|(_, author)| author)
        });
        groups
            .entry(author.unwrap_or(fallback).clone())
            .or_default()
            .push(path);
    }
    groups
}

fn message(paths: &[String], author: &Author) -> String {
    let subject = match paths {
        [one] => format!("Update {one}"),
        many => format!("Update {} files", many.len()),
    };
    format!("{subject}\n\n{}", author.trailers())
}

// Commits the vault at `repo` as it is now, one commit per author; run under the vault's
// write lock. `email_of` gives a user's address. Returns how many commits were made.
// A file among `deleted` that is back is first committed as gone, by `fallback`, so its
// history shows where the earlier one ended.
pub fn stage_and_commit(
    git: &Git,
    repo: &Path,
    deleted: &HashSet<String>,
    authors: &HashMap<String, Author>,
    fallback: &Author,
    email_of: impl Fn(&str) -> Option<String>,
) -> GitResult<usize> {
    git.init(repo)?;
    let mut remade: Vec<String> = deleted
        .iter()
        .filter(|path| should_stage(path, None) && repo.join(path).is_file())
        .cloned()
        .collect();
    let mut commits = 0;
    if !remade.is_empty() {
        remade.sort();
        git.unstage(repo, &remade)?;
        let signature = fallback.signature(email_of(&fallback.user).as_deref());
        if git.commit(repo, &signature, &message(&remade, fallback))? {
            commits += 1;
        }
    }
    let changed: Vec<String> = git
        .status(repo)?
        .into_iter()
        .filter(|entry| should_stage(&entry.path, size_of(repo, entry)))
        .map(|entry| entry.path)
        .collect();
    for (author, mut paths) in group_by_author(changed, authors, fallback) {
        paths.sort();
        git.add(repo, &paths)?;
        let signature = author.signature(email_of(&author.user).as_deref());
        if git.commit(repo, &signature, &message(&paths, &author))? {
            commits += 1;
        }
    }
    Ok(commits)
}

fn size_of(repo: &Path, entry: &StatusEntry) -> Option<u64> {
    if entry.deleted {
        return None;
    }
    // Vanished since the status: staged as a deletion.
    fs::metadata(repo.join(&entry.path))
        .ok()
        .map(|meta| meta.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn notes_are_staged_but_not_in_hidden_folders() {
        assert!(should_stage("plan.md", Some(10)));
        assert!(should_stage("projects/plan/steps.md", Some(10)));
        assert!(should_stage("plan.md", None));
        assert!(!should_stage(".cortex/state.db", Some(10)));
        assert!(!should_stage(".cortex/history/notes.md", Some(10)));
        assert!(!should_stage(".obsidian/workspace.md", Some(10)));
        assert!(!should_stage("plan/.draft.md", Some(10)));
        assert!(!should_stage("plan.txt", Some(10)));
        assert!(!should_stage("plan.md.swp", Some(10)));
    }

    #[test]
    fn attachments_are_staged_up_to_25_mb() {
        assert!(should_stage(".attachments/a1b2.png", Some(25 * MB)));
        assert!(!should_stage(".attachments/a1b2.mov", Some(25 * MB + 1)));
        assert!(should_stage(".attachments/a1b2.mov", None));
        assert!(should_stage(".attachments/a1b2.pdf", Some(0)));
        assert!(!should_stage(".attachments/", Some(0)));
        assert!(!should_stage("notes/.attachments/a.png", Some(10)));
    }

    fn author(user: &str, agent: bool) -> Author {
        let kind = if agent {
            ActorKind::Agent
        } else {
            ActorKind::Human
        };
        Author::of(&Actor::new(user, kind))
    }

    #[test]
    fn paths_group_by_their_latest_writer_or_folder_else_the_owner() {
        let owner = author("alice", false);
        let agent = author("alice", true);
        let authors = HashMap::from([
            ("inbox/2026-12-07.md".to_owned(), agent.clone()),
            ("projects".to_owned(), owner.clone()),
            ("projects/cortex".to_owned(), agent.clone()),
        ]);
        let groups = group_by_author(
            vec![
                "inbox/2026-12-07.md".to_owned(),
                "projects/cortex/plan.md".to_owned(),
                "projects/other.md".to_owned(),
                "projectsx.md".to_owned(),
                "outside.md".to_owned(),
            ],
            &authors,
            &owner,
        );
        assert_eq!(
            groups,
            BTreeMap::from([
                (
                    owner.clone(),
                    vec![
                        "projects/other.md".to_owned(),
                        "projectsx.md".to_owned(),
                        "outside.md".to_owned(),
                    ],
                ),
                (
                    agent,
                    vec![
                        "inbox/2026-12-07.md".to_owned(),
                        "projects/cortex/plan.md".to_owned(),
                    ],
                ),
            ]),
        );
    }

    #[test]
    fn agents_sign_as_their_users_agent() {
        assert_eq!(
            author("alice", true).signature(Some("alice@example.com")),
            "alice's agent <alice@example.com>",
        );
        assert_eq!(
            author("bob", false).signature(None),
            "bob <bob@users.cortexmd.invalid>",
        );
    }

    #[test]
    fn commit_messages_carry_the_user_and_actor_as_trailers() {
        let syncing = Author::of(&Actor::new("bob", ActorKind::Sync));
        assert_eq!(
            message(&["a.md".to_owned()], &syncing),
            "Update a.md\n\nCortex-User: bob\nCortex-Actor: sync",
        );
        assert_eq!(syncing.display_name(), "bob");
    }
}
