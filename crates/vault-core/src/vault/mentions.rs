// Unlinked mentions of a page (docs/03 §4, Mentioned In): found through the full-text
// index, checked against each page's indexed text, then read from its file, so a mention
// always names the file as it is and the hash to change it with.
use std::collections::HashSet;
use std::time::Duration;

use super::{Vault, slug_of};
use crate::error::{Result, VaultError};
use crate::index::index_db::LinkingNote;
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::linking::{
    Effort, has_linkable_mention, link_every_mention, link_mention, linkable_mentions,
    may_have_linkable_mention,
};
use crate::notes::mentions::{body_mentions, can_be_mentioned};
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;
use crate::notes::review::block_last;
use crate::store::hash::RevHash;
use crate::store::writer::Change;

// Pages the index is asked for at once while filling a list.
const CANDIDATE_BATCH: usize = 64;
// A title on more pages than this is an ordinary word or a broad topic, not a name.
const COMMON_NAME_PAGES: usize = 20;
// Bytes of text the editor's reader may try mentions in, and how long, for one list or count and
// for one Link all: the vault waits meanwhile. Past that a list still names each mention that
// may be a link, and Link all leaves it, so it stays listed. Link it has one to try, in a page
// of any size.
const LIST_EFFORT: (usize, Duration) = (16_000, Duration::from_millis(500));
const LINK_EFFORT: (usize, Duration) = (1_000_000, Duration::from_secs(2));
// Mentions a listed page shows; `more` counts the rest.
pub const MENTIONS_PER_PAGE: usize = 3;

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

// A page naming another without linking it, with its first mentions and how many more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentioningPage {
    pub path: String,
    pub title: String,
    pub rev_hash: RevHash,
    pub mentions: Vec<Mention>,
    pub more: usize,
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

impl Vault {
    // Pages whose text names the page at `path` by its title where it could be a link, by title:
    // at most `limit`, starting from `from` (0, or a list's `next`). `mentioning_notes` tells
    // which are left out. A `limit` of 0 asks for nothing and gets an empty list.
    pub fn unlinked_mentions(
        &self,
        path: &VaultPath,
        from: usize,
        limit: usize,
    ) -> Result<Mentions> {
        let (name, slug) = (self.page_name(path)?, slug_of(path));
        let mut list = Mentions {
            pages: Vec::new(),
            next: None,
        };
        if limit == 0 {
            return Ok(list);
        }
        let mut effort = Effort::new(LIST_EFFORT.0, LIST_EFFORT.1);
        let notes = self.mentioning_notes(path, &name)?;
        for (index, note) in notes.into_iter().enumerate().skip(from) {
            if list.pages.len() == limit {
                list.next = Some(index);
                break;
            }
            let page = self.mentioning_page(note, &name, slug, &mut effort)?;
            list.pages.extend(page);
        }
        Ok(list)
    }

    // How many pages Link all would change, from the index alone. Those that may have a mention
    // that can be a link count too.
    pub fn mentioning_page_count(&self, path: &VaultPath) -> Result<usize> {
        let (name, slug) = (self.page_name(path)?, slug_of(path));
        let mut effort = Effort::new(LIST_EFFORT.0, LIST_EFFORT.1);
        let notes = self.mentioning_notes(path, &name)?;
        Ok(notes
            .iter()
            .filter(|note| has_linkable_mention(&note.body, &name, slug, &mut effort))
            .count())
    }

    // Makes the mention at `start` of the body of `page`, still at `expected`, a link to the
    // page at `target`, keeping its text: STALE_REV if the page changed since, NOT_FOUND if
    // no unlinked mention of the target's title that can be a link starts there.
    pub fn link_mention(
        &mut self,
        page: &VaultPath,
        expected: &RevHash,
        start: usize,
        target: &VaultPath,
        actor: &Actor,
    ) -> Result<LinkedPage> {
        let name = self.page_name(target)?;
        let text = self.read_for_edit(page, AgentOp::PatchReplace, expected, actor)?;
        let text = block_last(&text);
        let envelope = Envelope::split(&text);
        let mut effort = Effort::new(usize::MAX, LINK_EFFORT.1);
        let body = link_mention(envelope.body, &name, start, slug_of(target), &mut effort)
            .ok_or_else(|| {
                VaultError::NotFound(format!("a mention of {name} in {}", page.as_str()))
            })?;
        let linked = Envelope {
            body: &body,
            ..envelope
        }
        .assemble();
        let after = self.save(page, linked.as_bytes(), Some(expected), actor)?;
        Ok(LinkedPage {
            path: page.clone(),
            before: expected.clone(),
            after,
        })
    }

