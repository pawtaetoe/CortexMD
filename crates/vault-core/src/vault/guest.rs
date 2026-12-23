// A share root as an invitee's agents see it (docs/06 §10, Agents): notes at root-relative
// paths with links projected, revs of the projected text, search matching only that text,
// and edits made on it and mapped back. Callers pass owner paths in the root's namespace.
use super::agent::moved_event;
use super::{NoteSlice, Outline, OutlineLink, Vault, slug_of};
use crate::error::{Result, VaultError};
use crate::index::index_db::{
    CalendarEvent, CalendarTask, ListedTask, SearchFilter, SearchHit, TaskQuery, is_cjk,
};
use crate::index::links::link_line;
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::path::VaultPath;
use crate::notes::policy::{AgentOp, WritePolicy, authorize};
use crate::notes::projection::Projection;
use crate::notes::review::{self, Annotation, ReviewMode};
use crate::notes::section::{self, SectionMode, slice_lines};
use crate::notes::tasks::set_task_done;
use crate::store::hash::RevHash;
use crate::store::writer::Change;

// Hits a guest search takes from the index before keeping those the projected text matches.
const SEARCH_CANDIDATES: usize = 200;
// Longest snippet line a guest search returns, in characters.
const SNIPPET_CHARS: usize = 200;

// An agent edit made on a note's projected text.
pub enum ProjectedEdit<'a> {
    PatchSection {
        heading: &'a str,
        content: &'a str,
        mode: SectionMode,
    },
    Review {
        mode: ReviewMode,
        annotations: &'a [Annotation],
    },
    SetTaskDone {
        line: usize,
        done: bool,
    },
    MoveEvent {
        date: &'a str,
    },
}

impl Vault {
    // The rev a guest knows note `owner` by: the hash of its projected text.
    pub fn guest_rev(&self, owner: &VaultPath, view: &Projection) -> Result<RevHash> {
        let (text, _) = self.read_text(owner)?;
        Ok(RevHash::of(view.project(&text).as_bytes()))
    }

    // `read_lines` on the projected text; an attachment's extracted text as it is.
    pub fn guest_read_lines(
        &self,
        owner: &VaultPath,
        start: Option<usize>,
        end: Option<usize>,
        view: &Projection,
    ) -> Result<NoteSlice> {
        if !owner.is_note() {
            return self.read_lines(owner, start, end);
        }
        let (text, _) = self.read_text(owner)?;
        let seen = view.project(&text);
        let slice = slice_lines(&seen, start, end);
        Ok(NoteSlice {
            text: slice.text.to_owned(),
            frontmatter: Envelope::split(&seen).frontmatter_map(),
            rev_hash: RevHash::of(seen.as_bytes()),
            start_line: slice.start,
            end_line: slice.end,
            total_lines: slice.total,
        })
    }

    // `outline` on the projected text, with only the visible pages linking to it, each
    // snippet its projected line.
    pub fn guest_outline(&self, owner: &VaultPath, view: &Projection) -> Result<Outline> {
        let (text, _) = self.read_text(owner)?;
        let seen = view.project(&text);
        let mut backlinks = Vec::new();
        for link in self.linked_from(owner)? {
            let Some(guest) = view.scope.to_guest(&link.path) else {
                continue;
            };
            let referrer = VaultPath::parse(&link.path)?;
            let referrer_text = match self.read_text(&referrer) {
                Err(VaultError::NotFound(_)) => continue,
                result => result?.0,
            };
            let envelope = Envelope::split(&referrer_text);
            let Some(line) = link_line(envelope.body, slug_of(owner)) else {
                continue;
            };
            let line = envelope.body_line() + line - 1;
            let shown = view.project(&referrer_text);
            backlinks.push(OutlineLink {
                path: guest,
                title: view.project(&link.title),
                line,
                snippet: snippet_of(shown.lines().nth(line - 1).unwrap_or_default()),
            });
        }
        Ok(Outline {
            rev_hash: RevHash::of(seen.as_bytes()),
            headings: section::outline(&seen),
            backlinks,
        })
    }

    // Notes in the namespace whose projected text matches `query`, at guest paths, so a
    // link target or alias the guest can't see is never a hit (docs/06 §10, Search on
    // Projected Text).
    pub fn guest_search(
        &self,
        query: &str,
        filter: &SearchFilter,
        limit: usize,
        view: &Projection,
    ) -> Result<Vec<SearchHit>> {
        let prefix = view.scope.owner_prefix();
        let filter = SearchFilter {
            under: Some(&prefix),
            ..*filter
        };
        let mut hits = Vec::new();
        for hit in self
            .indexer
            .search_filtered(query, &filter, SEARCH_CANDIDATES)?
        {
            if hits.len() == limit {
                break;
            }
            let Some(guest) = view.scope.to_guest(&hit.path) else {
                continue;
            };
            let text = match self.read_text(&VaultPath::parse(&hit.path)?) {
                Err(VaultError::NotFound(_)) => continue,
                result => result?.0,
            };
            let seen = view.project(&text);
            let Some(snippet) = matched_snippet(&seen, &guest, query) else {
                continue;
            };
            hits.push(SearchHit {
                path: guest,
                title: view.project(&hit.title),
                snippet,
                rev_hash: RevHash::of(seen.as_bytes()),
                ..hit
            });
        }
        Ok(hits)
    }

