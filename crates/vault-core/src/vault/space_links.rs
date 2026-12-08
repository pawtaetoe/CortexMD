// `[[@space/path]]` links from this vault into a space (docs/06 §5, §6): never resolved
// here, only kept pointing at pages that move inside the space, made when pages move into
// one, and made plain again when its pages come back.

use std::collections::BTreeSet;

use super::{Moved, Vault, renamed_slug, slug_of, with_body};
use crate::error::{Result, VaultError};
use crate::index::links::{plain_space_links, rewrite_links, rewrite_space_links};
use crate::notes::actor::Actor;
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;

impl Vault {
    // Notes linking into the space `space`, by path.
    pub fn notes_linking_space(&self, space: &str) -> Result<Vec<String>> {
        self.indexer.notes_linking_space(space)
    }

    // Points every `[[@space/...]]` link to a page in `moves` (or below it) at where it went,
    // each note in its own compare-and-swap edit, as a move rewrites referrers. Returns the
    // notes left as they were, and why; a note that can't be written holds back no other.
    pub fn rewrite_space_links(
        &mut self,
        space: &str,
        moves: &[Moved],
        actor: &Actor,
    ) -> Result<Vec<(String, VaultError)>> {
        let referrers = self.notes_linking_space(space)?;
        let rename = |link: &str| moved_to(moves, link);
        let rewrite = |text: &str| {
            Ok(with_body(text, |body| {
                rewrite_space_links(body, space, rename)
            }))
        };
        Ok(self.edit_each(referrers, actor, rewrite))
    }

    // Points every plain link to a page in `moves` (or below it), which moved from this
    // vault into the space `space`, at `[[@space/<where it went>]]` (docs/06 §6). Returns
    // the notes left as they were, and why.
    pub fn link_into_space(
        &mut self,
        space: &str,
        moves: &[Moved],
        actor: &Actor,
    ) -> Result<Vec<(String, VaultError)>> {
        let mut referrers = BTreeSet::new();
        for moved in moves {
            referrers.extend(self.indexer.backlinks_under(slug_of(&moved.from))?);
        }
        let rename = |link: &str| moved_to(moves, link).map(|to| format!("@{space}/{to}"));
        let rewrite = |text: &str| Ok(with_body(text, |body| rewrite_links(body, rename)));
        Ok(self.edit_each(referrers, actor, rewrite))
    }

    // Makes every `[[@space/path]]` link a plain link to `under/path`, as the space's pages
    // came back under the page `under` (docs/06 §6, Move Back to Personal). Returns the
    // notes left as they were, and why.
    pub fn unlink_space(
        &mut self,
        space: &str,
        under: &str,
        actor: &Actor,
    ) -> Result<Vec<(String, VaultError)>> {
        let referrers = self.notes_linking_space(space)?;
        let rename = |path: &str| Some(format!("{under}/{path}"));
        let rewrite = |text: &str| {
            Ok(with_body(text, |body| {
                plain_space_links(body, space, rename)
            }))
        };
        Ok(self.edit_each(referrers, actor, rewrite))
    }

    // Rewrites each note in `paths`, each in its own compare-and-swap edit; a note that
    // can't be written holds back no other and is returned with why.
    fn edit_each(
        &mut self,
        paths: impl IntoIterator<Item = String>,
        actor: &Actor,
        rewrite: impl Fn(&str) -> Result<Option<String>>,
    ) -> Vec<(String, VaultError)> {
        let mut skipped = Vec::new();
        for path in paths {
            let edited = VaultPath::parse(&path)
                .and_then(|note| self.edit_retrying(&note, AgentOp::MoveReferrer, actor, &rewrite));
            if let Err(error) = edited {
                skipped.push((path, error));
            }
        }
        skipped
    }
}

