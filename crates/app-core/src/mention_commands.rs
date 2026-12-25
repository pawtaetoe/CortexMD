// Unlinked mentions under a page's Linked from (docs/03 §4, Mentioned In), and the page
// embeds the editor draws (docs/03 §3, Page Embeds), over vault-core on the page's own side.
// Every change goes through vault-core's writer, so it is checked, kept in history and synced.

use std::time::{Duration, Instant};

use vault_core::{
    EmbeddedPage, ErrorCode, LINK_ALL_LIMIT, LinkedPage, MentionWork, MentioningPage, SavedLinks,
    Vault, VaultError, VaultGone, VaultPath, embedded_page,
};

use crate::App;
use crate::commands::{CommandError, CommandResult, human, side_note, version_hash, writing};
use crate::sides::{Side, Sides};

// Pages one mention list holds.
pub const MENTION_PAGES: usize = 20;
// Embeds inside embeds drawn, counting the first.
pub const MAX_EMBED_DEPTH: usize = 2;

// How long one Link all goes on; the next goes on from there.
const LINK_ALL_TIME: Duration = Duration::from_secs(30);

const OTHER_SIDE: &str = "That page is on another side, so its mention can’t link here.";
const CHANGED_SINCE: &str =
    "That page changed since the list was made. The list is up to date now, so try again.";
const MENTION_GONE: &str =
    "That mention isn’t there anymore, or a link there would only read as text.";
const TOO_SLOW: &str = "That page takes too long to check for one link, so the mention stays text. You can link it in the page itself.";
const NONE_YET: &str =
    "No mention could be linked yet, and some are left. Choose Link all again to go on.";
const NONE_IN_TIME: &str = "No mention could be linked. Some are left in pages that take too long to check. You can link them in the page itself.";

// A mention: `line` 1-based in its page's file, `start` what Link it names, and its sentence
// as the text before, the name as written, and the text after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionItem {
    pub line: usize,
    pub start: usize,
    pub before: String,
    pub name: String,
    pub after: String,
}

// A page naming this one without linking it: `rev` to link with, `more` mentions not listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionPage {
    pub path: String,
    pub title: String,
    pub rev: String,
    pub mentions: Vec<MentionItem>,
    pub more: usize,
}

// One list of mentioning pages; `next` continues it, None at its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionList {
    pub pages: Vec<MentionPage>,
    pub next: Option<usize>,
}

// A page a link changed, with its hashes before and after, which Undo restores between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedItem {
    pub path: String,
    pub before: String,
    pub after: String,
}

// What an embed shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbedView {
    // The page, or its section under `heading`, as Markdown.
    Page {
        path: String,
        title: String,
        heading: Option<String>,
        markdown: String,
    },
    // The page has no heading `heading`.
    NoSection {
        path: String,
        title: String,
        heading: String,
    },
    // No page at `path`; `title` is what a new one would be called.
    Missing {
        path: String,
        title: String,
    },
    // The page is one of the embeds holding this one.
    Loop {
        title: String,
    },
    // Embeds nest deeper than MAX_EMBED_DEPTH.
    TooDeep,
}

// Whether the `![[src]]` embed names a page (or one of its sections) rather than a file.
pub fn embeds_page(src: &str) -> bool {
    embedded_page(src).is_some()
}