    // `calendar` keeping the namespace's events and tasks, at guest paths, with projected
    // titles, task text and revs.
    pub fn guest_calendar(
        &self,
        from: &str,
        to: &str,
        view: &Projection,
    ) -> Result<(Vec<CalendarEvent>, Vec<CalendarTask>)> {
        let (events, tasks) = self.calendar(from, to)?;
        let events = events
            .into_iter()
            .filter_map(|event| {
                Some(CalendarEvent {
                    path: view.scope.to_guest(&event.path)?,
                    title: view.project(&event.title),
                    ..event
                })
            })
            .collect();
        let mut seen = Vec::new();
        for mut task in tasks {
            let Some(guest) = view.scope.to_guest(&task.path) else {
                continue;
            };
            task.rev_hash = self.guest_rev(&VaultPath::parse(&task.path)?, view)?;
            task.path = guest;
            task.title = view.project(&task.title);
            task.task.text = view.project(&task.task.text);
            seen.push(task);
        }
        Ok((events, seen))
    }

    // `tasks` keeping the namespace's, at guest paths, with projected titles, text and revs;
    // `query.page` is a guest path.
    pub fn guest_tasks(&self, query: &TaskQuery, view: &Projection) -> Result<Vec<ListedTask>> {
        let owner = query.page.map(|page| view.scope.to_owner(page));
        let page = match owner {
            Some(None) => return Ok(Vec::new()),
            Some(Some(owner)) => Some(owner),
            None => None,
        };
        let query = TaskQuery {
            page: page.as_deref(),
            ..*query
        };
        let mut seen = Vec::new();
        for mut listed in self.tasks(&query)? {
            let Some(guest) = view.scope.to_guest(&listed.path) else {
                continue;
            };
            listed.rev_hash = self.guest_rev(&VaultPath::parse(&listed.path)?, view)?;
            listed.path = guest;
            listed.title = view.project(&listed.title);
            listed.task.text = view.project(&listed.task.text);
            seen.push(listed);
        }
        Ok(seen)
    }

    // Applies `edit` to the projected text of note `owner` read at projected rev `expected`,
    // under the note's write policy, and stores it mapped back. Returns the new projected rev
    // and any review comment ids. Errors name the note by its guest path.
    pub fn guest_edit(
        &mut self,
        owner: &VaultPath,
        edit: &ProjectedEdit,
        expected: &RevHash,
        view: &Projection,
        actor: &Actor,
    ) -> Result<(RevHash, Vec<String>)> {
        let shown = view
            .scope
            .to_guest(owner.as_str())
            .unwrap_or_else(|| owner.as_str().to_owned());
        let op = match edit {
            ProjectedEdit::PatchSection {
                mode: SectionMode::Replace,
                ..
            } => AgentOp::PatchReplace,
            ProjectedEdit::PatchSection {
                heading,
                mode: SectionMode::Append,
                ..
            } => AgentOp::PatchAppend { heading },
            ProjectedEdit::Review { .. } => AgentOp::Review,
            ProjectedEdit::SetTaskDone { .. } | ProjectedEdit::MoveEvent { .. } => {
                AgentOp::PatchReplace
            }
        };
        let (text, rev) = self
            .read_text(owner)
            .map_err(|error| error.naming(&shown))?;
        authorize(actor, op, owner, WritePolicy::of_note(owner, &text))
            .map_err(|error| error.naming(&shown))?;
        let seen = view.project(&text);
        let current = RevHash::of(seen.as_bytes());
        if &current != expected {
            return Err(VaultError::StaleRev {
                path: shown,
                current,
            });
        }
        // A review joins the comments there are, wherever their block sits.
        let (text, seen) = match edit {
            ProjectedEdit::Review { .. } => {
                let text = review::block_last(&text).into_owned();
                let seen = view.project(&text);
                (text, seen)
            }
            _ => (text, seen),
        };
        let (edited, ids) = match edit {
            ProjectedEdit::PatchSection {
                heading,
                content,
                mode,
            } => {
                let patched =
                    section::patch_section(&seen, heading, content, *mode).ok_or_else(|| {
                        VaultError::NotFound(format!("the heading “{heading}” in {shown}"))
                    })?;
                (patched, Vec::new())
            }
            ProjectedEdit::Review { mode, annotations } => {
                review::add_review(&shown, &seen, *mode, annotations)?
            }
            ProjectedEdit::SetTaskDone { line, done } => {
                let ticked = set_task_done(&seen, *line, *done).ok_or_else(|| {
                    VaultError::NotFound(format!("a task on line {line} of {shown}"))
                })?;
                (ticked, Vec::new())
            }
            ProjectedEdit::MoveEvent { date } => {
                let guest = VaultPath::parse(&shown)?;
                (moved_event(&guest, &seen, date)?, Vec::new())
            }
        };
        let change = Change::Write {
            path: owner.clone(),
            bytes: view.unproject(&edited, &[&text]).into_bytes(),
            expected: Some(rev),
            op: Some(op),
        };
        match self.commit(vec![change], actor) {
            Err(VaultError::StaleRev { .. }) => Err(VaultError::StaleRev {
                path: shown,
                current: self.guest_rev(owner, view)?,
            }),
            Err(error) => Err(error.naming(&shown)),
            Ok(_) => Ok((self.guest_rev(owner, view)?, ids)),
        }
    }
}