// Where the link slug `link` points after `moves`, if at or under a moved page.
fn moved_to(moves: &[Moved], link: &str) -> Option<String> {
    moves
        .iter()
        .find_map(|moved| renamed_slug(link, slug_of(&moved.from), slug_of(&moved.to)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::ActorKind;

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
        let current = vault.read(&path).ok().map(|(_, rev)| rev);
        vault
            .save(&path, text.as_bytes(), current.as_ref(), &me)
            .unwrap();
    }

    fn text(vault: &Vault, path: &str) -> String {
        let (bytes, _) = vault.read(&VaultPath::parse(path).unwrap()).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    fn moved(from: &str, to: &str) -> Moved {
        Moved {
            from: VaultPath::parse(from).unwrap(),
            to: VaultPath::parse(to).unwrap(),
        }
    }

    #[test]
    fn space_links_are_indexed_apart_and_never_resolve_in_the_vault() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "plan.md", "Plan\n");
        put(
            &mut vault,
            "log.md",
            "See [[@team/plan]] and [[@team/a/b|B]].\n`[[@other/x]]`\n",
        );
        put(&mut vault, "other.md", "See [[@other/x]] and [[plan]].\n");

        assert_eq!(vault.notes_linking_space("team").unwrap(), vec!["log.md"]);
        assert_eq!(
            vault.notes_linking_space("other").unwrap(),
            vec!["other.md"]
        );
        assert!(vault.notes_linking_space("nobody").unwrap().is_empty());
        // `[[@team/plan]]` is not a link to this vault's `plan.md`.
        let plan = VaultPath::parse("plan.md").unwrap();
        assert_eq!(vault.indexer.backlinks(&plan).unwrap(), vec!["other.md"]);

        put(&mut vault, "log.md", "No links now.\n");
        assert!(vault.notes_linking_space("team").unwrap().is_empty());
    }

    #[test]
    fn links_to_moved_space_pages_and_their_sub_pages_follow_them() {
        let (_dir, mut vault) = vault();
        let log = "---\ntitle: Log\n---\n[[@team/a]] [[@team/A/b#H|B]] [[@team/c]] [[@else/a]]\n";
        put(&mut vault, "log.md", log);
        put(&mut vault, "other.md", "[[@team/c]]\n");
        let human = Actor::new("me", ActorKind::Human);

        let skipped = vault
            .rewrite_space_links("team", &[moved("a.md", "z/a.md")], &human)
            .unwrap();
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "log.md"),
            "---\ntitle: Log\n---\n[[@team/z/a]] [[@team/z/a/b#H|B]] [[@team/c]] [[@else/a]]\n",
        );
        assert_eq!(text(&vault, "other.md"), "[[@team/c]]\n");
        let log = VaultPath::parse("log.md").unwrap();
        assert_eq!(vault.history(&log).unwrap().len(), 1);
    }

    #[test]
    fn links_to_pages_moved_into_a_space_point_into_it() {
        let (dir, mut vault) = vault();
        let space_root = dir.path().join("space");
        std::fs::create_dir(&space_root).unwrap();
        let mut space = Vault::open(&space_root, &dir.path().join("space-cache")).unwrap();
        put(&mut space, "plan.md", "Taken\n");
        put(&mut vault, "plan.md", "Plan\n");
        put(&mut vault, "plan/step.md", "Step\n");
        put(&mut vault, "other.md", "Other\n");
        let log = "---\ntitle: Log\n---\n[[plan]] [[Plan/step#H|S]] [[other]] [[@team/plan]]\n";
        put(&mut vault, "log.md", log);
        let human = Actor::new("me", ActorKind::Human);
        let rev = vault.read(&VaultPath::parse("plan.md").unwrap()).unwrap().1;
        let plan = VaultPath::parse("plan.md").unwrap();
        let moves = vault
            .move_across(&plan, &rev, &mut space, None, &human)
            .unwrap();

        let skipped = vault.link_into_space("team", &moves, &human).unwrap();
        assert!(skipped.is_empty());
        // The name was taken in the space, so the page is `plan-2` there.
        assert_eq!(
            text(&vault, "log.md"),
            "---\ntitle: Log\n---\n[[@team/plan-2]] [[@team/plan-2/step#H|S]] [[other]] [[@team/plan]]\n",
        );
        assert!(
            vault
                .link_into_space("team", &[], &human)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn links_into_a_space_whose_pages_came_back_are_made_plain() {
        let (_dir, mut vault) = vault();
        put(
            &mut vault,
            "log.md",
            "[[@team/a]] [[@team/a/b#H|B]] [[@else/a]]\n",
        );
        put(&mut vault, "plain.md", "[[a]]\n");
        let human = Actor::new("me", ActorKind::Human);

        let skipped = vault.unlink_space("team", "team-2", &human).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(
            text(&vault, "log.md"),
            "[[team-2/a]] [[team-2/a/b#H|B]] [[@else/a]]\n"
        );
        assert_eq!(text(&vault, "plain.md"), "[[a]]\n");
        assert!(vault.notes_linking_space("team").unwrap().is_empty());
    }

    #[test]
    fn a_note_an_agent_may_not_change_is_skipped() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "locked.md", "[[@team/a]]\n");
        put(
            &mut vault,
            "open.md",
            "---\nwrite_policy: hybrid\n---\n[[@team/a]]\n",
        );
        let agent = Actor::new("me", ActorKind::Agent);

        let skipped = vault
            .rewrite_space_links("team", &[moved("a.md", "b.md")], &agent)
            .unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "locked.md");
        assert!(matches!(skipped[0].1, VaultError::PolicyDenied { .. }));
        assert_eq!(
            text(&vault, "open.md"),
            "---\nwrite_policy: hybrid\n---\n[[@team/b]]\n"
        );
    }
}
