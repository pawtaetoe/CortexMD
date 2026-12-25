// Agent reviews of a note and the human's answers to them (docs/01 §4); each is one
// compare-and-swap commit against the rev the caller read.
use super::Vault;
use crate::error::{Result, VaultError};
use crate::notes::actor::Actor;
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;
use crate::notes::review::{self, Annotation, ReviewMode};
use crate::store::hash::RevHash;
use crate::store::writer::Change;

impl Vault {
    // Marks each annotation's quote in the note read at `expected` and adds its review entry,
    // as the policy matrix allows (docs/01 §2, kb_review_note). Returns the new rev and the
    // comment ids given, in order.
    pub fn review_note(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        mode: ReviewMode,
        annotations: &[Annotation],
        actor: &Actor,
    ) -> Result<(RevHash, Vec<String>)> {
        let op = AgentOp::Review;
        let text = self.read_for_edit(reviewable(path)?, op, expected, actor)?;
        let text = review::block_last(&text);
        let (reviewed, ids) = review::add_review(path.as_str(), &text, mode, annotations)?;
        let change = Change::Write {
            path: path.clone(),
            bytes: reviewed.into_bytes(),
            expected: Some(expected.clone()),
            op: Some(op),
        };
        let rev = self
            .commit(vec![change], actor)?
            .into_iter()
            .flatten()
            .next()
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))?;
        Ok((rev, ids))
    }

    // Accept Change: the passage marked `id` becomes its suggested text and the entry goes.
    pub fn accept_review(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        id: &str,
        actor: &Actor,
    ) -> Result<RevHash> {
        self.answer_review(path, expected, actor, |path, text| {
            review::accept_suggestion(path, text, id)
        })
    }

    // Dismiss: the passage marked `id` stays as plain text and the entry goes.
    pub fn dismiss_review(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        id: &str,
        actor: &Actor,
    ) -> Result<RevHash> {
        self.answer_review(path, expected, actor, |path, text| {
            review::dismiss_comment(path, text, id)
        })
    }

    // Reply: adds `> **User:** <reply>` under entry `id`, for the agent's next pass.
    pub fn reply_review(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        id: &str,
        reply: &str,
        actor: &Actor,
    ) -> Result<RevHash> {
        self.answer_review(path, expected, actor, |path, text| {
            review::reply_to_comment(path, text, id, reply)
        })
    }

    // Writes `answer` of the note read at `expected` over it, as any whole-note save.
    fn answer_review(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        actor: &Actor,
        answer: impl FnOnce(&str, &str) -> Result<String>,
    ) -> Result<RevHash> {
        let text = self.read_for_edit(reviewable(path)?, AgentOp::PatchReplace, expected, actor)?;
        let answered = answer(path.as_str(), &review::block_last(&text))?;
        self.save(path, answered.as_bytes(), Some(expected), actor)
    }
}

