// `[[gh:owner/repo#n]]` issue references in notes (docs/04 §4), read from the index.

use super::{Vault, with_body};
use crate::error::{Result, VaultError};
use crate::index::links::rewrite_gh_links;
use crate::notes::actor::Actor;
use crate::notes::gh_ref::{IssueRef, RepoName};
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;

impl Vault {
    // The issues the note at `path` references, each once, in the order first written.
    pub fn gh_refs_in(&self, path: &VaultPath) -> Result<Vec<IssueRef>> {
        self.indexer.gh_refs_in(path)
    }

    // Repositories any note references, each once, for a host's mirror refresh.
    pub fn gh_repos(&self) -> Result<Vec<RepoName>> {
        self.indexer.gh_repos()
    }

    // Notes referencing `issue`, by path.
    pub fn notes_referencing(&self, issue: &IssueRef) -> Result<Vec<String>> {
        self.indexer.notes_referencing(issue)
    }

    // Points every reference to `old` at `new` (an offline issue given its number), each note
    // in its own compare-and-swap edit, so it syncs like any edit (docs/04 §3). Returns the
    // notes left as they were, and why; a note that can't be written holds back no other.
    pub fn rewrite_gh_ref(
        &mut self,
        old: &IssueRef,
        new: &IssueRef,
        actor: &Actor,
    ) -> Result<Vec<(String, VaultError)>> {
        let mut skipped = Vec::new();
        for path in self.notes_referencing(old)? {
            let rewrite = |text: &str| Ok(with_body(text, |body| rewrite_gh_links(body, old, new)));
            let edited = VaultPath::parse(&path)
                .and_then(|note| self.edit_retrying(&note, AgentOp::MoveReferrer, actor, rewrite));
            if let Err(error) = edited {
                skipped.push((path, error));
            }
        }
        Ok(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::ActorKind;

    const LOCAL: &str = "o/r#local-0f8fad5b-d9cb-469f-a165-70867728950e";

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open(&root, &dir.path().join("cache")).unwrap();
        (dir, vault)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        let me = Actor::new("me", ActorKind::Human);
        vault.save(&path, text.as_bytes(), None, &me).unwrap();
    }

    fn text(vault: &Vault, path: &str) -> String {
        let (bytes, _) = vault.read(&VaultPath::parse(path).unwrap()).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    fn issue(text: &str) -> IssueRef {
        IssueRef::parse(text).unwrap()
    }

    #[test]
    fn lists_a_notes_refs_and_the_notes_referencing_an_issue() {
        let (_dir, mut vault) = vault();
        put(
            &mut vault,
            "plan.md",
            "- [[gh:o/r#2]]\n- [[gh:o/r#1]]\n```\n[[gh:o/r#3]]\n```\n",
        );
        put(&mut vault, "log.md", "Closed [[gh:O/R#1|it]].\n");
        let plan = VaultPath::parse("plan.md").unwrap();
        assert_eq!(
            vault.gh_refs_in(&plan).unwrap(),
            vec![issue("o/r#2"), issue("o/r#1")],
        );
        assert_eq!(
            vault.notes_referencing(&issue("o/r#1")).unwrap(),
            vec!["log.md", "plan.md"],
        );
        assert!(vault.notes_referencing(&issue("o/r#3")).unwrap().is_empty());
        // `O/R` and `o/r` are one repository; refs in code don't count.
        assert_eq!(vault.gh_repos().unwrap().len(), 1);
        assert_eq!(vault.gh_repos().unwrap()[0], issue("o/r#1").repo);
    }

    #[test]
    fn rewrites_refs_with_ordinary_edits_and_keeps_the_rest_of_each_note() {
        let (_dir, mut vault) = vault();
        let plan = format!("---\ntitle: Plan\n---\n- [[gh:{LOCAL}]]\n`[[gh:{LOCAL}]]`\n");
        put(&mut vault, "plan.md", &plan);
        put(
            &mut vault,
            "log.md",
            &format!("See [[gh:{LOCAL}|the task]].\n"),
        );
        let human = Actor::new("me", ActorKind::Human);

        let skipped = vault
            .rewrite_gh_ref(&issue(LOCAL), &issue("o/r#12"), &human)
            .unwrap();
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "plan.md"),
            format!("---\ntitle: Plan\n---\n- [[gh:o/r#12]]\n`[[gh:{LOCAL}]]`\n"),
        );
        assert_eq!(text(&vault, "log.md"), "See [[gh:o/r#12|the task]].\n");
        assert!(vault.notes_referencing(&issue(LOCAL)).unwrap().is_empty());
        assert_eq!(
            vault.notes_referencing(&issue("o/r#12")).unwrap(),
            vec!["log.md", "plan.md"],
        );
        // Each rewrite is a commit with history, as any edit.
        let log = VaultPath::parse("log.md").unwrap();
        assert_eq!(vault.history(&log).unwrap().len(), 1);
    }

    #[test]
    fn a_note_an_agent_may_not_change_is_skipped_and_others_still_rewritten() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "locked.md", &format!("[[gh:{LOCAL}]]\n"));
        put(
            &mut vault,
            "open.md",
            &format!("---\nwrite_policy: hybrid\n---\n[[gh:{LOCAL}]]\n"),
        );
        let agent = Actor::new("me", ActorKind::Agent);

        let skipped = vault
            .rewrite_gh_ref(&issue(LOCAL), &issue("o/r#12"), &agent)
            .unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "locked.md");
        assert!(matches!(skipped[0].1, VaultError::PolicyDenied { .. }));
        assert_eq!(text(&vault, "locked.md"), format!("[[gh:{LOCAL}]]\n"));
        assert_eq!(
            text(&vault, "open.md"),
            "---\nwrite_policy: hybrid\n---\n[[gh:o/r#12]]\n",
        );
    }
}