    // Makes every listed mention of the page at `target` a link to it, in one commit; retried
    // from the start if a page changes meanwhile. One that can be no link, or was not tried,
    // stays text.
    pub fn link_all_mentions(
        &mut self,
        target: &VaultPath,
        actor: &Actor,
    ) -> Result<Vec<LinkedPage>> {
        let name = self.page_name(target)?;
        let slug = slug_of(target).to_owned();
        let mut last_error = None;
        for _ in 0..super::MAX_WRITE_ATTEMPTS {
            let mut changes = Vec::new();
            let mut before = Vec::new();
            let mut effort = Effort::new(LINK_EFFORT.0, LINK_EFFORT.1);
            let notes = self.mentioning_notes(target, &name)?;
            for (index, note) in notes.iter().enumerate() {
                let page = VaultPath::parse(&note.path)?;
                let (text, rev) = match self.read_text(&page) {
                    Err(VaultError::NotFound(_)) => continue,
                    result => result?,
                };
                let text = block_last(&text);
                let envelope = Envelope::split(&text);
                let linked = effort.for_one_of(notes.len() - index, |effort| {
                    link_every_mention(envelope.body, &name, &slug, effort)
                });
                let Some(body) = linked else {
                    continue;
                };
                let linked = Envelope {
                    body: &body,
                    ..envelope
                }
                .assemble();
                changes.push(Change::Write {
                    path: page.clone(),
                    bytes: linked.into_bytes(),
                    expected: Some(rev.clone()),
                    op: Some(AgentOp::PatchReplace),
                });
                before.push((page, rev));
            }
            if changes.is_empty() {
                return Ok(Vec::new());
            }
            match self.commit(changes, actor) {
                Err(error @ VaultError::StaleRev { .. }) => last_error = Some(error),
                result => {
                    let revs = result?;
                    return Ok(before
                        .into_iter()
                        .zip(revs)
                        .filter_map(|((path, before), after)| {
                            Some(LinkedPage {
                                path,
                                before,
                                after: after?,
                            })
                        })
                        .collect());
                }
            }
        }
        Err(last_error.unwrap_or_else(|| VaultError::NotFound(target.as_str().to_owned())))
    }