// A page's file name without `.md`, which names it until it has a title.
fn page_name(path: &VaultPath) -> String {
    let name = path.as_str().rsplit('/').next().unwrap_or_default();
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

fn page_item(side: &Side, page: MentioningPage) -> MentionPage {
    MentionPage {
        path: side.qualify(&page.path),
        title: page.title,
        rev: page.rev_hash.as_str().to_owned(),
        mentions: page
            .mentions
            .into_iter()
            .map(|mention| MentionItem {
                line: mention.line,
                start: mention.start,
                before: mention.before,
                name: mention.name,
                after: mention.after,
            })
            .collect(),
        more: page.more,
    }
}

fn linked_item(side: &Side, page: LinkedPage) -> LinkedItem {
    LinkedItem {
        path: side.qualify(page.path.as_str()),
        before: page.before.as_str().to_owned(),
        after: page.after.as_str().to_owned(),
    }
}

// A write's failure in words, for the two a list can run into.
fn link_failed(error: VaultError) -> CommandError {
    match error {
        VaultError::StaleRev { .. } => CommandError::new(ErrorCode::StaleRev, CHANGED_SINCE),
        VaultError::NotFound(_) => CommandError::new(ErrorCode::NotFound, MENTION_GONE),
        VaultError::MentionTooSlow => CommandError::new(ErrorCode::TooLarge, TOO_SLOW),
        error => error.into(),
    }
}

impl App {
    pub async fn unlinked_mentions(&self, path: String, from: usize) -> CommandResult<MentionList> {
        mentions_on(&self.sides, path, from).await
    }

    pub async fn mentioning_page_count(&self, path: String) -> CommandResult<usize> {
        count_on(&self.sides, path).await
    }

    pub async fn link_mention(
        &self,
        page: String,
        rev: String,
        start: usize,
        target: String,
    ) -> CommandResult<LinkedItem> {
        link_on(&self.sides, page, rev, start, target).await
    }

    pub async fn link_all_mentions(&self, target: String) -> CommandResult<Vec<LinkedItem>> {
        link_all_on(&self.sides, target).await
    }

    pub async fn undo_links(&self, pages: Vec<LinkedItem>) -> CommandResult<()> {
        undo_on(&self.sides, pages).await
    }

    // Makes the missing page an embed or link names, at its path; that path.
    pub async fn create_named_page(&self, path: String) -> CommandResult<String> {
        create_on(&self.sides, path).await
    }

    pub async fn page_embed(
        &self,
        page: String,
        src: String,
        above: Vec<String>,
    ) -> CommandResult<EmbedView> {
        embed_on(&self.sides, page, src, above).await
    }
}

// Pages on the page's own side naming it without linking it, by title, MENTION_PAGES at a
// time from `from`.
async fn mentions_on(sides: &Sides, path: String, from: usize) -> CommandResult<MentionList> {
    let (side, path) = side_note(&path)?;
    let found = sides
        .get(&side)
        .run(move |vault| vault.unlinked_mentions(&path, from, MENTION_PAGES))
        .await??;
    Ok(MentionList {
        pages: found
            .pages
            .into_iter()
            .map(|page| page_item(&side, page))
            .collect(),
        next: found.next,
    })
}

// How many pages Link all would change, at most vault-core's LINK_ALL_LIMIT.
async fn count_on(sides: &Sides, path: String) -> CommandResult<usize> {
    let (side, path) = side_note(&path)?;
    let count = sides
        .get(&side)
        .run(move |vault| vault.mentioning_page_count(&path))
        .await??;
    Ok(count)
}

// Links every unlinked mention of `target` on its side, a round at a time, with the vault free
// for others between them; those there was no time for are left to the next Link all.
async fn link_all_on(sides: &Sides, target: String) -> CommandResult<Vec<LinkedItem>> {
    let (side, target) = side_note(&target)?;
    let started = Instant::now();
    let mut linked: Vec<LinkedItem> = Vec::new();
    loop {
        let (page, limit) = (target.clone(), LINK_ALL_LIMIT - linked.len());
        let work = move |vault: &mut Vault| vault.mentions_to_link(&page, limit);
        let round = match save_links(sides, &side, work).await {
            Ok(round) => round,
            // A page changed since the round read it, so it is read again.
            Err(error)
                if error.code() == ErrorCode::StaleRev && started.elapsed() < LINK_ALL_TIME =>
            {
                continue;
            }
            Err(error) if linked.is_empty() => return Err(error),
            Err(_) => return Ok(linked),
        };
        for page in round.pages {
            add_linked(&mut linked, linked_item(&side, page));
        }
        let is_over = linked.len() == LINK_ALL_LIMIT || started.elapsed() >= LINK_ALL_TIME;
        if round.goes_on && !is_over {
            continue;
        }
        return match (linked.is_empty(), round.goes_on, round.passed_over) {
            (true, true, _) => Err(CommandError::new(ErrorCode::TooLarge, NONE_YET)),
            (true, _, true) => Err(CommandError::new(ErrorCode::TooLarge, NONE_IN_TIME)),
            _ => Ok(linked),
        };
    }
}

// Adds a page of a later round; one that is there already is undone to before its first.
fn add_linked(linked: &mut Vec<LinkedItem>, page: LinkedItem) {
    match linked.iter_mut().find(|earlier| earlier.path == page.path) {
        Some(earlier) if earlier.after == page.before => earlier.after = page.after,
        Some(earlier) => *earlier = page,
        None => linked.push(page),
    }
}

// Makes the links `read` asks for on `side`. Only reading and writing hold the vault, as trying
// the mentions of a long page takes seconds.
async fn save_links(
    sides: &Sides,
    side: &Side,
    read: impl FnOnce(&mut Vault) -> vault_core::Result<MentionWork> + Send + 'static,
) -> CommandResult<SavedLinks> {
    let work = writing(sides, side)?
        .run(read)
        .await?
        .map_err(link_failed)?;
    let links = tokio::task::spawn_blocking(move || work.link())
        .await
        .map_err(|_| VaultGone)?;
    writing(sides, side)?
        .run(move |vault| vault.save_links(links, &human()))
        .await?
        .map_err(link_failed)
}

// Makes the mention at `start` in `page`, still at `rev`, a link to `target` on its side.
async fn link_on(
    sides: &Sides,
    page: String,
    rev: String,
    start: usize,
    target: String,
) -> CommandResult<LinkedItem> {
    let ((side, page), (target_side, target)) = (side_note(&page)?, side_note(&target)?);
    if side != target_side {
        return Err(CommandError::new(ErrorCode::PathInvalid, OTHER_SIDE));
    }
    let expected = version_hash(&rev)?;
    let read =
        move |vault: &mut Vault| vault.mention_to_link(&page, &expected, start, &target, &human());
    let linked = save_links(sides, &side, read).await?.pages.pop();
    linked
        .map(|page| linked_item(&side, page))
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, MENTION_GONE))
}

