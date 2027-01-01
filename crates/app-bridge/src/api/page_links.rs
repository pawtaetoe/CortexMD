// What links a page with others, under it and inside it: the pages linking to it (Linked
// from), the pages naming it without a link (Mentioned in) with Link it and Link all, and
// the pages it embeds, each worked out in app-core and vault-core (docs/03 §3, §4).

use std::sync::Arc;

use app_core::mention_commands::{
    EmbedView, LinkedItem, MentionItem, MentionList as CoreList, MentionPage as CorePage,
};
use flutter_rust_bridge::frb;
use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{on_runtime, typed};

// A page linking to this one: `snippet` the line holding the link.
pub struct LinkingPage {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Deserialize)]
struct Linking {
    path: String,
    title: String,
    snippet: String,
}

// A mention's sentence: `before`, the name as written, and `after`. `line` is 1-based in
// its page's file; `start` is what Link it names.
pub struct Mention {
    pub line: u32,
    pub start: u32,
    pub before: String,
    pub name: String,
    pub after: String,
}

// A page naming this one without linking it; `rev` to link with, `more` mentions not shown.
pub struct MentioningPage {
    pub path: String,
    pub title: String,
    pub rev: String,
    pub mentions: Vec<Mention>,
    pub more: u32,
}

// One list of mentioning pages; `next` continues it, null at its end.
pub struct MentionList {
    pub pages: Vec<MentioningPage>,
    pub next: Option<u32>,
}

