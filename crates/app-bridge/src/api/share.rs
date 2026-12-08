// What another app shares into CortexMD (the phone's share sheet): its text, as a capture
// writes it, in a new page or at the end of a chosen one. Shared images then go in through
// `import_file` at the rev this returns.

use std::sync::Arc;

use app_core::capture::shared_markdown;
use app_core::commands::NoteParts;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{Created, NoteBody, NoteSaved, on_runtime, side_named, typed};

// The page the share went to, and its rev for the files that follow.
pub struct SharedPage {
    pub path: String,
    pub rev: String,
}

impl CortexApp {
    // Puts `text` (with the shared page's `subject`) at the end of `page`, or in a new page
    // titled `title` at the top of `side` when `page` is None. Nothing is written for empty
    // text, though the new page is still made for the files that follow.
    pub async fn share_into(
        &self,
        page: Option<String>,
        side: String,
        title: String,
        text: String,
        subject: Option<String>,
    ) -> Result<SharedPage, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move {
            let path = match page {
                Some(path) => path,
                None => {
                    let created: Created =
                        typed(app.create_note(Some(title), None, Some(side)).await?)?;
                    created.path
                }
            };
            let note: NoteBody = typed(app.read_note(path.clone()).await?)?;
            let Some(markdown) = shared_markdown(&text, subject.as_deref()) else {
                return Ok(SharedPage {
                    path,
                    rev: note.rev,
                });
            };
            let body = appended(&note.body, &markdown);
            let base: NoteParts = typed(serde_json::json!({
                "frontmatter": note.frontmatter,
                "body": note.body,
                "review": note.review,
            }))?;
            // A write since the read merges in; only an overlap or a delete stops the share.
            match typed(
                app.save_note(path.clone(), base, note.frontmatter, body)
                    .await?,
            )? {
                NoteSaved::Saved { note, .. } => Ok(SharedPage {
                    path,
                    rev: note.rev,
                }),
                NoteSaved::Conflict { copy, .. } | NoteSaved::Deleted { copy } => {
                    Err(BridgeError {
                        code: "STALE_REV".to_owned(),
                        message: format!(
                            "The page changed at the same time. The shared text is in “{copy}”."
                        ),
                    })
                }
            }
        })
        .await
    }
}

// `body` with `markdown` after it as a paragraph of its own.
fn appended(body: &str, markdown: &str) -> String {
    let kept = body.trim_end();
    if kept.is_empty() {
        format!("{markdown}\n")
    } else {
        format!("{kept}\n\n{markdown}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn shared_text_goes_after_a_pages_text_as_a_paragraph() {
        assert_eq!(appended("", "Hi"), "Hi\n");
        assert_eq!(appended("One\n\n\n", "Hi"), "One\n\nHi\n");
    }

    #[test]
    fn a_share_makes_a_page_with_its_link_as_source() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let shared = runtime()
            .block_on(app.share_into(
                None,
                "local".to_owned(),
                "A good post".to_owned(),
                "https://example.com/post".to_owned(),
                Some("A good post".to_owned()),
            ))
            .unwrap();
        let text = std::fs::read_to_string(dir.path().join("CortexMD").join(&shared.path)).unwrap();
        assert!(text.contains("title: A good post"), "{text}");
        assert!(
            text.ends_with("A good post ([source](<https://example.com/post>))\n"),
            "{text}"
        );
    }

    #[test]
    fn a_share_into_a_page_is_added_at_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "---\ntitle: Plan\n---\nFirst\n").unwrap();
        let app = started(dir.path());
        let shared = runtime()
            .block_on(app.share_into(
                Some("plan.md".to_owned()),
                "local".to_owned(),
                String::new(),
                "Buy oat milk".to_owned(),
                None,
            ))
            .unwrap();
        assert_eq!(shared.path, "plan.md");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "---\ntitle: Plan\n---\nFirst\n\nBuy oat milk\n"
        );
    }

    #[test]
    fn an_empty_share_writes_nothing_to_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "First\n").unwrap();
        let app = started(dir.path());
        runtime()
            .block_on(app.share_into(
                Some("plan.md".to_owned()),
                "local".to_owned(),
                String::new(),
                "  ".to_owned(),
                None,
            ))
            .unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "First\n");
    }

    #[test]
    fn a_share_into_a_missing_page_fails_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let error = runtime()
            .block_on(app.share_into(
                Some("gone.md".to_owned()),
                "local".to_owned(),
                String::new(),
                "Hi".to_owned(),
                None,
            ))
            .err()
            .unwrap();
        assert_eq!(error.code, "NOT_FOUND");
    }
}
