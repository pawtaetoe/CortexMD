// What a page embed (`![[page]]`, `![[page#Heading]]`) shows of its page: the body, or one
// section of it, read from the file and never written (docs/03 §3, Page Embeds).
use serde_norway::Mapping;

use super::{NoteDraft, Vault};
use crate::error::Result;
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::path::VaultPath;
use crate::notes::section::section;
use crate::store::hash::RevHash;

// An embedded page's title and Markdown; `markdown` is None when the heading named isn't
// in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedPage {
    pub title: String,
    pub markdown: Option<String>,
}

impl Vault {
    // The page at `path` as an embed shows it, `heading` naming one of its sections;
    // NOT_FOUND when there is no such page.
    pub fn embedded_page(&self, path: &VaultPath, heading: Option<&str>) -> Result<EmbeddedPage> {
        let (text, _) = self.read_text(path)?;
        let title = match self.indexer.note_listing(path.as_str())? {
            Some(note) => note.title,
            None => super::slug_of(path)
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
        };
        let markdown = match heading {
            Some(heading) => section(&text, heading).map(str::to_owned),
            None => Some(Envelope::split(&text).body.trim().to_owned()),
        };
        Ok(EmbeddedPage { title, markdown })
    }

    // A new empty page titled `title` at exactly `path`, as a link or embed to a missing page
    // names it; ALREADY_EXISTS when it is there.
    pub fn create_page_at(
        &mut self,
        path: &VaultPath,
        title: &str,
        actor: &Actor,
    ) -> Result<RevHash> {
        let draft = NoteDraft {
            title: title.to_owned(),
            note_type: None,
            body: String::new(),
            tags: Vec::new(),
            properties: Mapping::new(),
        };
        self.create(path, &draft, actor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::error::ErrorCode;
    use crate::notes::actor::ActorKind;

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join("index-cache");
        let mut vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        let text = "---\ntitle: Plan\n---\n# Plan\n\nIntro.\n\n## Goals\n\n- Ship\n\n## Risks\n\nNone.\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n";
        let path = VaultPath::parse("projects/plan.md").unwrap();
        let human = Actor::new("me", ActorKind::Human);
        vault.save(&path, text.as_bytes(), None, &human).unwrap();
        (dir, vault)
    }

    #[test]
    fn a_page_embed_shows_the_body_without_frontmatter_or_review() {
        let (_dir, vault) = setup();
        let path = VaultPath::parse("projects/plan.md").unwrap();
        let page = vault.embedded_page(&path, None).unwrap();
        assert_eq!(page.title, "Plan");
        assert_eq!(
            page.markdown.as_deref(),
            Some("# Plan\n\nIntro.\n\n## Goals\n\n- Ship\n\n## Risks\n\nNone.")
        );
    }

    #[test]
    fn a_section_embed_shows_its_section_or_none_for_a_missing_heading() {
        let (_dir, vault) = setup();
        let path = VaultPath::parse("projects/plan.md").unwrap();
        let goals = vault.embedded_page(&path, Some("Goals")).unwrap();
        assert_eq!(goals.markdown.as_deref(), Some("## Goals\n\n- Ship"));
        let missing = vault.embedded_page(&path, Some("Agent Review")).unwrap();
        assert_eq!(missing.markdown, None);
    }

    #[test]
    fn a_missing_page_is_not_found() {
        let (_dir, vault) = setup();
        let path = VaultPath::parse("projects/none.md").unwrap();
        let error = vault.embedded_page(&path, None).unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
    }

    #[test]
    fn a_missing_page_is_created_at_its_path_once() {
        let (_dir, mut vault) = setup();
        let human = Actor::new("me", ActorKind::Human);
        let path = VaultPath::parse("projects/New Idea.md").unwrap();
        vault.create_page_at(&path, "New Idea", &human).unwrap();
        let page = vault.embedded_page(&path, None).unwrap();
        assert_eq!(
            (page.title.as_str(), page.markdown.as_deref()),
            ("New Idea", Some(""))
        );
        let again = vault.create_page_at(&path, "New Idea", &human).unwrap_err();
        assert_eq!(again.code(), ErrorCode::AlreadyExists);
    }
}
