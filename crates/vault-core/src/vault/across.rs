// Moving a page between the Local and Server sides (docs/02 §4, Moves Across Sides): the
// page lands whole in the other side's vault in one commit there, then goes to its own
// side's Bin, so restoring it there undoes the move.
use std::collections::{HashMap, HashSet};

use serde_norway::Value;

use super::{Moved, Vault, attachment_name, numbered_paths, renamed_slug, rewrite_body, slug_of};
use super::{sub_page_folder, utf8};
use crate::error::{Result, VaultError};
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::path::{VIEWS_SUFFIX, VaultPath};
use crate::store::hash::RevHash;
use crate::store::writer::{Change, is_free, read_file};

// A page with its sub-pages, their views files, and the files they embed or use as cover, as
// read on one side.
struct Bundle {
    pages: Vec<(VaultPath, Vec<u8>)>,
    views: Vec<(VaultPath, Vec<u8>)>,
    files: Vec<(VaultPath, Vec<u8>)>,
}

// What one side received: each page's move, and every file written with its new rev, so
// it can be taken back whole.
struct Received {
    moves: Vec<Moved>,
    written: Vec<(VaultPath, RevHash)>,
}

impl Vault {
    // Moves the page at `path`, still at `expected`, with its sub-pages, their views files and
    // the attachments they embed or use as cover, into `target` inside `parent` (`None`: its
    // top level).
    // - The page keeps its file name there, with `-2`, `-3`, … if taken; links among the
    //   moved pages follow it.
    // - The copy is one commit in `target`; only then does the page go to this vault's Bin.
    //   If that fails, the copy is taken back, so the page is never on both sides or lost.
    // Returns each page's move, `from` in this vault and `to` in `target`.
    pub fn move_across(
        &mut self,
        path: &VaultPath,
        expected: &RevHash,
        target: &mut Vault,
        parent: Option<&VaultPath>,
        actor: &Actor,
    ) -> Result<Vec<Moved>> {
        let bundle = self.bundle(path, expected)?;
        let received = target.receive(&bundle, slug_of(path), parent, actor)?;
        if let Err(error) = self.bin_page(path, expected, actor) {
            target.take_back(received.written, actor)?;
            return Err(error);
        }
        Ok(received.moves)
    }