// The first line of projected text `seen` matching every term of `query`, as the index
// matches them, when the text or guest path `guest` holds them all; `None` when it doesn't.
// The line is empty when only the path matches.
fn matched_snippet(seen: &str, guest: &str, query: &str) -> Option<String> {
    let query = query.trim();
    if query.chars().any(is_cjk) {
        let found = seen.contains(query) || guest.contains(query);
        let line = seen.lines().find(|line| line.contains(query));
        return found.then(|| line.map(snippet_of).unwrap_or_default());
    }
    let terms: Vec<Vec<String>> = query.split_whitespace().map(tokens).collect();
    let last = terms.len().checked_sub(1)?;
    let mut words = tokens(guest);
    words.extend(tokens(seen));
    let matches = |words: &[String]| {
        terms
            .iter()
            .enumerate()
            .all(|(index, term)| term.is_empty() || has_phrase(words, term, index == last))
    };
    if !matches(&words) {
        return None;
    }
    let line = seen
        .lines()
        .find(|line| {
            terms
                .iter()
                .any(|term| !term.is_empty() && has_phrase(&tokens(line), term, false))
        })
        .map(snippet_of)
        .unwrap_or_default();
    Some(line)
}

// Lower-cased runs of letters and digits, as the index splits words.
fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

// Whether `phrase` appears in `words` in order; its last word as a prefix when `prefix`.
fn has_phrase(words: &[String], phrase: &[String], prefix: bool) -> bool {
    let size = phrase.len();
    words.windows(size).any(|window| {
        window
            .iter()
            .zip(phrase)
            .enumerate()
            .all(|(index, (word, part))| match prefix && index == size - 1 {
                true => word.starts_with(part.as_str()),
                false => word == part,
            })
    })
}