// A page a link changed, with its hashes before and after, for Undo.
#[derive(Clone)]
pub struct LinkedChange {
    pub path: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbedState {
    // `doc_json` holds the page, or its section under `heading`.
    Shown,
    // The page has no heading `heading`.
    NoSection,
    // No page at `path`; `title` is what a new one would be called.
    Missing,
    // The page is one of the embeds holding this one.
    Loop,
    // Embeds nest too deep.
    TooDeep,
}

// What an embed shows.
pub struct PageEmbed {
    pub state: EmbedState,
    pub path: String,
    pub title: String,
    pub heading: Option<String>,
    pub doc_json: Option<String>,
}

fn small(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn mention(item: MentionItem) -> Mention {
    Mention {
        line: small(item.line),
        start: small(item.start),
        before: item.before,
        name: item.name,
        after: item.after,
    }
}

fn page(page: CorePage) -> MentioningPage {
    MentioningPage {
        path: page.path,
        title: page.title,
        rev: page.rev,
        mentions: page.mentions.into_iter().map(mention).collect(),
        more: small(page.more),
    }
}

fn list(list: CoreList) -> MentionList {
    MentionList {
        pages: list.pages.into_iter().map(page).collect(),
        next: list.next.map(small),
    }
}

fn change(item: LinkedItem) -> LinkedChange {
    LinkedChange {
        path: item.path,
        before: item.before,
        after: item.after,
    }
}

fn embed(view: EmbedView) -> PageEmbed {
    let blank = |state, path, title, heading| PageEmbed {
        state,
        path,
        title,
        heading,
        doc_json: None,
    };
    match view {
        EmbedView::Page {
            path,
            title,
            heading,
            markdown,
        } => PageEmbed {
            state: EmbedState::Shown,
            path,
            title,
            heading,
            doc_json: Some(md_codec::parse_to_json(&markdown)),
        },
        EmbedView::NoSection {
            path,
            title,
            heading,
        } => blank(EmbedState::NoSection, path, title, Some(heading)),
        EmbedView::Missing { path, title } => blank(EmbedState::Missing, path, title, None),
        EmbedView::Loop { title } => blank(EmbedState::Loop, String::new(), title, None),
        EmbedView::TooDeep => blank(EmbedState::TooDeep, String::new(), String::new(), None),
    }
}

// Whether the `![[src]]` embed names a page or a section, not a file.
#[frb(sync)]
pub fn embeds_page(src: String) -> bool {
    app_core::mention_commands::embeds_page(&src)
}

impl CortexApp {
    // Pages linking to the page at `path`, each with the line holding the link.
    pub async fn linked_from(&self, path: String) -> Result<Vec<LinkingPage>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let found: Vec<Linking> = typed(app.linked_from(path).await?)?;
            Ok(found
                .into_iter()
                .map(|page| LinkingPage {
                    path: page.path,
                    title: page.title,
                    snippet: page.snippet,
                })
                .collect())
        })
        .await
    }

    // Pages naming the page at `path` without linking it, a list at a time from `from`.
    pub async fn mentions(&self, path: String, from: u32) -> Result<MentionList, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(list(app.unlinked_mentions(path, from as usize).await?)) }).await
    }

    // How many pages Link all would change.
    pub async fn mentioning_page_count(&self, path: String) -> Result<u32, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(small(app.mentioning_page_count(path).await?)) }).await
    }

    // Makes the mention at `start` in `page`, still at `rev`, a link to `target`.
    pub async fn link_mention(
        &self,
        page: String,
        rev: String,
        start: u32,
        target: String,
    ) -> Result<LinkedChange, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let linked = app.link_mention(page, rev, start as usize, target).await?;
            Ok(change(linked))
        })
        .await
    }

    // Links every unlinked mention of `target` in one write; the pages changed.
    pub async fn link_all_mentions(
        &self,
        target: String,
    ) -> Result<Vec<LinkedChange>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let linked = app.link_all_mentions(target).await?;
            Ok(linked.into_iter().map(change).collect())
        })
        .await
    }

    // Puts the pages a link changed back, unless they changed since.
    pub async fn undo_links(&self, pages: Vec<LinkedChange>) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let pages = pages
            .into_iter()
            .map(|page| LinkedItem {
                path: page.path,
                before: page.before,
                after: page.after,
            })
            .collect();
        on_runtime(async move { Ok(app.undo_links(pages).await?) }).await
    }

    // What the embed `src` on `page` shows; `above` names the pages of the embeds holding
    // it, the page itself first.
    pub async fn page_embed(
        &self,
        page: String,
        src: String,
        above: Vec<String>,
    ) -> Result<PageEmbed, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(embed(app.page_embed(page, src, above).await?)) }).await
    }

    // Makes the missing page a link or embed names, at its path; that path.
    pub async fn create_named_page(&self, path: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.create_named_page(path).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::StartPaths;
    use crate::runtime::runtime;

    fn started(dir: &std::path::Path) -> CortexApp {
        CortexApp::start(StartPaths {
            data_dir: dir.join("data").display().to_string(),
            cache_dir: dir.join("cache").display().to_string(),
            home: Some(dir.display().to_string()),
            default_vault: dir.join("CortexMD").display().to_string(),
            isolated: true,
        })
        .unwrap()
    }

    #[test]
    fn a_page_lists_its_links_and_mentions_and_embeds_a_section_as_a_document() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("CortexMD");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(
            vault.join("plan.md"),
            "---\ntitle: Road plan\n---\n## Goals\n\n- Ship\n",
        )
        .unwrap();
        std::fs::write(vault.join("notes.md"), "See [[plan]].\n").unwrap();
        std::fs::write(vault.join("log.md"), "Log.\n\nThe road plan holds.\n").unwrap();
        let app = started(dir.path());
        let (linking, mentions, shown, undone) = runtime().block_on(async {
            let linking = app.linked_from("plan.md".to_owned()).await.unwrap();
            let mentions = app.mentions("plan.md".to_owned(), 0).await.unwrap();
            let shown = app
                .page_embed(
                    "notes.md".to_owned(),
                    "plan#Goals".to_owned(),
                    vec!["notes.md".to_owned()],
                )
                .await
                .unwrap();
            let page = &mentions.pages[0];
            let linked = app
                .link_mention(
                    page.path.clone(),
                    page.rev.clone(),
                    page.mentions[0].start,
                    "plan.md".to_owned(),
                )
                .await
                .unwrap();
            let undone = app.undo_links(vec![linked]).await;
            (linking, mentions, shown, undone)
        });
        assert_eq!(linking[0].path, "notes.md");
        let mention = &mentions.pages[0].mentions[0];
        assert_eq!((mention.line, mention.name.as_str()), (3, "road plan"));
        assert_eq!(shown.state, EmbedState::Shown);
        assert!(shown.doc_json.unwrap().contains("\"heading\""));
        assert!(undone.is_ok());
        assert!(embeds_page("plan#Goals".to_owned()));
        assert!(!embeds_page("9f86d081884c.png".to_owned()));
    }
}