    // The page at `path`, if still at `expected`, with what moves along with it.
    fn bundle(&self, path: &VaultPath, expected: &RevHash) -> Result<Bundle> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only notes can move to the other side",
            });
        }
        let current = self.read(path)?.1;
        if &current != expected {
            return Err(VaultError::StaleRev {
                path: path.as_str().to_owned(),
                current,
            });
        }
        let slug = slug_of(path);
        let mut pages = Vec::new();
        let mut views = Vec::new();
        let mut used = Vec::new();
        for page in self.moved_pages(slug, slug)? {
            let bytes = self.read(&page.from)?.0;
            used.extend(self.indexer.embedded_attachments(&page.from)?);
            used.extend(cover_of(&bytes));
            if let Some(file) = page.from.views_file()
                && let Some((bytes, _)) = self.read_if_there(&file)?
            {
                views.push((file, bytes));
            }
            pages.push((page.from, bytes));
        }
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for file in used {
            if !seen.insert(file.clone()) {
                continue;
            }
            // An embed of a file that is gone was broken before the move, and stays so.
            match read_file(&self.root, &file) {
                Ok((bytes, _)) => files.push((file, bytes)),
                Err(VaultError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(Bundle {
            pages,
            views,
            files,
        })
    }

    // Writes `bundle`, read from `from_slug` on the other side, inside `parent` in one commit.
    fn receive(
        &mut self,
        bundle: &Bundle,
        from_slug: &str,
        parent: Option<&VaultPath>,
        actor: &Actor,
    ) -> Result<Received> {
        let folder = match parent {
            Some(parent) => {
                let folder = sub_page_folder(parent)?;
                if is_free(&self.root, parent)? {
                    return Err(VaultError::NotFound(parent.as_str().to_owned()));
                }
                folder
            }
            None => "",
        };
        let name = from_slug.rsplit('/').next().unwrap_or(from_slug);
        let own_views = format!("{from_slug}{VIEWS_SUFFIX}");
        let has_views = bundle
            .views
            .iter()
            .any(|(file, _)| file.as_str() == own_views);
        let mut to = None;
        for candidate in numbered_paths(folder, name.to_owned()) {
            let candidate = candidate?;
            // A views file left there without its page is kept.
            let views_free = match candidate.views_file().filter(|_| has_views) {
                Some(file) => is_free(&self.root, &file)?,
                None => true,
            };
            if views_free
                && is_free(&self.root, &candidate)?
                && !self.has_folder(slug_of(&candidate))?
            {
                to = Some(candidate);
                break;
            }
        }
        let to = to.ok_or_else(|| VaultError::AlreadyExists(format!("{folder}/{name}")))?;
        let to_slug = slug_of(&to).to_owned();

        let mut changes = Vec::new();
        let mut renamed_files = HashMap::new();
        for (path, bytes) in &bundle.files {
            let (slot, is_new) = self.file_slot(path, bytes)?;
            if slot != *path {
                renamed_files.insert(attachment_name(path), attachment_name(&slot).to_owned());
            }
            if is_new {
                changes.push(Change::Write {
                    path: slot,
                    bytes: bytes.clone(),
                    expected: None,
                    op: None,
                });
            }
        }
        // Where a page or views file read under `from_slug` lands.
        let landing = |from: &VaultPath| {
            let rest = &from.as_str()[from_slug.len()..];
            VaultPath::parse(&format!("{to_slug}{rest}"))
        };
        for (from, bytes) in &bundle.views {
            changes.push(Change::Write {
                path: landing(from)?,
                bytes: bytes.clone(),
                expected: None,
                op: None,
            });
        }
        let rename = |slug: &str| renamed_slug(slug, from_slug, &to_slug);
        let mut moves = Vec::new();
        for (from, bytes) in &bundle.pages {
            let page = landing(from)?;
            let bytes = match utf8(bytes) {
                Ok(text) => {
                    let mut text = rewrite_body(text, rename).unwrap_or_else(|| text.to_owned());
                    for (old, new) in &renamed_files {
                        text = text.replace(old, new);
                    }
                    text.into_bytes()
                }
                Err(_) => bytes.clone(),
            };
            changes.push(Change::Write {
                path: page.clone(),
                bytes,
                expected: None,
                op: None,
            });
            moves.push(Moved {
                from: from.clone(),
                to: page,
            });
        }
        let paths: Vec<VaultPath> = changes.iter().map(|change| change.path().clone()).collect();
        let revs = self.commit(changes, actor)?;
        let written = paths
            .into_iter()
            .zip(revs)
            .filter_map(|(path, rev)| Some((path, rev?)))
            .collect();
        Ok(Received { moves, written })
    }

    // Where a file from the other side goes here, and whether it must be written: its own
    // name unless other bytes hold it, then the slot an import of these bytes would use.
    fn file_slot(&self, path: &VaultPath, bytes: &[u8]) -> Result<(VaultPath, bool)> {
        match read_file(&self.root, path) {
            Ok((_, rev)) if rev == RevHash::of(bytes) => Ok((path.clone(), false)),
            Ok(_) => self.attachment_slot(bytes, Some(attachment_name(path))),
            Err(VaultError::NotFound(_)) => Ok((path.clone(), true)),
            Err(error) => Err(error),
        }
    }

    // Removes what `receive` wrote, in one commit.
    fn take_back(&mut self, written: Vec<(VaultPath, RevHash)>, actor: &Actor) -> Result<()> {
        let changes = written
            .into_iter()
            .map(|(path, expected)| Change::Delete {
                path,
                expected,
                op: None,
            })
            .collect();
        self.commit(changes, actor).map(drop)
    }
}

// The attachment a page's frontmatter `cover` names, if it names one.
fn cover_of(bytes: &[u8]) -> Option<VaultPath> {
    let text = std::str::from_utf8(bytes).ok()?;
    let properties = Envelope::split(text).frontmatter_map()?;
    let Some(Value::String(name)) = properties.get("cover") else {
        return None;
    };
    let path = VaultPath::parse(&format!(".attachments/{name}")).ok()?;
    (path.segments().count() == 2).then_some(path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::TextExtractor;
    use crate::notes::actor::ActorKind;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    fn open(root: &Path) -> Vault {
        let mut cache = root.as_os_str().to_owned();
        cache.push("-index");
        Vault::open_with(root, TextExtractor::InProcess, Path::new(&cache)).unwrap()
    }

    // Two sides, as two vault folders.
    fn sides() -> (tempfile::TempDir, Vault, Vault) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("local")).unwrap();
        fs::create_dir(dir.path().join("server")).unwrap();
        let local = open(&dir.path().join("local"));
        let server = open(&dir.path().join("server"));
        (dir, local, server)
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn me() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) -> RevHash {
        vault
            .save(&note(path), text.as_bytes(), None, &me())
            .unwrap()
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&note(path)).unwrap().0).unwrap()
    }

    fn exists(vault: &Vault, path: &str) -> bool {
        !is_free(vault.root(), &note(path)).unwrap()
    }

    // A plan with a step inside it, the step embedding an image; returns the plan's rev and
    // the image's file name.
    fn plan(vault: &mut Vault) -> (RevHash, String) {
        put(
            vault,
            "plan.md",
            "---\ntitle: Plan\n---\nSee [[plan/step]].\n",
        );
        let step = put(vault, "plan/step.md", "---\ntitle: Step\n---\nDo it.\n");
        let image = vault
            .import_attachment(&note("plan/step.md"), &step, (PNG, None), None, &me())
            .unwrap();
        let rev = vault.read(&note("plan.md")).unwrap().1;
        (rev, attachment_name(&image.path).to_owned())
    }

    #[test]
    fn a_page_moves_with_its_sub_pages_and_their_files_and_lands_in_the_bin() {
        let (_dir, mut local, mut server) = sides();
        let (rev, image) = plan(&mut local);
        // The name is taken on the server, so the page and its links are numbered.
        put(&mut server, "plan.md", "Theirs\n");

        let moves = local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap();
        let landed: Vec<(&str, &str)> = moves
            .iter()
            .map(|moved| (moved.from.as_str(), moved.to.as_str()))
            .collect();
        assert_eq!(
            landed,
            [("plan.md", "plan-2.md"), ("plan/step.md", "plan-2/step.md")]
        );
        assert_eq!(
            text(&server, "plan-2.md"),
            "---\ntitle: Plan\n---\nSee [[plan-2/step]].\n"
        );
        assert!(text(&server, "plan-2/step.md").contains(&format!("![[{image}]]")));
        let file = note(&format!(".attachments/{image}"));
        assert_eq!(server.read(&file).unwrap().0, PNG);
        assert_eq!(text(&server, "plan.md"), "Theirs\n");

        // The source went to its own Bin, from where it comes back whole.
        assert!(!exists(&local, "plan.md") && !exists(&local, "plan/step.md"));
        let bin = local.bin_entries().unwrap();
        assert_eq!(bin.len(), 1);
        assert_eq!(bin[0].pages.len(), 2);
        local.restore_binned(bin[0].batch, &me()).unwrap();
        assert!(exists(&local, "plan/step.md"));
    }

    #[test]
    fn a_page_moves_inside_a_page_on_the_other_side_with_its_cover() {
        let (_dir, mut local, mut server) = sides();
        let rev = put(&mut server, "trip.md", "---\ntitle: Trip\n---\nGo.\n");
        let (cover, rev) = server
            .set_cover(&note("trip.md"), &rev, (PNG, Some("Beach.png")), &me())
            .unwrap();
        put(&mut local, "home.md", "Home\n");

        let moves = server
            .move_across(
                &note("trip.md"),
                &rev,
                &mut local,
                Some(&note("home.md")),
                &me(),
            )
            .unwrap();
        assert_eq!(moves[0].to, note("home/trip.md"));
        assert!(text(&local, "home/trip.md").contains(attachment_name(&cover)));
        assert_eq!(local.read(&cover).unwrap().0, PNG);
        assert!(!exists(&server, "trip.md"));
    }

    const VIEWS: &str = "properties:\n- name: Priority\n  type: text\nviews:\n- name: Board\n";
    const STEP_VIEWS: &str = "views:\n- name: Steps\n";

    // `plan`, its page and step each with a views file; returns the plan's rev.
    fn plan_with_views(vault: &mut Vault) -> RevHash {
        let (rev, _) = plan(vault);
        put(vault, "plan.views.yaml", VIEWS);
        put(vault, "plan/step.views.yaml", STEP_VIEWS);
        rev
    }

    #[test]
    fn a_page_and_its_sub_pages_take_their_views_files_along() {
        let (_dir, mut local, mut server) = sides();
        let rev = plan_with_views(&mut local);
        put(&mut server, "plan.md", "Theirs\n");
        put(&mut server, "plan.views.yaml", "views:\n- name: Theirs\n");

        let moves = local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap();
        // Only pages count as moved.
        assert_eq!(moves.len(), 2);
        assert_eq!(text(&server, "plan-2.views.yaml"), VIEWS);
        assert_eq!(text(&server, "plan-2/step.views.yaml"), STEP_VIEWS);
        assert_eq!(text(&server, "plan.views.yaml"), "views:\n- name: Theirs\n");
        assert!(!exists(&local, "plan.views.yaml"));
        assert!(!exists(&local, "plan/step.views.yaml"));

        let batch = local.bin_entries().unwrap()[0].batch;
        local.restore_binned(batch, &me()).unwrap();
        assert_eq!(text(&local, "plan.views.yaml"), VIEWS);
    }

    #[test]
    fn a_views_file_left_without_its_page_is_not_replaced() {
        let (_dir, mut local, mut server) = sides();
        let rev = plan_with_views(&mut local);
        put(&mut server, "Plan.views.yaml", "views:\n- name: Left\n");

        local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap();
        assert_eq!(text(&server, "plan-2.views.yaml"), VIEWS);
        assert_eq!(text(&server, "Plan.views.yaml"), "views:\n- name: Left\n");
    }

    #[test]
    fn a_file_name_held_by_other_bytes_is_renamed_in_the_moved_pages() {
        let (_dir, mut local, mut server) = sides();
        let (rev, image) = plan(&mut local);
        let taken = note(&format!(".attachments/{image}"));
        server
            .commit(
                vec![Change::Write {
                    path: taken.clone(),
                    bytes: b"\x89PNG\r\n\x1a\nother".to_vec(),
                    expected: None,
                    op: None,
                }],
                &me(),
            )
            .unwrap();

        local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap();
        let step = text(&server, "plan/step.md");
        assert!(!step.contains(&format!("![[{image}]]")));
        let stem = image.strip_suffix(".png").unwrap();
        let renamed = format!("{stem}-2.png");
        assert!(step.contains(&format!("![[{renamed}]]")));
        assert_eq!(
            server
                .read(&note(&format!(".attachments/{renamed}")))
                .unwrap()
                .0,
            PNG
        );
    }

    // Undo restores the source and bins the moved page, which has what was written since.
    #[test]
    fn undoing_a_move_leaves_later_edits_in_the_targets_bin() {
        let (_dir, mut local, mut server) = sides();
        let path = note("plan.md");
        let rev = put(&mut local, "plan.md", "Plan\n");
        local
            .move_across(&path, &rev, &mut server, None, &me())
            .unwrap();
        let moved = server.read(&path).unwrap().1;
        let edited = server
            .save(&path, b"Plan and more\n", Some(&moved), &me())
            .unwrap();

        let source = local.bin_entries().unwrap()[0].batch;
        local.restore_binned(source, &me()).unwrap();
        server.bin_page(&path, &edited, &me()).unwrap();
        assert_eq!(text(&local, "plan.md"), "Plan\n");
        assert!(!exists(&server, "plan.md"));

        let copy = server.bin_entries().unwrap()[0].batch;
        server.restore_binned(copy, &me()).unwrap();
        assert_eq!(text(&server, "plan.md"), "Plan and more\n");
    }

    #[test]
    fn a_page_changed_since_it_was_read_moves_nowhere() {
        let (_dir, mut local, mut server) = sides();
        let (rev, _) = plan(&mut local);
        local
            .save(&note("plan.md"), b"Edited\n", Some(&rev), &me())
            .unwrap();
        let error = local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap_err();
        assert!(matches!(error, VaultError::StaleRev { .. }));
        assert!(server.notes().unwrap().is_empty());
        assert!(exists(&local, "plan/step.md"));
    }

    #[test]
    fn a_copy_the_other_side_refuses_leaves_the_source_as_it_was() {
        let (dir, mut local, server) = sides();
        let (rev, _) = plan(&mut local);
        // A server copy made by a newer CortexMD opens read-only.
        drop(server);
        let root = dir.path().join("server");
        fs::write(root.join(".cortex/vault.json"), "{ \"format\": 99 }").unwrap();
        let mut server = open(&root);

        let error = local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap_err();
        assert!(matches!(error, VaultError::ReadOnly));
        assert!(exists(&local, "plan.md") && exists(&local, "plan/step.md"));
        assert!(local.bin_entries().unwrap().is_empty());
    }

    #[test]
    fn a_source_that_cant_be_binned_takes_the_copy_back() {
        let (dir, mut local, mut server) = sides();
        let (rev, image) = plan(&mut local);
        put(&mut local, "plan.views.yaml", VIEWS);
        drop(local);
        let root = dir.path().join("local");
        fs::write(root.join(".cortex/vault.json"), "{ \"format\": 99 }").unwrap();
        let mut local = open(&root);

        let error = local
            .move_across(&note("plan.md"), &rev, &mut server, None, &me())
            .unwrap_err();
        assert!(matches!(error, VaultError::ReadOnly));
        assert!(!exists(&server, "plan.md") && !exists(&server, "plan/step.md"));
        assert!(!exists(&server, &format!(".attachments/{image}")));
        assert!(!exists(&server, "plan.views.yaml"));
        assert!(server.notes().unwrap().is_empty());
        assert!(exists(&local, "plan/step.md") && exists(&local, "plan.views.yaml"));
    }
}