fn snippet_of(line: &str) -> String {
    line.trim().chars().take(SNIPPET_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::notes::actor::ActorKind;
    use crate::notes::projection::ShareScope;

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index-cache");
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        (dir, vault)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        let current = vault.read(&path).ok().map(|(_, rev)| rev);
        let human = Actor::new("me", ActorKind::Human);
        vault
            .save(&path, text.as_bytes(), current.as_ref(), &human)
            .unwrap();
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&VaultPath::parse(path).unwrap()).unwrap().0).unwrap()
    }

    fn owner(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    const ACME: &str = "---\nwrite_policy: hybrid\n---\n# Acme\n\nPay: [[work/hr/salary|see pay]]\n\n## Plan\n\nShip it.\n";

    fn vault_with_acme() -> (tempfile::TempDir, Vault) {
        let (dir, mut vault) = setup();
        put(&mut vault, "work/acme.md", ACME);
        put(
            &mut vault,
            "work/acme/notes.md",
            "# Notes\n\nBack to [[work/acme]].\n",
        );
        put(
            &mut vault,
            "work/hr/salary.md",
            "# Salary\n\nSee [[work/acme]].\n",
        );
        put(&mut vault, "work/acme2.md", "# Acme Two\n\nSalary talk.\n");
        (dir, vault)
    }

    #[test]
    fn search_matches_only_text_the_guest_is_sent() {
        let (_dir, vault) = vault_with_acme();
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        let filter = SearchFilter::default();
        let found = |query: &str| -> Vec<String> {
            vault
                .guest_search(query, &filter, 10, &view)
                .unwrap()
                .into_iter()
                .map(|hit| hit.path)
                .collect()
        };
        // The hidden target and alias, and pages outside the root, are never hits.
        assert!(found("salary").is_empty());
        assert!(found("pay").contains(&"acme.md".to_owned()));
        assert!(found("see pay").is_empty());
        assert_eq!(found("ship"), ["acme.md"]);
        assert_eq!(found("back"), ["acme/notes.md"]);
        let hit = &vault.guest_search("ship", &filter, 10, &view).unwrap()[0];
        assert_eq!(hit.snippet, "Ship it.");
        assert_eq!(hit.rev_hash, RevHash::of(view.project(ACME).as_bytes()));
    }

    #[test]
    fn an_outline_lists_only_visible_referrers_with_projected_lines() {
        let (_dir, vault) = vault_with_acme();
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        let outline = vault.guest_outline(&owner("work/acme.md"), &view).unwrap();
        let referrers: Vec<&str> = outline.backlinks.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(referrers, ["acme/notes.md"]);
        assert_eq!(outline.backlinks[0].snippet, "Back to [[acme]].");
        let read = vault
            .guest_read_lines(&owner("work/acme.md"), Some(6), Some(6), &view)
            .unwrap();
        assert!(read.text.starts_with("Pay: [[?") && !read.text.contains("salary"));
        assert_eq!(read.rev_hash, outline.rev_hash);
    }

    #[test]
    fn an_edit_on_projected_text_keeps_hidden_links_and_checks_the_projected_rev() {
        let (_dir, mut vault) = vault_with_acme();
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        let agent = Actor::new("bob", ActorKind::Agent);
        let acme = owner("work/acme.md");
        let patch = ProjectedEdit::PatchSection {
            heading: "Plan",
            content: "Ship it soon, see [[acme/notes]].",
            mode: SectionMode::Replace,
        };
        // The owner's rev is not the guest's.
        let raw = vault.read(&acme).unwrap().1;
        let stale = vault.guest_edit(&acme, &patch, &raw, &view, &agent);
        assert!(matches!(stale, Err(VaultError::StaleRev { ref path, .. }) if path == "acme.md"));
        let rev = vault.guest_rev(&acme, &view).unwrap();
        let (after, _) = vault
            .guest_edit(&acme, &patch, &rev, &view, &agent)
            .unwrap();
        let stored = text(&vault, "work/acme.md");
        assert!(stored.contains("[[work/hr/salary|see pay]]"), "{stored}");
        assert!(stored.contains("see [[work/acme/notes]]."), "{stored}");
        assert_eq!(after, vault.guest_rev(&acme, &view).unwrap());
        // A review quote can't match hidden link text.
        let review = ProjectedEdit::Review {
            mode: ReviewMode::CommentOnly,
            annotations: &[Annotation {
                quote: "salary".to_owned(),
                comment: "?".to_owned(),
                suggestion: None,
            }],
        };
        let hidden = vault.guest_edit(&acme, &review, &after, &view, &agent);
        assert!(matches!(
            hidden,
            Err(VaultError::AmbiguousQuote { matches: 0, ref path, .. }) if path == "acme.md"
        ));
    }

    #[test]
    fn a_guests_review_joins_comments_that_have_text_below_them() {
        let (_dir, mut vault) = vault_with_acme();
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        // The comment's link comes last once the block moves, so the aliases must not swap.
        let (commented, _) = review::start_thread(
            "work/acme.md",
            ACME,
            "",
            "me",
            "See [[work/hr/salary|the comment's]]",
        )
        .unwrap();
        let below = format!("{commented}\nAlso [[work/hr/salary|the note's]].\n");
        put(&mut vault, "work/acme.md", &below);
        let acme = owner("work/acme.md");
        let rev = vault.guest_rev(&acme, &view).unwrap();
        let edit = ProjectedEdit::Review {
            mode: ReviewMode::CommentOnly,
            annotations: &[Annotation {
                quote: "Ship".to_owned(),
                comment: "When?".to_owned(),
                suggestion: None,
            }],
        };
        let agent = Actor::new("bob", ActorKind::Agent);
        let (after, ids) = vault.guest_edit(&acme, &edit, &rev, &view, &agent).unwrap();
        assert_eq!(ids, ["c2"]);
        assert_eq!(after, vault.guest_rev(&acme, &view).unwrap());
        let now = text(&vault, "work/acme.md");
        let envelope = crate::notes::envelope::Envelope::split(&now);
        let block = envelope.review.unwrap();
        assert_eq!(review::review_threads(block).len(), 2);
        assert!(block.contains("|the comment's]]"), "{now}");
        assert!(envelope.body.contains("|the note's]]"), "{now}");
        assert!(!envelope.body.contains("## Agent Review"), "{now}");
    }
}