// Puts each linked page back as it was before, unless it changed since (STALE_REV, and the
// pages before it stay restored).
async fn undo_on(sides: &Sides, pages: Vec<LinkedItem>) -> CommandResult<()> {
    for page in pages {
        let (side, path) = side_note(&page.path)?;
        let (before, after) = (version_hash(&page.before)?, version_hash(&page.after)?);
        writing(sides, &side)?
            .run(move |vault| vault.restore(&path, &before, Some(&after), &human()))
            .await??;
    }
    Ok(())
}

async fn create_on(sides: &Sides, path: String) -> CommandResult<String> {
    let (side, path) = side_note(&path)?;
    let title = page_name(&path);
    let qualified = side.qualify(path.as_str());
    writing(sides, &side)?
        .run(move |vault| vault.create_page_at(&path, &title, &human()))
        .await??;
    Ok(qualified)
}

// What the embed `src` in `page` shows, `above` naming the pages of the embeds holding it,
// the page itself first. The target is on the page's own side, as its links are.
async fn embed_on(
    sides: &Sides,
    page: String,
    src: String,
    above: Vec<String>,
) -> CommandResult<EmbedView> {
    let (side, _) = side_note(&page)?;
    let Some((slug, heading)) = embedded_page(&src) else {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "That embed names a file, not a page.",
        ));
    };
    let target = VaultPath::parse(&format!("{slug}.md"))?;
    let path = side.qualify(target.as_str());
    let title = page_name(&target);
    if above.contains(&path) {
        return Ok(EmbedView::Loop { title });
    }
    if above.len() > MAX_EMBED_DEPTH {
        return Ok(EmbedView::TooDeep);
    }
    let heading = heading.map(str::to_owned);
    let wanted = heading.clone();
    let read = sides
        .get(&side)
        .run(move |vault| vault.embedded_page(&target, wanted.as_deref()))
        .await?;
    Ok(match (read, heading) {
        (Err(VaultError::NotFound(_)), _) => EmbedView::Missing { path, title },
        (Err(error), _) => return Err(error.into()),
        (
            Ok(EmbeddedPage {
                title,
                markdown: Some(markdown),
            }),
            heading,
        ) => EmbedView::Page {
            path,
            title,
            heading,
            markdown,
        },
        (
            Ok(EmbeddedPage {
                title,
                markdown: None,
            }),
            heading,
        ) => EmbedView::NoSection {
            path,
            title,
            heading: heading.unwrap_or_default(),
        },
    })
}

