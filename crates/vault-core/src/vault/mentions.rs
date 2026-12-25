// Unlinked mentions of a page (docs/03 §4, Mentioned In): found through the full-text
// index, checked against each page's indexed text, then read from its file, so a mention
// always names the file as it is and the hash to change it with.
use std::time::{Duration, Instant};

use super::{Vault, slug_of};
use crate::error::{Result, VaultError};
use crate::index::index_db::LinkingNote;
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::linking::{
    Effort, has_linkable_mention, link_mentions, linkable_mentions, may_have_linkable_mention,
};
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;
use crate::notes::review::block_last;
use crate::store::hash::RevHash;
use crate::store::writer::Change;

// Pages the index is asked for at once while filling a list, and while counting.
const CANDIDATE_BATCH: usize = 64;
const COUNT_BATCH: usize = 500;
// Bytes of text the editor's reader may try mentions in, and how long, for one list or count:
// the vault waits meanwhile. Past that a list still names each mention that may be a link.
const LIST_EFFORT: (usize, Duration) = (16_000, Duration::from_millis(500));
// Bytes of pages one round of Link all reads at least, if there are, and how long it looks for
// them: the vault waits for that alone, not while the mentions are tried.
const ROUND_BYTES: usize = 1_000_000;
const ROUND_READ: Duration = Duration::from_millis(300);
// How long the mentions of one round, and the one of a Link it, may be tried.
const ROUND_EFFORT: Duration = Duration::from_secs(5);
const LINK_EFFORT: Duration = Duration::from_secs(10);
// Mentions a listed page shows; `more` counts the rest.
pub const MENTIONS_PER_PAGE: usize = 3;
// Pages Link all counts, and changes in one go.
pub const LINK_ALL_LIMIT: usize = 500;

// A mention in a page: `line` 1-based in its file, `start` the byte offset of the name in
// its body (what Link it names), and its sentence around the name as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub line: usize,
    pub start: usize,
    pub before: String,
    pub name: String,
    pub after: String,
}

// A page naming another without linking it, with its first mentions and how many more; when
// `unsure`, some may turn out to be none that can be a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentioningPage {
    pub path: String,
    pub title: String,
    pub rev_hash: RevHash,
    pub mentions: Vec<Mention>,
    pub more: usize,
    pub unsure: bool,
}

// One list of mentioning pages; `next` continues it, None at its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mentions {
    pub pages: Vec<MentioningPage>,
    pub next: Option<usize>,
}

// A page Link it or Link all changed: its hash before and after, for Undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedPage {
    pub path: VaultPath,
    pub before: RevHash,
    pub after: RevHash,
}

// A page read to have mentions in it made links, and which of the index's candidates it is.
struct PageText {
    path: VaultPath,
    rev: RevHash,
    text: String,
    candidate: usize,
}

// Where Link all goes on: at which candidate for `target`, and how far from the end of its body,
// which a link before that doesn't change.
#[derive(Clone)]
pub(super) struct LinkAllPlace {
    target: VaultPath,
    candidate: usize,
    from_end: usize,
}

enum Wanted {
    // The mention that starts there.
    One(usize),
    // Every one from a place on, up to the candidate the next round starts at, None at the end.
    All(LinkAllPlace, Option<usize>),
}

// Mentions to make links, with their pages read. `link` does the work apart from the vault, as
// one long page can take seconds; `Vault::save_links` writes what it made.
pub struct MentionWork {
    name: String,
    slug: String,
    pages: Vec<PageText>,
    wanted: Wanted,
}

pub struct MadeLinks {
    changes: Vec<Change<'static>>,
    // Where Link all goes on, None for Link it.
    next: Option<Option<LinkAllPlace>>,
    passed_over: bool,
}

// What `save_links` changed. Link all `goes_on` with another round, and may have `passed_over`
// mentions that take too long to try.
pub struct SavedLinks {
    pub pages: Vec<LinkedPage>,
    pub goes_on: bool,
    pub passed_over: bool,
}

impl MentionWork {
    pub fn link(self) -> MadeLinks {
        let time = match self.wanted {
            Wanted::One(_) => LINK_EFFORT,
            Wanted::All(..) => ROUND_EFFORT,
        };
        self.link_within(time)
    }

