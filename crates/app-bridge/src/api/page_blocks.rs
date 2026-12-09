// Pages the editor makes from its blocks and menus (docs/03 §3): a titled sub-page (the
// slash menu's Page, Create in the page-link menu), and blocks taken out of a page into a
// new sub-page (Turn into page) or the end of another page (Move to…), in one commit.

use std::sync::Arc;

use app_core::commands::{BlocksTo, NoteParts};
use serde_json::json;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::page::{PageDoc, page_doc};
use crate::core_calls::{Created, NoteBody, on_runtime, typed};

impl CortexApp {
    // A new page inside the page at `parent`, on its side, titled `title` ("Untitled" when
    // blank); its path.
    pub async fn create_titled_sub_page(
        &self,
        parent: String,
        title: String,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let created: Created = typed(app.create_sub_page(parent, title, None).await?)?;
            Ok(created.path)
        })
        .await
    }

    // The path a new page inside `parent` titled `title` would get; nothing is written.
    pub async fn sub_page_path(
        &self,
        parent: String,
        title: String,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.sub_page_path(parent, title).await?) }).await
    }

    // Takes blocks out of the page at `path`, still at `rev`: its body becomes `body`, and
    // `blocks` (Markdown) go to the page at `to`, a new sub-page titled `title` when given,
    // else the end of that page. The page as written; STALE_REV if it changed since `rev`.
    pub async fn move_blocks(
        &self,
        path: String,
        rev: String,
        body: String,
        blocks: String,
        to: String,
        title: Option<String>,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.read_note(path.clone()).await?)?;
            if note.rev != rev {
                return Err(BridgeError {
                    code: "STALE_REV".to_owned(),
                    message: "The page changed meanwhile. Try again.".to_owned(),
                });
            }
            let base: NoteParts = typed(json!({
                "frontmatter": note.frontmatter,
                "body": note.body,
                "review": note.review,
            }))?;
            let to: BlocksTo = typed(match title {
                Some(title) => json!({ "kind": "newPage", "path": to, "title": title }),
                None => json!({ "kind": "note", "path": to }),
            })?;
            let moved: NoteBody = typed(
                app.move_blocks(path.clone(), base, body, blocks, to)
                    .await?,
            )?;
            Ok(page_doc(path, moved))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::{CortexApp, StartPaths};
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
    fn blocks_go_to_a_new_sub_page_or_the_end_of_another_page() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("CortexMD");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("plan.md"), "Keep\n\nGoals\n\nShip\n").unwrap();
        std::fs::write(vault.join("other.md"), "Other\n").unwrap();
        let app = started(dir.path());
        let (titled, path, turned, moved, stale) = runtime().block_on(async {
            let titled = app
                .create_titled_sub_page("plan.md".to_owned(), "Ideas".to_owned())
                .await
                .unwrap();
            let rev = app.read_page("plan.md".to_owned()).await.unwrap().note.rev;
            let path = app
                .sub_page_path("plan.md".to_owned(), "Goals".to_owned())
                .await
                .unwrap();
            let turned = app
                .move_blocks(
                    "plan.md".to_owned(),
                    rev,
                    "Keep\n\n[[plan/goals]]\n\nShip\n".to_owned(),
                    "Goals\n".to_owned(),
                    path.clone(),
                    Some("Goals".to_owned()),
                )
                .await
                .unwrap();
            let moved = app
                .move_blocks(
                    "plan.md".to_owned(),
                    turned.note.rev.clone(),
                    "Keep\n\n[[plan/goals]]\n".to_owned(),
                    "Ship\n".to_owned(),
                    "other.md".to_owned(),
                    None,
                )
                .await
                .unwrap();
            let stale = app
                .move_blocks(
                    "plan.md".to_owned(),
                    turned.note.rev.clone(),
                    "Keep\n".to_owned(),
                    "[[plan/goals]]\n".to_owned(),
                    "other.md".to_owned(),
                    None,
                )
                .await;
            (titled, path, turned, moved, stale)
        });
        assert_eq!(titled, "plan/ideas.md");
        assert_eq!(path, "plan/goals.md");
        assert_eq!(turned.note.body, "Keep\n\n[[plan/goals]]\n\nShip\n");
        assert!(
            std::fs::read_to_string(vault.join("plan/goals.md"))
                .unwrap()
                .ends_with("Goals\n")
        );
        assert_eq!(moved.note.body, "Keep\n\n[[plan/goals]]\n");
        assert!(
            std::fs::read_to_string(vault.join("other.md"))
                .unwrap()
                .contains("Ship")
        );
        assert_eq!(
            stale.err().map(|error| error.code),
            Some("STALE_REV".to_owned())
        );
    }
}