#[cfg(test)]
mod tests {
    use vault_core::{RevHash, VaultService};

    use super::*;

    fn rev_of(text: &str) -> String {
        RevHash::of(text.as_bytes()).as_str().to_owned()
    }

    fn opened(dir: &tempfile::TempDir, name: &str, files: &[(&str, &str)]) -> VaultService {
        let root = dir.path().join(name);
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    const PLAN: &str = "---\ntitle: Road plan\n---\n# Road plan\n\n## Goals\n\n- Ship ![[notes]]\n";
    const NOTES: &str = "---\ntitle: Notes\n---\nWe follow the road plan. And the Road Plan.\n";

    fn sides(dir: &tempfile::TempDir) -> Sides {
        let local = opened(
            dir,
            "local",
            &[("projects/plan.md", PLAN), ("notes.md", NOTES)],
        );
        let server = opened(dir, "server", &[("notes.md", NOTES)]);
        Sides::new(local, server).unwrap()
    }

    // Local's notes.md as it is now.
    async fn written(sides: &Sides) -> Vec<u8> {
        let path = VaultPath::parse("notes.md").unwrap();
        let local = sides.get(&Side::Local);
        local
            .run(move |vault| vault.read(&path))
            .await
            .unwrap()
            .unwrap()
            .0
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mentions_list_the_pages_own_side_and_link_it_then_undo() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let list = mentions_on(&sides, "projects/plan.md".to_owned(), 0)
            .await
            .unwrap();
        assert_eq!(list.next, None);
        let page = &list.pages[0];
        assert_eq!((page.path.as_str(), page.mentions.len()), ("notes.md", 2));
        assert_eq!(page.rev, rev_of(NOTES));
        let mention = &page.mentions[1];
        assert_eq!(
            (
                mention.before.as_str(),
                mention.name.as_str(),
                mention.after.as_str()
            ),
            ("And the ", "Road Plan", "."),
        );

        let linked = link_on(
            &sides,
            page.path.clone(),
            page.rev.clone(),
            mention.start,
            "projects/plan.md".to_owned(),
        )
        .await
        .unwrap();
        let text = String::from_utf8(written(&sides).await).unwrap();
        assert!(
            text.ends_with("And the [[projects/plan|Road Plan]].\n"),
            "{text}"
        );

        // A second Link it from the same, now stale, list is refused in words.
        let stale = link_on(
            &sides,
            page.path.clone(),
            page.rev.clone(),
            page.mentions[0].start,
            "projects/plan.md".to_owned(),
        )
        .await
        .unwrap_err();
        assert_eq!(stale.message(), Some(CHANGED_SINCE));

        undo_on(&sides, vec![linked]).await.unwrap();
        assert_eq!(written(&sides).await, NOTES.as_bytes());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn link_all_counts_then_links_every_page_and_a_mention_across_sides_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let target = "projects/plan.md".to_owned();
        let across = link_on(
            &sides,
            "server:notes.md".to_owned(),
            rev_of(NOTES),
            12,
            target.clone(),
        )
        .await
        .unwrap_err();
        assert_eq!(across.message(), Some(OTHER_SIDE));
        assert_eq!(count_on(&sides, target.clone()).await.unwrap(), 1);
        let linked = link_all_on(&sides, target.clone()).await.unwrap();
        let paths: Vec<&str> = linked.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, ["notes.md"]);
        assert!(
            mentions_on(&sides, target.clone(), 0)
                .await
                .unwrap()
                .pages
                .is_empty()
        );
        assert_eq!(count_on(&sides, target).await.unwrap(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn link_all_links_a_long_page_which_one_undo_puts_back() {
        let dir = tempfile::tempdir().unwrap();
        let long = "The road plan ~ goes on.\n\n".repeat(1_000);
        let long = format!("---\ntitle: Long\n---\n{long}");
        let files = [
            ("plan.md", PLAN),
            ("notes.md", &long),
            ("odd.md", "In `road` $road plan$ only.\n"),
        ];
        let local = opened(&dir, "local", &files);
        let sides = Sides::new(local, opened(&dir, "server", &[])).unwrap();
        let linked = link_all_on(&sides, "plan.md".to_owned()).await.unwrap();
        let paths: Vec<&str> = linked.iter().map(|page| page.path.as_str()).collect();
        assert_eq!(paths, ["notes.md"]);
        let text = String::from_utf8(written(&sides).await).unwrap();
        assert_eq!(text, long.replace("road plan", "[[plan|road plan]]"));
        assert_eq!(linked[0].after, rev_of(&text));
        undo_on(&sides, linked).await.unwrap();
        assert_eq!(written(&sides).await, long.as_bytes());
    }

    #[test]
    fn a_page_two_rounds_changed_is_undone_to_before_the_first() {
        let page = |path: &str, before: &str, after: &str| LinkedItem {
            path: path.to_owned(),
            before: before.to_owned(),
            after: after.to_owned(),
        };
        let mut linked = Vec::new();
        for each in [
            page("a.md", "1", "2"),
            page("b.md", "5", "6"),
            page("a.md", "2", "3"),
            // Changed by someone else in between, which an undo must not take back.
            page("b.md", "7", "8"),
        ] {
            add_linked(&mut linked, each);
        }
        assert_eq!(linked, [page("a.md", "1", "3"), page("b.md", "7", "8")]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_embed_shows_its_page_or_section_and_says_why_it_cant() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let top = vec!["notes.md".to_owned()];
        let embed = |src: &str, above: Vec<String>| {
            embed_on(&sides, "notes.md".to_owned(), src.to_owned(), above)
        };
        assert_eq!(
            embed("projects/plan#goals", top.clone()).await.unwrap(),
            EmbedView::Page {
                path: "projects/plan.md".to_owned(),
                title: "Road plan".to_owned(),
                heading: Some("goals".to_owned()),
                markdown: "## Goals\n\n- Ship ![[notes]]".to_owned(),
            },
        );
        assert_eq!(
            embed("projects/plan#Risks", top.clone()).await.unwrap(),
            EmbedView::NoSection {
                path: "projects/plan.md".to_owned(),
                title: "Road plan".to_owned(),
                heading: "Risks".to_owned(),
            },
        );
        assert_eq!(
            embed("projects/new-idea", top.clone()).await.unwrap(),
            EmbedView::Missing {
                path: "projects/new-idea.md".to_owned(),
                title: "new-idea".to_owned(),
            },
        );
        let made = create_on(&sides, "projects/new-idea.md".to_owned())
            .await
            .unwrap();
        assert_eq!(made, "projects/new-idea.md");
        assert!(matches!(
            embed("projects/new-idea", top.clone()).await.unwrap(),
            EmbedView::Page { title, .. } if title == "new-idea",
        ));
        // notes embeds plan, which embeds notes again.
        let looped = vec!["notes.md".to_owned(), "projects/plan.md".to_owned()];
        assert_eq!(
            embed("notes", looped).await.unwrap(),
            EmbedView::Loop {
                title: "notes".to_owned()
            },
        );
        let deep = vec!["a.md".to_owned(), "b.md".to_owned(), "c.md".to_owned()];
        assert_eq!(
            embed("projects/plan", deep).await.unwrap(),
            EmbedView::TooDeep
        );
        let file = embed("9f86d081884c.png", top).await.unwrap_err();
        assert_eq!(file.code(), ErrorCode::PathInvalid);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_embed_on_the_server_side_reads_the_server_page() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let shown = embed_on(
            &sides,
            "server:other.md".to_owned(),
            "notes".to_owned(),
            vec!["server:other.md".to_owned()],
        )
        .await
        .unwrap();
        assert!(matches!(shown, EmbedView::Page { path, .. } if path == "server:notes.md"));
    }
}