    fn link_within(mut self, time: Duration) -> MadeLinks {
        let mut effort = Effort::new(usize::MAX, time);
        let pages = std::mem::take(&mut self.pages);
        match &self.wanted {
            Wanted::One(start) => self.link_one(pages, *start, &mut effort),
            Wanted::All(place, next) => self.link_all(pages, place, *next, &mut effort),
        }
    }

    fn link_one(&self, pages: Vec<PageText>, wanted: usize, effort: &mut Effort) -> MadeLinks {
        let (mut changes, mut passed_over) = (Vec::new(), false);
        for page in pages {
            let (change, untried) = self.linked(page, |start, _| start == wanted, effort);
            changes.extend(change);
            passed_over |= untried.is_some();
        }
        MadeLinks {
            changes,
            next: None,
            passed_over,
        }
    }

    fn link_all(
        &self,
        pages: Vec<PageText>,
        place: &LinkAllPlace,
        next_candidate: Option<usize>,
        effort: &mut Effort,
    ) -> MadeLinks {
        let go_on = |candidate, from_end| LinkAllPlace {
            target: place.target.clone(),
            candidate,
            from_end,
        };
        let (mut changes, mut passed_over) = (Vec::new(), false);
        let mut next = next_candidate.map(|candidate| go_on(candidate, usize::MAX));
        for (index, page) in pages.into_iter().enumerate() {
            let candidate = page.candidate;
            let from_end = match candidate == place.candidate {
                true => place.from_end,
                false => usize::MAX,
            };
            let is_left = |start, len| len - start <= from_end;
            let (change, untried) = self.linked(page, is_left, effort);
            let has_links = change.is_some();
            changes.extend(change);
            let Some(untried) = untried else {
                continue;
            };
            // One that takes more than a round alone would be tried forever.
            let goes_on = index > 0 || has_links || untried < from_end;
            passed_over = !goes_on;
            next = Some(match goes_on {
                true => go_on(candidate, untried),
                false => go_on(candidate + 1, usize::MAX),
            });
            break;
        }
        MadeLinks {
            changes,
            next: Some(next),
            passed_over,
        }
    }

    // `page` with each mention a link that `is_wanted` by its start and the length of the body,
    // None when none can be, and how far from the body's end the first is that wasn't tried.
    fn linked(
        &self,
        page: PageText,
        is_wanted: impl Fn(usize, usize) -> bool,
        effort: &mut Effort,
    ) -> (Option<Change<'static>>, Option<usize>) {
        let text = block_last(&page.text);
        let envelope = Envelope::split(&text);
        let len = envelope.body.len();
        let is_wanted = |start| is_wanted(start, len);
        let linked = link_mentions(envelope.body, &self.name, &self.slug, is_wanted, effort);
        let change = linked.body.map(|body| Change::Write {
            path: page.path,
            bytes: Envelope {
                body: &body,
                ..envelope
            }
            .assemble()
            .into_bytes(),
            expected: Some(page.rev),
            op: Some(AgentOp::PatchReplace),
        });
        (change, linked.untried.map(|at| len - at))
    }
}

impl Vault {
    // Pages whose text names the page at `path` by its title where it could be a link, by title:
    // at most `limit`, starting from `from` (0, or a list's `next`). Templates and the page
    // itself are left out. A `limit` of 0 asks for nothing and gets an empty list.
    pub fn unlinked_mentions(
        &self,
        path: &VaultPath,
        from: usize,
        limit: usize,
    ) -> Result<Mentions> {
        let name = self.page_name(path)?;
        if limit == 0 {
            return Ok(Mentions {
                pages: Vec::new(),
                next: None,
            });
        }
        let slug = slug_of(path);
        let mut effort = Effort::new(LIST_EFFORT.0, LIST_EFFORT.1);
        let (mut pages, mut next) = (Vec::new(), None);
        self.each_candidate(path, &name, from, CANDIDATE_BATCH, |note, candidate| {
            if may_have_linkable_mention(&note.body, &name) {
                pages.extend(self.mentioning_page(note, &name, slug, &mut effort)?);
            }
            if pages.len() == limit {
                next = Some(candidate + 1);
            }
            Ok(next.is_none())
        })?;
        Ok(Mentions { pages, next })
    }

