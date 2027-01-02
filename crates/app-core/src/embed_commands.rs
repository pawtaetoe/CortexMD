// The page embeds the editor draws (docs/03 §3, Page Embeds), over vault-core on the page's
// own side, and making the page one names when it is missing.

use vault_core::{EmbeddedPage, ErrorCode, VaultError, VaultPath, embedded_page};

use crate::App;
use crate::commands::{CommandError, CommandResult, human, side_note, writing};
use crate::sides::Sides;

// Embeds inside embeds drawn, counting the first.
pub const MAX_EMBED_DEPTH: usize = 2;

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

impl App {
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
    use vault_core::{Vault, VaultService};

    use super::*;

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