    // The title mentions of the page at `path` name.
    fn page_name(&self, path: &VaultPath) -> Result<String> {
        self.indexer
            .note_listing(path.as_str())?
            .map(|note| note.title)
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // The pages whose indexed text names the page at `path`, by title: what the list, its count
    // and Link all go by. Left out are templates, the page itself and pages already linking to
    // it. None for a title that can't be told from ordinary words:
    // - one `can_be_mentioned` refuses
    // - one another page has too
    // - one on more than COMMON_NAME_PAGES pages, as a name or not
    fn mentioning_notes(&self, path: &VaultPath, name: &str) -> Result<Vec<LinkingNote>> {
        if !can_be_mentioned(name) || self.indexer.shares_title(path.as_str(), name)? {
            return Ok(Vec::new());
        }
        let linking: HashSet<String> = self.indexer.backlinks(path)?.into_iter().collect();
        let mut notes = Vec::new();
        let (mut naming, mut offset) = (0, 0);
        loop {
            let batch =
                self.indexer
                    .mention_candidates(name, path.as_str(), offset, CANDIDATE_BATCH)?;
            let fetched = batch.len();
            for (note, _) in batch {
                if body_mentions(&note.body, name).is_empty() {
                    continue;
                }
                naming += 1;
                if naming > COMMON_NAME_PAGES {
                    return Ok(Vec::new());
                }
                if !linking.contains(&note.path) && may_have_linkable_mention(&note.body, name) {
                    notes.push(note);
                }
            }
            if fetched < CANDIDATE_BATCH {
                return Ok(notes);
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
        let found = linkable_mentions(envelope.body, name, slug, effort).all();
        if found.is_empty() {
            return Ok(None);
        }
        let more = found.len().saturating_sub(MENTIONS_PER_PAGE);
        let mentions = found
            .into_iter()
            .take(MENTIONS_PER_PAGE)
            .map(|mention| Mention {
                line: envelope.body_line() + mention.line - 1,
                start: mention.start,
                before: mention.before,
                name: mention.name,
                after: mention.after,
            })
            .collect();
        Ok(Some(MentioningPage {
            path: note.path,
            title: note.title,
            rev_hash,
            mentions,
            more,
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
        assert_eq!(second.next, None);
    }

    #[test]
    fn a_page_with_more_mentions_than_shown_counts_the_rest() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "ada.md", "ADA", "");
        put(&mut vault, "x.md", "X", "ADA. ADA. ADA. ADA. ADA.\n");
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
        let linked = vault
            .link_mention(
                &note("c.md"),
                &page.rev_hash,
                second.start,
                &target,
                &human(),
            )
            .unwrap();
        assert_eq!(linked.before, page.rev_hash);
        assert_eq!(
            body(&vault, "c.md"),
            "Intro\n\nSync Design, then [[projects/sync|sync design]].\n"
        );
        // Linked from now lists it, so Mentioned in no longer does, for all its other mention.
        assert!(
            vault
                .backlinks(&target)
                .unwrap()
                .contains(&"c.md".to_owned())
        );
        assert_eq!(every_page(&vault, "projects/sync.md", 10), vec!["b.md"]);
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
        let stale = vault.link_mention(
            &note("c.md"),
            &RevHash::of(b"old"),
            start,
            &target,
            &human(),
        );
        assert_eq!(stale.unwrap_err().code(), ErrorCode::StaleRev);
        let nowhere = vault.link_mention(&note("c.md"), &page.rev_hash, 0, &target, &human());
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
        let linked = vault.link_all_mentions(&target, &human()).unwrap();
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

    // The page "RUN", and pages p000.. in title order: those in `real` name it plainly,
    // the rest only link it, so the index finds them all but none is a mention.
    fn run_pages(count: usize, real: &[usize]) -> (tempfile::TempDir, Vault) {
        let (dir, mut vault) = setup();
        put(&mut vault, "run.md", "RUN", "");
        for index in 0..count {
            let body = if real.contains(&index) {
                "Go for a RUN today.\n"
            } else {
                "See [[run|RUN]] and `RUN`.\n"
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
            let mut real = vec![0, 1, 62, 63, 64, 127, 128];
            real.retain(|index| *index < count);
            let (_dir, vault) = run_pages(count, &real);
            let found = vault.unlinked_mentions(&note("run.md"), 0, 1000).unwrap();
            let paths: Vec<String> = found.pages.into_iter().map(|page| page.path).collect();
            assert_eq!(paths, numbered(real.clone()), "{count} candidates");
            assert_eq!(found.next, None, "{count} candidates");
            assert_eq!(
                every_page(&vault, "run.md", 2),
                numbered(real),
                "{count} candidates, 2 at a time",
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
        assert_eq!(two.next, Some(2));
        let rest = vault.unlinked_mentions(&note("run.md"), 2, 2).unwrap();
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
            .mention_candidates("RUN", "run.md", 0, 1000)
            .unwrap();
        assert_eq!(candidates.len(), 100);
        let found = vault.unlinked_mentions(&note("run.md"), 0, 1).unwrap();
        let paths: Vec<&str> = found.pages.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, vec!["p064.md"]);
        assert_eq!(found.next, None);
    }

    #[test]
    fn pages_sharing_a_title_across_batches_are_listed_once_by_path() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "RUN", "");
        let real: Vec<usize> = (0..130).step_by(7).collect();
        for index in 0..130 {
            let is_real = real.contains(&index);
            let body = if is_real { "A RUN today.\n" } else { "`RUN`\n" };
            put(&mut vault, &format!("p{index:03}.md"), "Same", body);
        }
        assert_eq!(every_page(&vault, "run.md", 7), numbered(real.clone()));
        assert_eq!(every_page(&vault, "run.md", 64), numbered(real));
    }

    // What the list, its count and Link all each say of the page at `target`.
    fn listed_counted_linked(vault: &mut Vault, target: &str) -> [usize; 3] {
        let listed = every_page(vault, target, 7).len();
        let counted = vault.mentioning_page_count(&note(target)).unwrap();
        let linked = vault.link_all_mentions(&note(target), &human()).unwrap();
        [listed, counted, linked.len()]
    }

    #[test]
    fn a_title_on_more_than_twenty_pages_has_no_list() {
        for (count, expected) in [(19, 19), (20, 20), (21, 0)] {
            let all: Vec<usize> = (0..count).collect();
            let (_dir, mut vault) = run_pages(count, &all);
            let found = listed_counted_linked(&mut vault, "run.md");
            assert_eq!(found, [expected; 3], "{count} pages");
        }
    }

    #[test]
    fn a_common_word_is_counted_where_it_is_no_name_but_an_acronym_only_in_capitals() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "table.md", "Table", "");
        put(&mut vault, "sit.md", "SIT", "");
        for index in 0..20 {
            let body = "Lay the table and sit.\n";
            put(&mut vault, &format!("p{index:03}.md"), "Page", body);
        }
        put(&mut vault, "q.md", "Q", "Read the Table of SIT.\n");
        assert_eq!(listed_counted_linked(&mut vault, "table.md"), [0; 3]);
        assert_eq!(listed_counted_linked(&mut vault, "sit.md"), [1; 3]);
    }

    #[test]
    fn a_title_another_page_has_too_has_no_list() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "a.md", "Été plan", "");
        put(&mut vault, "templates/b.md", "Été plan", "");
        put(&mut vault, "c.md", "C", "See the été plan.\n");
        assert_eq!(every_page(&vault, "a.md", 10), vec!["c.md"]);
        put(&mut vault, "b.md", "ÉTÉ Plan", "");
        assert_eq!(listed_counted_linked(&mut vault, "a.md"), [0; 3]);
        assert_eq!(listed_counted_linked(&mut vault, "b.md"), [0; 3]);
    }

    #[test]
    fn a_numbered_title_or_a_word_in_lower_case_has_no_list() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "one.md", "Topic 1", "");
        put(&mut vault, "log.md", "log", "");
        put(&mut vault, "c.md", "C", "Read Topic 1 and the log.\n");
        assert_eq!(listed_counted_linked(&mut vault, "one.md"), [0; 3]);
        assert_eq!(listed_counted_linked(&mut vault, "log.md"), [0; 3]);
    }

    #[test]
    fn a_page_that_links_and_mentions_is_left_out() {
        let (_dir, mut vault) = mentioned();
        let both = "The sync design, [[projects/sync]].\n";
        put(&mut vault, "f.md", "Foxtrot", both);
        let found = listed_counted_linked(&mut vault, "projects/sync.md");
        assert_eq!(found, [2; 3]);
        assert_eq!(body(&vault, "f.md"), both);
    }

    // The least time of three that listing, counting and linking all mentions take in a vault of
    // `count` pages of `part`, repeated to `bytes`.
    fn times(count: usize, bytes: usize, part: &str) -> [Duration; 3] {
        let target = note("run.md");
        let mut least = [Duration::MAX; 3];
        for _ in 0..3 {
            let (_dir, mut vault) = setup();
            put(&mut vault, "run.md", "RUN", "");
            for index in 0..count {
                let body = part.repeat(bytes / part.len());
                put(&mut vault, &format!("p{index:03}.md"), "Page", &body);
            }
            let started = Instant::now();
            vault.unlinked_mentions(&target, 0, count).unwrap();
            let listed = started.elapsed();
            vault.mentioning_page_count(&target).unwrap();
            let counted = started.elapsed();
            vault.link_all_mentions(&target, &human()).unwrap();
            let took = [listed, counted - listed, started.elapsed() - counted];
            least = std::array::from_fn(|index| least[index].min(took[index]));
        }
        least
    }

    const PLAIN: &str = "Go for a RUN now or later, not today.\n\nThat is all of it.\n\n";
    const CRAFTED: &str = "\\RUN x\n\nRUN `a`\n\n";
    const ORDINARY: &str = "The RUN uses `RUN.sh` and [the site](https://a.b/x). It costs $5 & more.\n\n\
        - one\n- two **bold** RUN item\n\n| a | b |\n| --- | --- |\n| RUN | x |\n\n";
    // Mentions only the editor's reader can judge.
    const UNSURE: &str = "\\RUN x <b>y</b> RUN.\n\n";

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
        let (few, many) = (times(2, 20_000, UNSURE), times(16, 20_000, UNSURE));
        let is_bound = few.iter().zip(many).all(|(few, many)| many < *few * 5);
        assert!(is_bound, "{few:?} for 2 pages, {many:?} for 16");
    }

    #[test]
    fn mentions_past_the_effort_stay_text_and_can_be_linked_one_by_one() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "run.md", "RUN", "");
        let text = format!("Go for a RUN.\n\n{}", UNSURE.repeat(8_000));
        put(&mut vault, "p.md", "P", &text);
        let (target, page) = (note("run.md"), note("p.md"));
        let found = vault.unlinked_mentions(&target, 0, 1).unwrap();
        assert_eq!(found.pages[0].more, 8_001 - MENTIONS_PER_PAGE);
        vault.link_all_mentions(&target, &human()).unwrap();
        let links = |text: &str| text.matches("[[run|RUN]]").count();
        let before = body(&vault, "p.md");
        assert!((1..8_001).contains(&links(&before)));
        let (_, rev) = vault.read(&page).unwrap();
        let start = before.rfind(" RUN.").unwrap() + 1;
        vault
            .link_mention(&page, &rev, start, &target, &human())
            .unwrap();
        assert_eq!(links(&body(&vault, "p.md")), links(&before) + 1);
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
        let alone = vault.link_mention(&note("a.md"), &rev, 6, &target, &human());
        assert_eq!(alone.unwrap_err().code(), ErrorCode::NotFound);
        assert_eq!(vault.link_all_mentions(&target, &human()).unwrap().len(), 1);
        assert_eq!(body(&vault, "a.md"), "Pay: \\Salaries\n");
        assert_eq!(
            body(&vault, "b.md"),
            "\\Salaries, then [[hr/pay|Salaries]].\n"
        );
    }
}
