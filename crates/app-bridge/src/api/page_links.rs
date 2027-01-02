// What links a page with others, under it and inside it: the pages linking to it (Linked
// from) and the pages it embeds, worked out in app-core and vault-core (docs/03 §3, §4).

use std::sync::Arc;

use app_core::embed_commands::EmbedView;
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
    app_core::embed_commands::embeds_page(&src)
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
    fn a_page_lists_its_links_and_embeds_a_section_as_a_document() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("CortexMD");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(
            vault.join("plan.md"),
            "---\ntitle: Road plan\n---\n## Goals\n\n- Ship\n",
        )
        .unwrap();
        std::fs::write(vault.join("notes.md"), "See [[plan]].\n").unwrap();
        let app = started(dir.path());
        let (linking, shown) = runtime().block_on(async {
            let linking = app.linked_from("plan.md".to_owned()).await.unwrap();
            let shown = app
                .page_embed(
                    "notes.md".to_owned(),
                    "plan#Goals".to_owned(),
                    vec!["notes.md".to_owned()],
                )
                .await
                .unwrap();
            (linking, shown)
        });
        assert_eq!(linking[0].path, "notes.md");
        assert_eq!(shown.state, EmbedState::Shown);
        assert!(shown.doc_json.unwrap().contains("\"heading\""));
        assert!(embeds_page("plan#Goals".to_owned()));
        assert!(!embeds_page("9f86d081884c.png".to_owned()));
    }
}