fn reviewable(path: &VaultPath) -> Result<&VaultPath> {
    if path.is_note() {
        return Ok(path);
    }
    Err(VaultError::PathInvalid {
        path: path.as_str().to_owned(),
        reason: "only notes take reviews",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::error::ErrorCode;
    use crate::notes::actor::ActorKind;
    use crate::notes::envelope::Envelope;
    use crate::notes::review::review_entries;

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index-cache");
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        (dir, vault)
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn agent() -> Actor {
        Actor::new("me", ActorKind::Agent)
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn put(vault: &mut Vault, path: &str, body: &str, policy: &str) -> RevHash {
        let text = format!("---\ntitle: T\nwrite_policy: {policy}\n---\n{body}");
        let path = note(path);
        let current = vault.read(&path).ok().map(|(_, rev)| rev);
        vault
            .save(&path, text.as_bytes(), current.as_ref(), &human())
            .unwrap()
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&note(path)).unwrap().0).unwrap()
    }

    fn annotation(quote: &str, suggestion: Option<&str>) -> Annotation {
        Annotation {
            quote: quote.to_owned(),
            comment: "Consider this.".to_owned(),
            suggestion: suggestion.map(str::to_owned),
        }
    }

    #[test]
    fn an_agent_reviews_a_review_only_note_in_one_commit() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "essay.md", "Alpha beta.\n", "review_only");
        let path = note("essay.md");
        let (new_rev, ids) = vault
            .review_note(
                &path,
                &rev,
                ReviewMode::Suggest,
                &[annotation("Alpha", Some("Gamma")), annotation("beta", None)],
                &agent(),
            )
            .unwrap();
        assert_eq!(ids, ["c1", "c2"]);
        assert_eq!(vault.read(&path).unwrap().1, new_rev);
        let written = text(&vault, "essay.md");
        assert!(
            written.contains("<mark data-c=\"c1\">Alpha</mark> <mark data-c=\"c2\">beta</mark>")
        );
        let hits = vault.search("Alpha", 5).unwrap();
        assert_eq!(hits[0].open_reviews, 2);
    }

    #[test]
    fn policy_is_checked_before_the_rev() {
        let (_dir, mut vault) = setup();
        let old = put(&mut vault, "locked.md", "Alpha.\n", "human_locked");
        put(&mut vault, "locked.md", "Alpha again.\n", "human_locked");
        let path = note("locked.md");
        let review = [annotation("Alpha", None)];
        let denied = vault.review_note(&path, &old, ReviewMode::CommentOnly, &review, &agent());
        assert_eq!(denied.unwrap_err().code(), ErrorCode::PolicyDenied);

        let old = put(&mut vault, "essay.md", "Alpha.\n", "append_only");
        put(&mut vault, "essay.md", "Alpha again.\n", "append_only");
        let path = note("essay.md");
        let stale = vault.review_note(&path, &old, ReviewMode::CommentOnly, &review, &agent());
        assert!(
            matches!(&stale, Err(VaultError::StaleRev { current, .. }) if *current == vault.read(&path).unwrap().1)
        );
        assert!(!text(&vault, "essay.md").contains("<mark"));
    }

    #[test]
    fn a_bad_quote_or_path_writes_nothing() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "essay.md", "Alpha Alpha.\n", "hybrid");
        let before = text(&vault, "essay.md");
        let path = note("essay.md");
        let review = [annotation("Alpha", None)];
        let ambiguous = vault.review_note(&path, &rev, ReviewMode::CommentOnly, &review, &agent());
        assert_eq!(ambiguous.unwrap_err().code(), ErrorCode::AmbiguousQuote);
        assert_eq!(text(&vault, "essay.md"), before);
        let attachment = note(".attachments/000000000000.pdf");
        let refused = vault.review_note(
            &attachment,
            &rev,
            ReviewMode::CommentOnly,
            &review,
            &agent(),
        );
        assert_eq!(refused.unwrap_err().code(), ErrorCode::PathInvalid);
    }

    #[test]
    fn a_human_accepts_replies_and_dismisses_until_the_file_is_clean() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "essay.md", "Alpha beta.\n", "review_only");
        let path = note("essay.md");
        let review = [annotation("Alpha", Some("Gamma")), annotation("beta", None)];
        let (rev, _) = vault
            .review_note(&path, &rev, ReviewMode::Suggest, &review, &agent())
            .unwrap();

        let rev = vault
            .reply_review(&path, &rev, "c2", "Why not?", &human())
            .unwrap();
        let replied = text(&vault, "essay.md");
        let entries = review_entries(Envelope::split(&replied).review.unwrap());
        assert_eq!(entries[1].replies, ["Why not?"]);

        let rev = vault.accept_review(&path, &rev, "c1", &human()).unwrap();
        // The rev read before the accept is stale now.
        let stale = vault.dismiss_review(&path, &RevHash::of(replied.as_bytes()), "c2", &human());
        assert_eq!(stale.unwrap_err().code(), ErrorCode::StaleRev);
        vault.dismiss_review(&path, &rev, "c2", &human()).unwrap();
        assert_eq!(
            text(&vault, "essay.md"),
            "---\ntitle: T\nwrite_policy: review_only\n---\nGamma beta.\n"
        );
    }

    #[test]
    fn a_review_joins_comments_that_have_text_below_them() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "essay.md", "Alpha beta.\n", "hybrid");
        let path = note("essay.md");
        let first = [annotation("Alpha", None)];
        vault
            .review_note(&path, &rev, ReviewMode::CommentOnly, &first, &agent())
            .unwrap();
        let below = format!("{}\nAdded gamma.\n", text(&vault, "essay.md"));
        let rev = vault.read(&path).unwrap().1;
        let rev = vault
            .save(&path, below.as_bytes(), Some(&rev), &human())
            .unwrap();
        let second = [annotation("gamma", None)];
        let (_, ids) = vault
            .review_note(&path, &rev, ReviewMode::CommentOnly, &second, &agent())
            .unwrap();
        assert_eq!(ids, ["c2"]);
        let now = text(&vault, "essay.md");
        let entries = review_entries(Envelope::split(&now).review.unwrap());
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["c1", "c2"]);
        assert_eq!(now.matches("## Agent Review").count(), 1);
        assert!(now.contains("Added <mark data-c=\"c2\">gamma</mark>."));

        // Text below them again: every answer still finds its comment.
        let rev = vault.read(&path).unwrap().1;
        let below = format!("{now}\nMore.\n");
        let rev = vault
            .save(&path, below.as_bytes(), Some(&rev), &human())
            .unwrap();
        let rev = vault
            .reply_review(&path, &rev, "c1", "Why?", &human())
            .unwrap();
        let rev = vault.dismiss_review(&path, &rev, "c1", &human()).unwrap();
        vault.dismiss_review(&path, &rev, "c2", &human()).unwrap();
        assert!(text(&vault, "essay.md").ends_with("Alpha beta.\n\nAdded gamma.\n\nMore.\n"));
    }
}