    // How many pages Link all would change, from the index alone, at most LINK_ALL_LIMIT. Those
    // that may have a mention that can be a link count too.
    pub fn mentioning_page_count(&self, path: &VaultPath) -> Result<usize> {
        let (name, slug) = (self.page_name(path)?, slug_of(path));
        let mut effort = Effort::new(LIST_EFFORT.0, LIST_EFFORT.1);
        let mut count = 0;
        self.each_candidate(path, &name, 0, COUNT_BATCH, |note, _| {
            count += usize::from(has_linkable_mention(&note.body, &name, slug, &mut effort));
            Ok(count < LINK_ALL_LIMIT)
        })?;
        Ok(count)
    }

    // Reads `page`, still at `expected`, to have the mention at `start` of its body made a link
    // to the page at `target`, keeping its text: STALE_REV if it changed since.
    pub fn mention_to_link(
        &self,
        page: &VaultPath,
        expected: &RevHash,
        start: usize,
        target: &VaultPath,
        actor: &Actor,
    ) -> Result<MentionWork> {
        Ok(MentionWork {
            name: self.page_name(target)?,
            slug: slug_of(target).to_owned(),
            pages: vec![PageText {
                path: page.clone(),
                rev: expected.clone(),
                text: self.read_for_edit(page, AgentOp::PatchReplace, expected, actor)?,
                candidate: 0,
            }],
            wanted: Wanted::One(start),
        })
    }

    // Reads up to `limit` pages for the next round of Link all, which makes every unlinked
    // mention of the page at `target` a link to it. It goes on where the last round for that
    // page stopped, so what can be no link doesn't take each round's time again.
    pub fn mentions_to_link(&self, target: &VaultPath, limit: usize) -> Result<MentionWork> {
        let name = self.page_name(target)?;
        let place = self.link_all_place.clone();
        let place = place
            .filter(|place| place.target == *target)
            .unwrap_or(LinkAllPlace {
                target: target.clone(),
                candidate: 0,
                from_end: usize::MAX,
            });
        let started = Instant::now();
        let (mut pages, mut bytes, mut next) = (Vec::new(), 0, None);
        self.each_candidate(
            target,
            &name,
            place.candidate,
            CANDIDATE_BATCH,
            |note, candidate| {
                let is_long = bytes >= ROUND_BYTES || started.elapsed() > ROUND_READ;
                if pages.len() == limit || is_long && candidate > place.candidate {
                    next = Some(candidate);
                    return Ok(false);
                }
                if may_have_linkable_mention(&note.body, &name) {
                    let path = VaultPath::parse(&note.path)?;
                    match self.read_text(&path) {
                        Err(VaultError::NotFound(_)) => {}
                        read => {
                            let (text, rev) = read?;
                            bytes += text.len();
                            pages.push(PageText {
                                path,
                                rev,
                                text,
                                candidate,
                            });
                        }
                    }
                }
                Ok(true)
            },
        )?;
        Ok(MentionWork {
            name,
            slug: slug_of(target).to_owned(),
            pages,
            wanted: Wanted::All(place, next),
        })
    }

    // Writes `links` in one commit: STALE_REV if a page changed since it was read, and for a
    // Link it NOT_FOUND if no mention that can be a link starts there, or that it takes too long
    // to know. Mentions Link all left stay listed or text.
    pub fn save_links(&mut self, links: MadeLinks, actor: &Actor) -> Result<SavedLinks> {
        let MadeLinks {
            changes,
            next,
            passed_over,
        } = links;
        if next.is_none() && changes.is_empty() {
            return Err(match passed_over {
                true => VaultError::MentionTooSlow,
                false => VaultError::NotFound("a mention that can be a link".to_owned()),
            });
        }
        let before: Vec<_> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Write { path, expected, .. } => Some((path.clone(), expected.clone()?)),
                _ => None,
            })
            .collect();
        let after = match changes.is_empty() {
            true => Vec::new(),
            false => self.commit(changes, actor)?,
        };
        self.link_all_place = next.flatten();
        let pages = before.into_iter().zip(after);
        Ok(SavedLinks {
            pages: pages
                .filter_map(|((path, before), after)| {
                    Some(LinkedPage {
                        path,
                        before,
                        after: after?,
                    })
                })
                .collect(),
            goes_on: self.link_all_place.is_some(),
            passed_over,
        })
    }

    // The title mentions of the page at `path` name.
    fn page_name(&self, path: &VaultPath) -> Result<String> {
        self.indexer
            .note_listing(path.as_str())?
            .map(|note| note.title)
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // Calls `each` with every page whose indexed text may name the page at `path` by `name`, by
    // title, and which one it is, from `first` on, until it returns false. They are read `batch`
    // at a time.
    fn each_candidate(
        &self,
        path: &VaultPath,
        name: &str,
        first: usize,
        batch: usize,
        mut each: impl FnMut(LinkingNote, usize) -> Result<bool>,
    ) -> Result<()> {
        let mut offset = first;
        loop {
            let notes = self
                .indexer
                .mention_candidates(name, path.as_str(), offset, batch)?;
            let fetched = notes.len();
            for (index, (note, _)) in notes.into_iter().enumerate() {
                if !each(note, offset + index)? {
                    return Ok(());
                }
            }
            if fetched < batch {
                return Ok(());
            }
            offset += fetched;
        }
    }

    // The page of `note` as a mention list shows it, read from its file; None once it no
    // longer mentions `name` or is gone.
    fn mentioning_page(
        &self,
        note: LinkingNote,
        name: &str,
        slug: &str,
        effort: &mut Effort,
    ) -> Result<Option<MentioningPage>> {
        let page = VaultPath::parse(&note.path)?;
        let (text, rev_hash) = match self.read_text(&page) {
            Err(VaultError::NotFound(_)) => return Ok(None),
            result => result?,
        };
        let text = block_last(&text);
        let envelope = Envelope::split(&text);
        let found = linkable_mentions(envelope.body, name, slug, effort);
        let unsure = !found.untried.is_empty();
        let found = found.all();
        if found.is_empty() {
            return Ok(None);
        }
        let more = found.len().saturating_sub(MENTIONS_PER_PAGE);
        let mentions = found
            .into_iter()
            .take(MENTIONS_PER_PAGE)
            .map(|mention| {
                let sentence = mention.sentence(envelope.body);
                Mention {
                    line: envelope.body_line() + sentence.line - 1,
                    start: mention.start,
                    before: sentence.before,
                    name: sentence.name,
                    after: sentence.after,
                }
            })
            .collect();
        Ok(Some(MentioningPage {
            path: note.path,
            title: note.title,
            rev_hash,
            mentions,
            more,
            unsure,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::error::ErrorCode;
    use crate::notes::actor::ActorKind;

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join("index-cache");
        let vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        (dir, vault)
    }

    // As the app links one mention.
    fn link_one(
        vault: &mut Vault,
        page: &str,
        rev: &RevHash,
        start: usize,
        target: &VaultPath,
    ) -> Result<LinkedPage> {
        let work = vault.mention_to_link(&note(page), rev, start, target, &human())?;
        Ok(vault.save_links(work.link(), &human())?.pages.remove(0))
    }

    fn link_round(vault: &mut Vault, target: &VaultPath) -> SavedLinks {
        let work = vault.mentions_to_link(target, LINK_ALL_LIMIT).unwrap();
        vault.save_links(work.link(), &human()).unwrap()
    }

    fn link_all(vault: &mut Vault, target: &VaultPath) -> Vec<LinkedPage> {
        let mut pages = Vec::new();
        loop {
            let round = link_round(vault, target);
            pages.extend(round.pages);
            if !round.goes_on {
                return pages;
            }
        }
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn put(vault: &mut Vault, path: &str, title: &str, body: &str) -> RevHash {
        let text = format!("---\ntitle: {title}\n---\n{body}");
        vault
            .save(&note(path), text.as_bytes(), None, &human())
            .unwrap()
    }

    fn body(vault: &Vault, path: &str) -> String {
        let text = String::from_utf8(vault.read(&note(path)).unwrap().0).unwrap();
        Envelope::split(&text).body.to_owned()
    }

    // A vault with the page "Sync design", mentioned plainly by b and c (twice), linked
    // only by d, named in code by e, and naming itself.
    fn mentioned() -> (tempfile::TempDir, Vault) {
        let (dir, mut vault) = setup();
        put(
            &mut vault,
            "projects/sync.md",
            "Sync design",
            "Our sync design here.\n",
        );
        put(&mut vault, "b.md", "Beta", "Read the sync design first.\n");
        put(
            &mut vault,
            "c.md",
            "Alpha",
            "Intro\n\nSync Design, then sync design.\n",
        );
        put(
            &mut vault,
            "d.md",
            "Delta",
            "See [[projects/sync|sync design]].\n",
        );
        put(
            &mut vault,
            "e.md",
            "Echo",
            "`sync design` and syncing designs.\n",
        );
        (dir, vault)
    }

    #[test]
    fn mentions_list_pages_by_title_with_sentences_and_file_lines() {
        let (_dir, vault) = mentioned();
        let found = vault
            .unlinked_mentions(&note("projects/sync.md"), 0, 10)
            .unwrap();
        let pages: Vec<(&str, usize)> = found
            .pages
            .iter()
            .map(|page| (page.path.as_str(), page.mentions.len()))
            .collect();
        assert_eq!(pages, vec![("c.md", 2), ("b.md", 1)]);
        assert_eq!(found.next, None);
        let first = &found.pages[0].mentions[0];
        // Three frontmatter lines, then the body's third line.
        assert_eq!(first.line, 6);
        assert_eq!(
            (
                first.before.as_str(),
                first.name.as_str(),
                first.after.as_str()
            ),
            ("", "Sync Design", ", then sync design."),
        );
    }

    #[test]
    fn mentions_come_a_list_at_a_time() {
        let (_dir, vault) = mentioned();
        let target = note("projects/sync.md");
        let first = vault.unlinked_mentions(&target, 0, 1).unwrap();
        assert_eq!(first.pages[0].path, "c.md");
        let second = vault
            .unlinked_mentions(&target, first.next.unwrap(), 1)
            .unwrap();
        assert_eq!(second.pages[0].path, "b.md");
        let rest = vault
            .unlinked_mentions(&target, second.next.unwrap(), 1)
            .unwrap();
        assert!(rest.pages.is_empty());
        assert_eq!(rest.next, None);
    }

    #[test]
    fn a_page_with_more_mentions_than_shown_counts_the_rest() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "ada.md", "Ada", "");
        put(&mut vault, "x.md", "X", "Ada. Ada. Ada. Ada. Ada.\n");
        let found = vault.unlinked_mentions(&note("ada.md"), 0, 10).unwrap();
        assert_eq!((found.pages[0].mentions.len(), found.pages[0].more), (3, 2));
    }

    #[test]
    fn link_it_links_one_mention_keeping_its_text() {
        let (_dir, mut vault) = mentioned();
        let target = note("projects/sync.md");
        let page = vault
            .unlinked_mentions(&target, 0, 10)
            .unwrap()
            .pages
            .remove(0);
        let second = &page.mentions[1];
        let linked = link_one(&mut vault, "c.md", &page.rev_hash, second.start, &target).unwrap();
        assert_eq!(linked.before, page.rev_hash);
        assert_eq!(
            body(&vault, "c.md"),
            "Intro\n\nSync Design, then [[projects/sync|sync design]].\n"
        );
        // Linked from now lists it, and Mentioned in still lists its other mention.
        assert!(
            vault
                .backlinks(&target)
                .unwrap()
                .contains(&"c.md".to_owned())
        );
        let again = vault.unlinked_mentions(&target, 0, 10).unwrap();
        assert_eq!(again.pages[0].mentions.len(), 1);
    }

    #[test]
    fn link_it_refuses_a_changed_page_or_a_place_with_no_mention() {
        let (_dir, mut vault) = mentioned();
        let target = note("projects/sync.md");
        let page = vault
            .unlinked_mentions(&target, 0, 10)
            .unwrap()
            .pages
            .remove(0);
        let start = page.mentions[0].start;
        let stale = link_one(&mut vault, "c.md", &RevHash::of(b"old"), start, &target);
        assert_eq!(stale.unwrap_err().code(), ErrorCode::StaleRev);
        let nowhere = link_one(&mut vault, "c.md", &page.rev_hash, 0, &target);
        assert_eq!(nowhere.unwrap_err().code(), ErrorCode::NotFound);
        assert_eq!(
            body(&vault, "c.md"),
            "Intro\n\nSync Design, then sync design.\n"
        );
    }

    #[test]
    fn link_all_links_every_mention_in_one_commit_and_undo_restores_each_page() {
        let (_dir, mut vault) = mentioned();
        let target = note("projects/sync.md");
        assert_eq!(vault.mentioning_page_count(&target).unwrap(), 2);
        let linked = link_all(&mut vault, &target);
        let mut paths: Vec<&str> = linked.iter().map(|page| page.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, vec!["b.md", "c.md"]);
        assert_eq!(
            body(&vault, "b.md"),
            "Read the [[projects/sync|sync design]] first.\n"
        );
        assert_eq!(vault.mentioning_page_count(&target).unwrap(), 0);
        assert_eq!(
            body(&vault, "e.md"),
            "`sync design` and syncing designs.\n",
            "code and other words stay",
        );
        for page in &linked {
            vault
                .restore(&page.path, &page.before, Some(&page.after), &human())
                .unwrap();
        }
        assert_eq!(body(&vault, "b.md"), "Read the sync design first.\n");
    }

    // The page "Run", and pages p000.. in title order: those in `real` name it plainly,
    // the rest only link it, so the index finds them all but none is a mention.
    fn run_pages(count: usize, real: &[usize]) -> (tempfile::TempDir, Vault) {
        let (dir, mut vault) = setup();
        put(&mut vault, "run.md", "Run", "");
        for index in 0..count {
            let body = if real.contains(&index) {
                "Go for a run today.\n"
            } else {
                "See [[run|run]] and `run`.\n"
            };
            put(
                &mut vault,
                &format!("p{index:03}.md"),
                &format!("P{index:03}"),
                body,
            );
        }
        (dir, vault)
    }

    // Every page of the list, `limit` at a time, following `next` to its end.
    fn every_page(vault: &Vault, target: &str, limit: usize) -> Vec<String> {
        let mut paths = Vec::new();
        let mut from = Some(0);
        while let Some(start) = from {
            let found = vault
                .unlinked_mentions(&note(target), start, limit)
                .unwrap();
            assert!(found.pages.len() <= limit);
            paths.extend(found.pages.into_iter().map(|page| page.path));
            from = found.next;
        }
        paths
    }

    fn numbered(indexes: impl IntoIterator<Item = usize>) -> Vec<String> {
        indexes
            .into_iter()
            .map(|index| format!("p{index:03}.md"))
            .collect()
    }

    #[test]
    fn mentions_around_each_candidate_batch_boundary_are_each_listed_once_in_order() {
        for count in [63, 64, 65, 128, 129] {
            let all: Vec<usize> = (0..count).collect();
            let (_dir, vault) = run_pages(count, &all);
            let found = vault.unlinked_mentions(&note("run.md"), 0, 1000).unwrap();
            let paths: Vec<String> = found.pages.into_iter().map(|page| page.path).collect();
            assert_eq!(paths, numbered(0..count), "{count} candidates");
            assert_eq!(found.next, None, "{count} candidates");
            assert_eq!(
                every_page(&vault, "run.md", 10),
                numbered(0..count),
                "{count} candidates, 10 at a time",
            );
        }
    }

    #[test]
    fn mentions_past_a_batch_of_non_mentions_are_found() {
        // 63 and 64 end and start the second batch, 128 starts the third.
        let real = [63, 64, 128];
        let (_dir, vault) = run_pages(130, &real);
        let found = vault.unlinked_mentions(&note("run.md"), 0, 10).unwrap();
        let paths: Vec<String> = found.pages.into_iter().map(|page| page.path).collect();
        assert_eq!(paths, numbered(real));
        assert_eq!(found.next, None);
        let two = vault.unlinked_mentions(&note("run.md"), 0, 2).unwrap();
        let paths: Vec<&str> = two.pages.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, vec!["p063.md", "p064.md"]);
        assert_eq!(two.next, Some(65));
        let rest = vault.unlinked_mentions(&note("run.md"), 65, 2).unwrap();
        let paths: Vec<&str> = rest.pages.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, vec!["p128.md"]);
        assert_eq!(rest.next, None);
    }

    #[test]
    fn a_mention_only_in_the_second_batch_is_found() {
        let (_dir, vault) = run_pages(100, &[64]);
        // The index finds every page, so the mention is past one full batch.
        let candidates = vault
            .indexer
            .mention_candidates("Run", "run.md", 0, 1000)
            .unwrap();
        assert_eq!(candidates.len(), 100);
        let found = vault.unlinked_mentions(&note("run.md"), 0, 1).unwrap();
        let paths: Vec<&str> = found.pages.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, vec!["p064.md"]);
        assert_eq!(found.next, Some(65));
    }

    #[test]
    fn pages_sharing_a_title_across_batches_are_listed_once_by_path() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "Run", "");
        for index in 0..130 {
            put(
                &mut vault,
                &format!("p{index:03}.md"),
                "Same",
                "Go for a run today.\n",
            );
        }
        assert_eq!(every_page(&vault, "run.md", 7), numbered(0..130));
        assert_eq!(every_page(&vault, "run.md", 64), numbered(0..130));
    }

    // The least of three of how long listing, counting and the longest step of Link all hold a
    // vault of `count` pages of `part`, repeated to `bytes`.
    fn times(count: usize, bytes: usize, part: &str) -> [Duration; 3] {
        let target = note("run.md");
        let body = part.repeat(bytes / part.len());
        let mut least = [Duration::MAX; 3];
        for _ in 0..3 {
            let (_dir, mut vault) = setup();
            put(&mut vault, "run.md", "Run", "");
            for index in 0..count {
                put(&mut vault, &format!("p{index:03}.md"), "Page", &body);
            }
            let started = Instant::now();
            vault.unlinked_mentions(&target, 0, count).unwrap();
            let listed = started.elapsed();
            vault.mentioning_page_count(&target).unwrap();
            let counted = started.elapsed();
            let (mut held, mut goes_on) = (Duration::ZERO, true);
            while goes_on {
                let started = Instant::now();
                let work = vault.mentions_to_link(&target, LINK_ALL_LIMIT).unwrap();
                held = held.max(started.elapsed());
                let links = work.link();
                let started = Instant::now();
                goes_on = vault.save_links(links, &human()).unwrap().goes_on;
                held = held.max(started.elapsed());
            }
            let took = [listed, counted - listed, held];
            least = std::array::from_fn(|index| least[index].min(took[index]));
        }
        least
    }

    const PLAIN: &str = "Go for a run now or later, not today.\n\nThat is all of it.\n\n";
    const CRAFTED: &str = "\\run x\n\nrun `a`\n\n";
    const ORDINARY: &str = "The run uses `run.sh` and [the site](https://a.b/x). It costs $5 & more.\n\n\
        - one\n- two **bold** run item\n\n| a | b |\n| --- | --- |\n| run | x |\n\n";
    // Mentions only the editor's reader can judge.
    const UNSURE: &str = "\\run x <b>y</b> run.\n\n";

    #[test]
    fn mentions_among_other_signs_take_about_as_long_as_in_plain_text() {
        let plain = times(4, 40_000, PLAIN);
        for shape in [CRAFTED, ORDINARY] {
            let took = times(4, 40_000, shape);
            let is_near = plain
                .iter()
                .zip(took)
                .all(|(plain, took)| took < *plain * 12);
            assert!(is_near, "{plain:?} plain, {took:?} for {shape:?}");
        }
    }

    #[test]
    fn trying_mentions_takes_no_longer_on_eight_times_the_pages() {
        // Link all tries them apart from the vault, and holds it to write each page.
        let ([few @ .., _], [many @ .., _]) = (times(2, 4_000, UNSURE), times(16, 4_000, UNSURE));
        let is_bound = few.iter().zip(many).all(|(few, many)| many < *few * 5);
        assert!(is_bound, "{few:?} for 2 pages, {many:?} for 16");
    }

    // One line, as a guest may write it: a search for each mention in all of it took minutes.
    #[test]
    fn a_long_line_that_repeats_the_title_holds_the_vault_no_longer_than_many_lines() {
        const LONG: &str = "aaaa aaaa aaaa aaab";
        let shapes = [
            ("Run", "run ".repeat(100_000)),
            ("Run", "run http://".repeat(40_000)),
            ("Run", format!("{}|]] run", "[[".repeat(200_000))),
            ("Run", format!("run {}", "](a)".repeat(100_000))),
            ("Run", format!("run {}", "<a ".repeat(130_000))),
            (LONG, format!("{}aaab", "aaaa ".repeat(80_000))),
            ("Run", format!("{}run", "$$".repeat(200_000))),
        ];
        for (title, line) in shapes {
            let (_dir, mut vault) = setup();
            put(&mut vault, "run.md", title, "");
            let started = Instant::now();
            let rev = put(&mut vault, "p.md", "P", &format!("{line}\n"));
            let target = note("run.md");
            let found = vault.unlinked_mentions(&target, 0, 10).unwrap();
            assert_eq!(found.pages.len(), 1, "{:?}", &line[..20]);
            vault.mentioning_page_count(&target).unwrap();
            vault.search(title, 10).unwrap();
            vault.search("a", 10).unwrap();
            let start = found.pages[0].mentions[0].start;
            let page = note("p.md");
            vault
                .mention_to_link(&page, &rev, start, &target, &human())
                .unwrap();
            // Each took from 5 to 60 s, and all of them take far less than one now.
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "{:?}",
                &line[..20]
            );
        }
    }

    #[test]
    fn mentions_past_the_effort_of_a_list_are_told_unsure_and_link_all_reaches_them() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "Run", "");
        let body = format!("Go for a run.\n\n{}", UNSURE.repeat(2_000));
        put(&mut vault, "p.md", "P", &body);
        put(&mut vault, "q.md", "Q", "A run.\n");
        let target = note("run.md");
        let listed = vault.unlinked_mentions(&target, 0, 2).unwrap().pages;
        assert_eq!(listed[0].more, 2_001 - MENTIONS_PER_PAGE);
        assert_eq!((listed[0].unsure, listed[1].unsure), (true, false));
        link_all(&mut vault, &target);
        assert_eq!(vault.unlinked_mentions(&target, 0, 1).unwrap().pages, []);
        assert_eq!(body.matches("run.").count(), 2_001);
        assert_eq!(
            self::body(&vault, "p.md").matches("[[run]].").count(),
            2_001
        );
    }

    #[test]
    fn link_all_goes_on_past_mentions_there_was_no_time_for() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "Run", "");
        put(&mut vault, "a.md", "A", &UNSURE.repeat(3));
        put(&mut vault, "b.md", "B", "A run.\n");
        let target = note("run.md");
        let round = |vault: &mut Vault, time| {
            let work = vault.mentions_to_link(&target, LINK_ALL_LIMIT).unwrap();
            vault.save_links(work.link_within(time), &human()).unwrap()
        };
        // The first page is given up once no round gets anywhere in it.
        let given_up = (0..3).any(|_| {
            let round = round(&mut vault, Duration::ZERO);
            assert!(round.goes_on);
            round.passed_over
        });
        assert!(given_up);
        let last = round(&mut vault, ROUND_EFFORT);
        assert_eq!(last.pages[0].path, note("b.md"));
        assert!(!last.goes_on);
        // Another Link all starts over.
        assert_eq!(link_all(&mut vault, &target)[0].path, note("a.md"));
    }

    #[test]
    fn a_mention_that_takes_too_long_to_try_is_told_so() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "Run", "");
        let rev = put(&mut vault, "a.md", "A", UNSURE);
        let start = UNSURE.rfind("run").unwrap();
        let work = vault.mention_to_link(&note("a.md"), &rev, start, &note("run.md"), &human());
        let links = work.unwrap().link_within(Duration::ZERO);
        let refused = vault.save_links(links, &human());
        assert!(matches!(refused.err(), Some(VaultError::MentionTooSlow)));
    }

    #[test]
    fn a_limit_of_zero_lists_nothing() {
        let (_dir, vault) = mentioned();
        let found = vault
            .unlinked_mentions(&note("projects/sync.md"), 0, 0)
            .unwrap();
        assert_eq!(
            found,
            Mentions {
                pages: Vec::new(),
                next: None,
            }
        );
    }

    #[test]
    fn a_page_that_isnt_there_has_no_mentions() {
        let (_dir, vault) = setup();
        let missing = vault.unlinked_mentions(&note("nope.md"), 0, 10);
        assert_eq!(missing.unwrap_err().code(), ErrorCode::NotFound);
    }

    // As a guest may type it, to have the owner's link show as text.
    #[test]
    fn a_mention_that_can_be_no_link_is_neither_listed_nor_counted_nor_linked() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "hr/pay.md", "Salaries", "");
        put(&mut vault, "a.md", "A", "Pay: \\Salaries\n");
        put(&mut vault, "b.md", "B", "\\Salaries, then Salaries.\n");
        let target = note("hr/pay.md");
        let found = vault.unlinked_mentions(&target, 0, 10).unwrap();
        assert_eq!(found.pages.len(), 1);
        assert_eq!((found.pages[0].mentions.len(), found.pages[0].more), (1, 0));
        assert_eq!(vault.mentioning_page_count(&target).unwrap(), 1);
        let (_, rev) = vault.read(&note("a.md")).unwrap();
        let alone = link_one(&mut vault, "a.md", &rev, 6, &target);
        assert_eq!(alone.unwrap_err().code(), ErrorCode::NotFound);
        assert_eq!(link_all(&mut vault, &target).len(), 1);
        assert_eq!(body(&vault, "a.md"), "Pay: \\Salaries\n");
        assert_eq!(
            body(&vault, "b.md"),
            "\\Salaries, then [[hr/pay|Salaries]].\n"
        );
    }
}
