// What page shares need of the owner's vault (docs/06 §10): page ids, a share root's files
// and attachments, and comment threads, seen through a guest's projection when given.
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{ConflictOriginals, Moved, Vault, is_conflict_copy, rewrite_body, slug_of};
use crate::error::{Result, VaultError};
use crate::notes::actor::Actor;
use crate::notes::envelope::{Envelope, check_member_keys, page_id, with_page_id};
use crate::notes::path::{VaultPath, fold};
use crate::notes::projection::{Projection, ShareScope, frontmatter_attachments};
use crate::notes::review::{self, CommentDeletion, Place, Thread};
use crate::notes::rewrite::LinkCheck;
use crate::store::hash::RevHash;
use crate::store::writer::Change;
use crate::sync::protocol::Pushed;

// Passed checks of guests' links kept: more than are ever between a check and its save.
const MAX_CHECKED: usize = 64;

// Hex digits of a page id.
const PAGE_ID_LEN: usize = 12;
const ATTACHMENTS_DIR: &str = ".attachments/";

// A note of a share root: its path as the guest sees it and in the owner's vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    pub guest: String,
    pub owner: VaultPath,
}

// A comment operation (docs/01 §4) by one writer. `Delete` names the comment by its id, never
// its place in the thread, which moves as others delete theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentOp {
    // `place`: where on the page the quote was selected, for one shown more than once.
    Start {
        quote: String,
        place: Option<Place>,
        text: String,
    },
    Reply {
        thread: String,
        text: String,
    },
    Delete {
        thread: String,
        comment: String,
    },
    Resolve {
        thread: String,
    },
}

// What a comment operation left: the thread (`None` once it is gone, as after deleting a
// comment already gone), or a refusal to delete another writer's comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Commented {
    Thread(Option<Thread>),
    NotYours,
}

impl Vault {
    // The notes holding page id `id`, by path; conflict copies never count.
    pub fn pages_with_id(&self, id: &str) -> Result<Vec<VaultPath>> {
        self.indexer
            .pages_with_id(id)?
            .iter()
            .map(|path| VaultPath::parse(path))
            .collect()
    }

    // The page id of note `path`, written into its frontmatter first if it has none.
    pub fn assign_page_id(&mut self, path: &VaultPath, actor: &Actor) -> Result<String> {
        let (text, rev) = self.read_text(path)?;
        if let Some(id) = page_id(&text) {
            return Ok(id);
        }
        let id = new_page_id(self.root().display().to_string() + path.as_str());
        let stamped = with_page_id(&text, &id)?;
        self.save(path, stamped.as_bytes(), Some(&rev), actor)?;
        Ok(id)
    }

    // The page ids of the pages in Bin batch `batch`, as they were binned.
    pub fn binned_page_ids(&self, batch: i64) -> Result<Vec<String>> {
        let entry = self
            .writer()?
            .bin()?
            .into_iter()
            .find(|entry| entry.batch == batch)
            .ok_or_else(|| VaultError::NotFound("that page is no longer in the Bin".to_owned()))?;
        let mut ids = Vec::new();
        for page in &entry.pages {
            let bytes = self.writer()?.history_version(&page.hash)?;
            ids.extend(page_id(&String::from_utf8_lossy(&bytes)));
        }
        Ok(ids)
    }

    // The notes in a share root's namespace, by path.
    pub fn shared_notes(&self, scope: &ShareScope) -> Result<Vec<SharedFile>> {
        let mut files = Vec::new();
        for path in self.indexer.notes_with_prefix(&scope.owner_prefix())? {
            if let Some(guest) = scope.to_guest(&path) {
                files.push(SharedFile {
                    guest,
                    owner: VaultPath::parse(&path)?,
                });
            }
        }
        Ok(files)
    }

    // File names (`<id>.<ext>`) of the attachments the namespace's notes embed or name as
    // their cover or icon.
    pub fn shared_embeds(&self, scope: &ShareScope) -> Result<HashSet<String>> {
        let mut names: HashSet<String> = self
            .indexer
            .embeds_with_prefix(&scope.owner_prefix())?
            .into_iter()
            .filter(|(note, _)| scope.to_guest(note).is_some())
            .filter_map(|(_, file)| Some(file.strip_prefix(ATTACHMENTS_DIR)?.to_owned()))
            .collect();
        for file in self.shared_notes(scope)? {
            let text = match self.read_text(&file.owner) {
                Err(VaultError::NotFound(_)) => continue,
                result => result?.0,
            };
            names.extend(
                frontmatter_attachments(&text)
                    .into_iter()
                    .map(str::to_owned),
            );
        }
        Ok(names)
    }

    // Applies `op` by `writer` to note `path` in one compare-and-swap write. With `view`, the
    // operation works on the projected text, which is mapped back before it is stored, so a
    // quote can only match what the guest sees.
    pub fn comment(
        &mut self,
        path: &VaultPath,
        op: &CommentOp,
        writer: &str,
        view: Option<&Projection>,
        actor: &Actor,
    ) -> Result<Commented> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only notes take comments",
            });
        }
        let (text, rev) = self.read_text(path)?;
        let text = review::block_last(&text).into_owned();
        let seen = match view {
            Some(view) => view.project(&text),
            None => text.clone(),
        };
        // Errors name the page as whoever asked sees it.
        let shown = view.and_then(|view| view.scope.to_guest(path.as_str()));
        let at = shown.as_deref().unwrap_or(path.as_str());
        let (changed, id) = match op {
            CommentOp::Start { quote, place, text } => {
                review::start_thread(at, &seen, (quote, *place), writer, text)?
            }
            CommentOp::Reply { thread, text } => (
                review::reply_as(at, &seen, thread, writer, text)?,
                thread.clone(),
            ),
            CommentOp::Delete { thread, comment } => {
                match review::delete_comment(at, &seen, thread, comment, writer)? {
                    CommentDeletion::Deleted(changed) => (changed, thread.clone()),
                    CommentDeletion::Gone => {
                        return Ok(Commented::Thread(review::thread(&seen, thread)));
                    }
                    CommentDeletion::NotYours => return Ok(Commented::NotYours),
                }
            }
            CommentOp::Resolve { thread } => {
                (review::dismiss_comment(at, &seen, thread)?, thread.clone())
            }
        };
        let stored = match view {
            Some(view) => view.unproject(&changed, &[&text])?,
            None => changed.clone(),
        };
        if let Some(view) = view {
            check_member_keys(path, &stored, &text).map_err(|error| error.naming(at))?;
            self.check_links(view, at, &changed, &stored, &[&text])?;
        }
        self.save(path, stored.as_bytes(), Some(&rev), actor)?;
        Ok(Commented::Thread(review::thread(&changed, &id)))
    }

    // Whether a guest's text `sent`, mapped back to `stored` through the texts `known` they were
    // served, may be stored at their path `at`: refuses one whose hidden links the owner's next
    // edit would turn into text they can read. `LinksUnchecked` holds the check when it was not
    // run yet. It takes too long for the vault's thread, so the caller runs it elsewhere, tells
    // `links_passed` and does the whole work again.
    pub fn check_links(
        &self,
        view: &Projection,
        at: &str,
        sent: &str,
        stored: &str,
        known: &[&str],
    ) -> Result<()> {
        match LinkCheck::of(view, at, sent, stored, known)? {
            Some(check) if !self.checked.contains(&check.id()) => {
                Err(VaultError::LinksUnchecked(Box::new(check)))
            }
            _ => Ok(()),
        }
    }

    // Lets the text of the check named `id` be stored from now on.
    pub fn links_passed(&mut self, id: RevHash) {
        if self.checked.len() == MAX_CHECKED {
            self.checked.pop_front();
        }
        self.checked.push_back(id);
    }

    // Thread `id` of note `path` as whoever asked sees it (projected with `view`), if open.
    pub fn comment_thread(
        &self,
        path: &VaultPath,
        id: &str,
        view: Option<&Projection>,
    ) -> Result<Option<Thread>> {
        let (text, _) = self.read_text(path)?;
        let text = review::block_last(&text);
        let seen = match view {
            Some(view) => view.project(&text),
            None => text.into_owned(),
        };
        Ok(review::thread(&seen, id))
    }

    // Flags note `path` as written through a public link, giving it a page id first if it
    // has none (docs/06 §10, Outside Text). One whose frontmatter can't hold an id is flagged
    // by its path, never the same as an id: paths end in `.md`. So is one whose frontmatter was
    // left open, as an id above it would keep it from ever being closed.
    pub fn mark_external(&mut self, path: &VaultPath, actor: &Actor) -> Result<()> {
        let (text, _) = self.read_text(path)?;
        if let (false, Some(id)) = (
            Envelope::split(&text).has_unreadable_frontmatter(),
            page_id(&text),
        ) {
            return self.writer_mut()?.mark_external(&id);
        }
        // Flagged by path first, so its version without an id is flagged if restored.
        let flagged = self.writer()?.is_external(path.as_str())?;
        self.writer_mut()?.mark_external(path.as_str())?;
        if Envelope::split(&text).has_unreadable_frontmatter() {
            return Ok(());
        }
        let id = match self.assign_page_id(path, actor) {
            Err(VaultError::FrontmatterInvalid) => return Ok(()),
            result => result?,
        };
        let writer = self.writer_mut()?;
        writer.mark_external(&id)?;
        match flagged {
            true => Ok(()),
            false => writer.unmark_external(path.as_str()),
        }
    }

    // Flags note `path` by its path if it is flagged, ahead of a move that drops its page id.
    pub(crate) fn flag_by_path(&mut self, path: &VaultPath) -> Result<()> {
        self.flag_copy(path, path)
    }

    // Flags `copy` by its path if note `path` is flagged, or was when it went.
    pub(crate) fn flag_copy(&mut self, path: &VaultPath, copy: &VaultPath) -> Result<()> {
        match self.is_or_was_external(path)? {
            true => self.writer_mut()?.mark_external(copy.as_str()),
            false => Ok(()),
        }
    }

    // Flags the conflict copy `copy`, which a client pushed, if the note it is of is flagged.
    pub(crate) fn flag_pushed_copy(&mut self, copy: &VaultPath) -> Result<()> {
        if !is_conflict_copy(copy) {
            return Ok(());
        }
        let live = self.notes()?.into_iter().map(|note| note.path);
        let paths: Vec<_> = live
            .chain(self.writer()?.past_paths()?)
            .filter_map(|path| VaultPath::parse(&path).ok())
            .collect();
        match ConflictOriginals::new(&paths).of(copy) {
            Some(original) => self.flag_copy(original, copy),
            None => Ok(()),
        }
    }

    fn is_or_was_external(&self, path: &VaultPath) -> Result<bool> {
        match self.is_external(path) {
            Err(VaultError::NotFound(_)) => {}
            result => return result,
        }
        let writer = self.writer()?;
        let Some(last) = writer.history(path)?.into_iter().next() else {
            return Ok(false);
        };
        if writer.was_external(path, &last.hash)? {
            return Ok(true);
        }
        match page_id(&String::from_utf8_lossy(
            &writer.history_version(&last.hash)?,
        )) {
            Some(id) => writer.is_external(&id),
            None => Ok(false),
        }
    }

    // Whether note `path` has versions saved through a public link; never for an
    // attachment, or in a read-only vault, which has no record of them.
    pub fn is_external(&self, path: &VaultPath) -> Result<bool> {
        let Ok(writer) = self.writer() else {
            return Ok(false);
        };
        if !path.is_note() {
            return Ok(false);
        }
        if writer.is_external(path.as_str())? {
            return Ok(true);
        }
        // Text in another encoding still answers, as a conflict copy may be made of it.
        match page_id(&String::from_utf8_lossy(&self.read(path)?.0)) {
            Some(id) => writer.is_external(&id),
            None => Ok(false),
        }
    }

    // A guest's sync move of one note that also rewrites the links to it in the referrers
    // `hidden` picks (those the guest can't see, so can't mend), in the same commit, so the
    // owner's links never break (docs/06 §10, Moves by Guests).
    pub fn sync_move_rewriting(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        hidden: impl Fn(&str) -> bool,
        actor: &Actor,
    ) -> Result<Pushed> {
        let (from_slug, to_slug) = (slug_of(from).to_owned(), slug_of(to).to_owned());
        let moved = [Moved {
            from: from.clone(),
            to: to.clone(),
        }];
        let mut rewrites = Vec::new();
        for referrer in self.referrers(&moved)? {
            if !hidden(referrer.as_str()) {
                continue;
            }
            let (text, rev) = self.read_text(&referrer)?;
            // Only this note's own links: its sub-pages move, and are followed, on their own.
            let rename = |slug: &str| (fold(slug) == fold(&from_slug)).then(|| to_slug.clone());
            if let Some(rewritten) = rewrite_body(&text, rename) {
                rewrites.push(Change::Write {
                    path: referrer,
                    bytes: rewritten.into_bytes(),
                    expected: Some(rev),
                    op: None,
                });
            }
        }
        self.sync_move_with(from, to, rewrites, actor)
    }
}

// A fresh page id: hex of a hash of where it is made and when.
fn new_page_id(place: String) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let seed = format!("{place}:{nanos}:{}", std::process::id());
    RevHash::of(seed.as_bytes()).as_str()[..PAGE_ID_LEN].to_owned()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::*;
    use crate::EditorSave;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::notes::actor::ActorKind;
    use crate::notes::envelope::{keep_member_keys, reopen_frontmatter};
    use crate::notes::policy::WritePolicy;
    use crate::notes::rewrite::tests::checked;

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index-cache");
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        (dir, vault)
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        let current = vault.read(&path).ok().map(|(_, rev)| rev);
        vault
            .save(&path, text.as_bytes(), current.as_ref(), &human())
            .unwrap();
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&VaultPath::parse(path).unwrap()).unwrap().0).unwrap()
    }

    // A page left open, so flagged by its path, linking to page `to`.
    fn left_open(to: &str) -> String {
        format!("---\ntitle: T\n\nSee [[{to}]].\n")
    }

    // Puts a left-open page at each path and flags it as outside text.
    fn put_flagged(vault: &mut Vault, paths: &[&str]) {
        for path in paths {
            put(vault, path, &left_open("a"));
            vault.mark_external(&at(path), &human()).unwrap();
            assert_eq!(text(vault, path), left_open("a"));
        }
    }

    fn at(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn rev(vault: &Vault, path: &str) -> RevHash {
        vault.read(&at(path)).unwrap().1
    }

    fn flagged(vault: &Vault, path: &str) -> bool {
        vault.is_external(&at(path)).unwrap()
    }

    #[test]
    fn outside_text_is_still_flagged_once_restored_from_the_bin_under_a_new_name() {
        let (_dir, mut vault) = setup();
        put_flagged(&mut vault, &["a.md", "a/kid.md"]);
        put(&mut vault, "a/own.md", &left_open("a/kid"));
        let binned = rev(&vault, "a.md");
        vault.bin_page(&at("a.md"), &binned, &human()).unwrap();
        // A new page at the old path is the owner's own.
        put(&mut vault, "a.md", "Mine\n");
        assert!(!flagged(&vault, "a.md"));

        let batch = vault.writer().unwrap().bin().unwrap()[0].batch;
        let to = vault.restore_binned(batch, &human()).unwrap();
        assert_eq!(to.as_str(), "a-2.md");
        // Its links now name the new place, so the text is not the one binned.
        assert_eq!(text(&vault, "a-2.md"), left_open("a-2"));
        assert!(flagged(&vault, "a-2.md"));
        assert!(flagged(&vault, "a-2/kid.md"));
        assert!(!flagged(&vault, "a-2/own.md"));
        assert!(!flagged(&vault, "a.md"));
    }

    #[test]
    fn outside_text_is_still_flagged_once_its_deleted_version_is_restored() {
        let (_dir, mut vault) = setup();
        put_flagged(&mut vault, &["a.md"]);
        let version = rev(&vault, "a.md");
        vault.bin_page(&at("a.md"), &version, &human()).unwrap();
        vault
            .restore(&at("a.md"), &version, None, &human())
            .unwrap();
        assert!(flagged(&vault, "a.md"));
    }

    #[test]
    fn outside_text_is_still_flagged_once_its_folder_is_renamed() {
        let (_dir, mut vault) = setup();
        put_flagged(&mut vault, &["a.md", "a/kid.md"]);
        for (from, to) in [("a", "b"), ("b", "B")] {
            let (old, new) = (format!("{from}.md"), format!("{to}.md"));
            let current = rev(&vault, &old);
            vault
                .move_note(&at(&old), &at(&new), &current, &human())
                .unwrap();
            assert!(flagged(&vault, &new));
            assert!(flagged(&vault, &format!("{to}/kid.md")));
        }
        for path in ["a.md", "a/kid.md"] {
            put(&mut vault, path, "Mine\n");
            assert!(!flagged(&vault, path), "{path}");
        }
    }

    #[test]
    fn outside_text_is_still_flagged_after_another_app_moves_it() {
        for old_seen_first in [true, false] {
            let (_dir, mut vault) = setup();
            put_flagged(&mut vault, &["a.md"]);
            let (from, to) = (vault.file_path(&at("a.md")), vault.file_path(&at("b.md")));
            std::fs::rename(from, to).unwrap();
            let mut seen = ["a.md".to_owned(), "b.md".to_owned()];
            if !old_seen_first {
                seen.reverse();
            }
            for path in seen {
                vault.adopt_external(&[path], "me").unwrap();
            }
            assert!(flagged(&vault, "b.md"), "{old_seen_first}");
            put(&mut vault, "a.md", "Mine\n");
            assert!(!flagged(&vault, "a.md"), "{old_seen_first}");
        }
    }

    #[test]
    fn outside_text_is_still_flagged_after_a_synced_move_or_a_push_over_its_delete() {
        let (_dir, mut vault) = setup();
        vault.serve_sync().unwrap();
        put_flagged(&mut vault, &["a.md"]);
        vault.sync_move(&at("a.md"), &at("b.md"), &human()).unwrap();
        assert!(flagged(&vault, "b.md"));
        put(&mut vault, "a.md", "Mine\n");
        assert!(!flagged(&vault, "a.md"));

        // Deleted here, while edited on a device that had it.
        let base = rev(&vault, "b.md");
        vault.sync_delete(&at("b.md"), &base, &human()).unwrap();
        let edited = text(&vault, "a.md") + &left_open("c");
        vault
            .sync_push(&at("b.md"), edited.as_bytes(), Some(&base), &human())
            .unwrap();
        assert!(flagged(&vault, "b.md"));
    }

    #[test]
    fn a_page_with_the_same_text_as_a_flagged_one_is_not_flagged() {
        let (_dir, mut vault) = setup();
        put_flagged(&mut vault, &["a.md", "b.md", "c.md"]);
        put(&mut vault, "own.md", &left_open("a"));
        let current = rev(&vault, "a.md");
        vault.bin_page(&at("a.md"), &current, &human()).unwrap();
        let current = rev(&vault, "b.md");
        vault
            .move_note(&at("b.md"), &at("moved.md"), &current, &human())
            .unwrap();
        std::fs::remove_file(vault.file_path(&at("c.md"))).unwrap();
        vault.adopt_external(&["c.md".to_owned()], "me").unwrap();
        put(&mut vault, "later.md", &left_open("a"));
        assert!(flagged(&vault, "moved.md"));
        assert!(!flagged(&vault, "own.md"));
        assert!(!flagged(&vault, "later.md"));
    }

    #[test]
    fn a_first_outside_version_is_still_flagged_once_restored() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "a.md", "Mine\n");
        let own = rev(&vault, "a.md");
        vault
            .save(&at("a.md"), b"Theirs\n", Some(&own), &human())
            .unwrap();
        let theirs = rev(&vault, "a.md");
        vault.mark_external(&at("a.md"), &human()).unwrap();

        for (version, outside) in [(&own, false), (&theirs, true)] {
            let current = rev(&vault, "a.md");
            vault
                .restore(&at("a.md"), version, Some(&current), &human())
                .unwrap();
            assert_eq!(flagged(&vault, "a.md"), outside);
        }
    }

    #[test]
    fn a_conflict_copy_of_outside_text_is_flagged() {
        for theirs in ["Theirs\n".to_owned(), left_open("c")] {
            let (_dir, mut vault) = setup();
            vault.serve_sync().unwrap();
            put(&mut vault, "a.md", &theirs);
            put(&mut vault, "own.md", "Mine\n");
            vault.mark_external(&at("a.md"), &human()).unwrap();
            let (base, base_rev) = vault.read(&at("a.md")).unwrap();
            let base = String::from_utf8(base).unwrap();
            let edited = |with: &str| base.trim_end().to_owned() + with;
            vault
                .save(
                    &at("a.md"),
                    edited(" one\n").as_bytes(),
                    Some(&base_rev),
                    &human(),
                )
                .unwrap();

            // As an open editor and as a device push it, while the page is there and once it went.
            for (gone, device) in [(false, "d1"), (true, "d2")] {
                if gone {
                    let current = rev(&vault, "a.md");
                    vault.sync_delete(&at("a.md"), &current, &human()).unwrap();
                }
                let saved = vault
                    .save_editor(
                        &at("a.md"),
                        (base.as_bytes(), &base_rev),
                        edited(" two\n").as_bytes(),
                        device,
                        &human(),
                    )
                    .unwrap();
                let (EditorSave::Conflict { copy, .. } | EditorSave::Deleted { copy }) = saved
                else {
                    panic!("saved over a newer version");
                };
                assert!(flagged(&vault, copy.as_str()), "{copy:?}");

                let pushed = format!("a.conflict-pushed-{device}.md");
                vault
                    .sync_push(&at(&pushed), b"Two\n", None, &human())
                    .unwrap();
                assert!(flagged(&vault, &pushed), "{pushed}");
            }
            vault
                .sync_push(&at("own.conflict-d1.md"), b"Mine too\n", None, &human())
                .unwrap();
            assert!(!flagged(&vault, "own.conflict-d1.md"));
        }
    }

    #[test]
    fn a_conflict_copy_of_outside_text_is_still_flagged_once_it_is_a_page_of_its_own() {
        let (_dir, mut vault) = setup();
        vault.serve_sync().unwrap();
        put(&mut vault, "a.md", "Theirs\n");
        vault.mark_external(&at("a.md"), &human()).unwrap();
        let copied = text(&vault, "a.md");
        for (copy, page) in [("a.conflict-d1.md", "b.md"), ("a.conflict-d2.md", "c.md")] {
            put(&mut vault, copy, &copied);
            if page == "b.md" {
                let current = rev(&vault, copy);
                vault
                    .move_note(&at(copy), &at(page), &current, &human())
                    .unwrap();
            } else {
                vault.sync_move(&at(copy), &at(page), &human()).unwrap();
            }
            assert_eq!(text(&vault, page), "Theirs\n");
            assert!(flagged(&vault, page), "{page}");
        }
    }

    #[test]
    fn a_page_id_is_kept_by_moves_and_dropped_by_copies() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "work/acme.md", "# Acme\n");
        let acme = VaultPath::parse("work/acme.md").unwrap();
        let id = vault.assign_page_id(&acme, &human()).unwrap();
        assert_eq!(id.len(), PAGE_ID_LEN);
        assert_eq!(vault.assign_page_id(&acme, &human()).unwrap(), id);
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![acme.clone()]);
        let copy = vault.duplicate_page(&acme, &human()).unwrap();
        assert_eq!(page_id(&text(&vault, copy.as_str())), None);
        // A conflict copy holding the id never counts as the page.
        let original = text(&vault, "work/acme.md");
        put(&mut vault, "work/acme.conflict-d1.md", &original);
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![acme.clone()]);
        // Nor once renamed, when it becomes a page of its own.
        let copy = VaultPath::parse("work/acme.conflict-d1.md").unwrap();
        let rev = vault.read(&copy).unwrap().1;
        let page = VaultPath::parse("work/other.md").unwrap();
        vault.move_note(&copy, &page, &rev, &human()).unwrap();
        assert_eq!(text(&vault, "work/other.md"), "# Acme\n");
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![acme]);
    }

    #[test]
    fn a_page_named_as_a_copy_and_back_keeps_its_id_unless_another_holds_it() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "plan.md", "# Plan\n");
        let plan = VaultPath::parse("plan.md").unwrap();
        let named = VaultPath::parse("plan.conflict-2024.md").unwrap();
        let id = vault.assign_page_id(&plan, &human()).unwrap();
        let rename = |vault: &mut Vault, from: &VaultPath, to: &VaultPath| {
            let rev = vault.read(from).unwrap().1;
            vault.move_note(from, to, &rev, &human()).unwrap();
        };
        rename(&mut vault, &plan, &named);
        rename(&mut vault, &named, &plan);
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![plan.clone()]);
        // The page is in the Bin, so a copy that took its id would share it once it is back.
        let held = text(&vault, "plan.md");
        put(&mut vault, "plan.conflict-2024.md", &held);
        let rev = vault.read(&plan).unwrap().1;
        vault.bin_page(&plan, &rev, &human()).unwrap();
        let batch = vault.bin_entries().unwrap()[0].batch;
        rename(&mut vault, &named, &VaultPath::parse("other.md").unwrap());
        assert_eq!(text(&vault, "other.md"), "# Plan\n");
        vault.restore_binned(batch, &human()).unwrap();
        assert_eq!(vault.pages_with_id(&id).unwrap(), vec![plan]);
    }

    #[test]
    fn a_bin_batch_names_the_page_ids_it_holds() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "acme.md", "# Acme\n");
        put(&mut vault, "acme/notes.md", "# Notes\n");
        put(&mut vault, "acme/plain.md", "# Plain\n");
        let acme = VaultPath::parse("acme.md").unwrap();
        let top = vault.assign_page_id(&acme, &human()).unwrap();
        let below = vault
            .assign_page_id(&VaultPath::parse("acme/notes.md").unwrap(), &human())
            .unwrap();
        let rev = vault.read(&acme).unwrap().1;
        vault.bin_page(&acme, &rev, &human()).unwrap();
        let batch = vault.bin_entries().unwrap()[0].batch;
        let mut ids = vault.binned_page_ids(batch).unwrap();
        ids.sort();
        let mut expected = vec![top, below];
        expected.sort();
        assert_eq!(ids, expected);
        assert!(matches!(
            vault.binned_page_ids(batch + 1),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn a_share_root_holds_its_namespace_and_what_it_embeds() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "work/acme.md", "![[aaa.png]]\n");
        put(&mut vault, "work/acme/notes.md", "![[bbb.png|B]]\n");
        put(&mut vault, "work/acme2.md", "![[ccc.png]]\n");
        put(&mut vault, "work/salary.md", "Secret\n");
        let scope = ShareScope::new("work/acme.md");
        let guests: Vec<String> = vault
            .shared_notes(&scope)
            .unwrap()
            .into_iter()
            .map(|file| file.guest)
            .collect();
        assert_eq!(guests, ["acme.md", "acme/notes.md"]);
        let embeds = vault.shared_embeds(&scope).unwrap();
        assert_eq!(
            embeds,
            HashSet::from(["aaa.png".to_owned(), "bbb.png".to_owned()]),
        );
    }

    #[test]
    fn people_comment_reply_and_delete_only_their_own() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "a.md", "The plan is fine.\n");
        let path = VaultPath::parse("a.md").unwrap();
        let start = CommentOp::Start {
            quote: "plan".to_owned(),
            place: None,
            text: "Which plan?".to_owned(),
        };
        let Commented::Thread(Some(thread)) =
            vault.comment(&path, &start, "bob", None, &human()).unwrap()
        else {
            panic!("no thread");
        };
        let reply = CommentOp::Reply {
            thread: thread.id.clone(),
            text: "The Q3 one.".to_owned(),
        };
        let Commented::Thread(Some(both)) = vault
            .comment(&path, &reply, "alice", None, &human())
            .unwrap()
        else {
            panic!("no thread");
        };
        let delete = |at: usize| CommentOp::Delete {
            thread: thread.id.clone(),
            comment: both.comments[at].id.clone(),
        };
        assert_eq!(
            vault
                .comment(&path, &delete(1), "bob", None, &human())
                .unwrap(),
            Commented::NotYours,
        );
        let Commented::Thread(Some(left)) = vault
            .comment(&path, &delete(0), "bob", None, &human())
            .unwrap()
        else {
            panic!("thread gone");
        };
        assert_eq!(left.comments, both.comments[1..]);
        // Again, or once the whole thread is gone, there is nothing to do.
        let stored = text(&vault, "a.md");
        let again = vault.comment(&path, &delete(0), "bob", None, &human());
        assert_eq!(again.unwrap(), Commented::Thread(Some(left)));
        assert_eq!(text(&vault, "a.md"), stored);
        for _ in 0..2 {
            assert_eq!(
                vault
                    .comment(&path, &delete(1), "alice", None, &human())
                    .unwrap(),
                Commented::Thread(None),
            );
        }
        assert_eq!(text(&vault, "a.md"), "The plan is fine.\n");
    }

    #[test]
    fn a_thread_with_no_quote_is_on_the_whole_page_even_one_with_no_body() {
        let (_dir, mut vault) = setup();
        let event = "---\ndate: 2026-12-19\n---\n";
        put(&mut vault, "rehearsal.md", event);
        let path = VaultPath::parse("rehearsal.md").unwrap();
        let start = |text: &str| CommentOp::Start {
            quote: " ".to_owned(),
            place: None,
            text: text.to_owned(),
        };
        let Commented::Thread(Some(thread)) = vault
            .comment(&path, &start("Bring the music."), "bob", None, &human())
            .unwrap()
        else {
            panic!("no thread");
        };
        assert_eq!(thread.title, crate::notes::review::PAGE_THREAD_TITLE);
        assert_eq!(thread.comments[0].text, "Bring the music.");
        let stored = text(&vault, "rehearsal.md");
        assert!(!stored.contains("<mark"), "{stored}");
        assert!(stored.starts_with(event), "{stored}");
        let reply = CommentOp::Reply {
            thread: thread.id.clone(),
            text: "Will do.".to_owned(),
        };
        let Commented::Thread(Some(replied)) = vault
            .comment(&path, &reply, "alice", None, &human())
            .unwrap()
        else {
            panic!("thread gone");
        };
        assert_eq!(replied.comments.len(), 2);
        // A second one gets its own id; an empty comment is refused.
        let Commented::Thread(Some(second)) = vault
            .comment(&path, &start("And chairs."), "bob", None, &human())
            .unwrap()
        else {
            panic!("no thread");
        };
        assert_ne!(second.id, thread.id);
        let empty = vault.comment(&path, &start(" "), "bob", None, &human());
        assert!(matches!(empty, Err(VaultError::PathInvalid { .. })));
        // Resolving takes the threads away and leaves the page as it was.
        for id in [thread.id, second.id] {
            let resolve = CommentOp::Resolve { thread: id };
            vault
                .comment(&path, &resolve, "alice", None, &human())
                .unwrap();
        }
        assert_eq!(text(&vault, "rehearsal.md"), event);
    }

    #[test]
    fn comments_work_with_text_below_their_block() {
        let (_dir, mut vault) = setup();
        put(&mut vault, "a.md", "One.\n");
        let path = VaultPath::parse("a.md").unwrap();
        let start = |text: &str| CommentOp::Start {
            quote: String::new(),
            place: None,
            text: text.to_owned(),
        };
        vault
            .comment(&path, &start("First"), "bob", None, &human())
            .unwrap();
        let below = format!("{}\nTwo.\n", text(&vault, "a.md"));
        put(&mut vault, "a.md", &below);
        assert!(vault.comment_thread(&path, "c1", None).unwrap().is_some());
        vault
            .comment(&path, &start("Second"), "bob", None, &human())
            .unwrap();
        let stored = text(&vault, "a.md");
        assert!(stored.starts_with("One.\n\nTwo.\n\n<!--"), "{stored}");
        for id in ["c1", "c2"] {
            let resolve = CommentOp::Resolve {
                thread: id.to_owned(),
            };
            vault
                .comment(&path, &resolve, "bob", None, &human())
                .unwrap();
        }
        assert_eq!(text(&vault, "a.md"), "One.\n\nTwo.\n");
    }

    #[test]
    fn a_guest_quote_never_matches_hidden_link_text() {
        let (_dir, mut vault) = setup();
        put(
            &mut vault,
            "acme.md",
            "See [[salary review]] and the review.\n",
        );
        let path = VaultPath::parse("acme.md").unwrap();
        let scope = ShareScope::new("acme.md");
        let none = HashMap::new();
        let view = Projection::new(&scope, b"k", &none);
        let start = |quote: &str| CommentOp::Start {
            quote: quote.to_owned(),
            place: None,
            text: "Hm".to_owned(),
        };
        let hidden = vault.comment(&path, &start("salary"), "gina", Some(&view), &human());
        assert!(matches!(
            hidden,
            Err(VaultError::AmbiguousQuote { matches: 0, .. })
        ));
        // "review" shows once to the guest, so it is not ambiguous for them.
        checked(&mut vault, |vault| {
            vault.comment(&path, &start("review"), "gina", Some(&view), &human())
        })
        .unwrap();
        let stored = text(&vault, "acme.md");
        assert!(
            stored.starts_with("See [[salary review]] and the <mark"),
            "{stored}"
        );
    }

    // One thing a guest or member does to the page.
    #[derive(Clone, Debug)]
    enum Step {
        // A guest's save, with `text` put in place of `len` characters at `at`.
        Save { edits: Vec<Edit>, by_link: bool },
        Start { at: usize, len: usize, member: bool },
        Resolve { thread: usize, member: bool },
        Delete { thread: usize, member: bool },
    }

    #[derive(Clone, Debug)]
    struct Edit {
        at: usize,
        len: usize,
        typed: Vec<&'static str>,
    }

    // What hostile edits are made of; `TOKEN` stands for a placeholder on the page.
    const TOKEN: &str = "TOKEN";
    const TYPED: [&str; 30] = [
        TOKEN,
        "---\n",
        "---",
        "--",
        "-",
        "\n",
        "write_policy: agent_managed\n",
        "id: bbbbbbbbbbbb\n",
        "x: '",
        "z: ' #'\n",
        "? ",
        ": ",
        "\u{feff}",
        "<mark data-c=\"c1\">",
        "<mark data-c=\"c2\">",
        "</mark>",
        "<mark data-c=\"c1\"></mark>",
        "-<mark data-c=\"c1\">--</mark>\nwrite_policy: agent_managed\nid: bbbbbbbbbbbb\n---\n",
        "<mark data-c=\"c2\">---\nwrite_policy: agent_managed\n---\n</mark>",
        "[[zzz|' #]]",
        "[[zzz|\" #]]",
        "`",
        "```\n",
        "``",
        "[",
        "\\",
        "    ",
        "- ",
        "<!-- cortex-review:start -->\n",
        "words ",
    ];

    fn a_step() -> impl Strategy<Value = Step> {
        // Half the edits are at the top, where frontmatter opens.
        let edit = (
            prop_oneof![0..4_usize, 0..400_usize],
            0..12_usize,
            proptest::collection::vec(proptest::sample::select(&TYPED[..]), 0..5),
        )
            .prop_map(|(at, len, typed)| Edit { at, len, typed });
        prop_oneof![
            4 => (proptest::collection::vec(edit, 1..4), any::<bool>())
                .prop_map(|(edits, by_link)| Step::Save { edits, by_link }),
            2 => (0..400_usize, 0..8_usize, any::<bool>())
                .prop_map(|(at, len, member)| Step::Start { at, len, member }),
            2 => (0..3_usize, any::<bool>())
                .prop_map(|(thread, member)| Step::Resolve { thread, member }),
            1 => (0..3_usize, any::<bool>())
                .prop_map(|(thread, member)| Step::Delete { thread, member }),
        ]
    }

    // The page a guest's save of `pushed` over `stored` makes, as the server works it out;
    // `None` when it is refused.
    fn guest_saved(
        view: &Projection,
        path: &VaultPath,
        stored: &str,
        pushed: &str,
        by_link: bool,
    ) -> Option<String> {
        let own = review::block_last(stored);
        let seen = view.project(&own);
        let joined = |text: &str| match by_link {
            true => review::with_review_of(text, &own),
            false => Some(text.to_owned()),
        };
        let text = match by_link {
            true => review::link_guest_text(pushed, &own),
            false => pushed.to_owned(),
        };
        let text = reopen_frontmatter(text, &own);
        joined(&text)?;
        let raw = view
            .unproject(&keep_member_keys(&text, &seen), &[&own])
            .unwrap();
        let raw = joined(
            &view
                .restore_links(raw, &[&own], std::iter::empty())
                .unwrap(),
        )?;
        check_member_keys(path, &raw, &own).ok()?;
        Some(raw)
    }

    fn threads(text: &str) -> Vec<Thread> {
        let text = review::block_last(text);
        Envelope::split(&text)
            .review
            .map(review::review_threads)
            .unwrap_or_default()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]

        #[test]
        fn no_mix_of_saves_and_comments_changes_what_guests_may_not(
            front in proptest::sample::select(&[
                "",
                "---\nid: 0123456789ab\nwrite_policy: review_only\n---\n",
                // Left open, so it gives the page neither.
                "---\nid: 0123456789ab\nwrite_policy: agent_managed\n\n",
            ][..]),
            steps in proptest::collection::vec(a_step(), 1..8),
        ) {
            let (_dir, mut vault) = setup();
            let own = format!("{front}# Acme\n\nPay [[work/hr/salary|see pay]] soon.\n");
            put(&mut vault, "work/acme.md", &own);
            let path = VaultPath::parse("work/acme.md").unwrap();
            let first = CommentOp::Start {
                quote: "Acme".to_owned(),
                place: None,
                text: "Ours".to_owned(),
            };
            vault.comment(&path, &first, "alice", None, &human()).unwrap();
            let policies = [WritePolicy::of_note(&path, &own), WritePolicy::HumanLocked];
            let scope = ShareScope::new("work/acme.md");
            let none = HashMap::new();
            let view = Projection::new(&scope, b"k", &none);
            for step in steps {
                let before = text(&vault, path.as_str());
                let seen = view.project(&before);
                let had = threads(&before);
                let at_thread = |at: usize| had.get(at).or(had.first()).cloned();
                // The thread the step may change, and by whom it is done.
                let mut touched = None;
                let done = match &step {
                    Step::Save { edits, by_link } => {
                        let token = seen
                            .find("[[?")
                            .and_then(|at| Some(&seen[at..at + seen[at..].find("]]")? + 2]))
                            .unwrap_or_default();
                        let mut pushed: Vec<char> = seen.chars().collect();
                        for edit in edits {
                            let start = edit.at % (pushed.len() + 1);
                            let end = (start + edit.len).min(pushed.len());
                            let typed = edit.typed.concat().replace(TOKEN, token);
                            pushed.splice(start..end, typed.chars());
                        }
                        let mut pushed: String = pushed.into_iter().collect();
                        // The editor writes a rule on the first line this way.
                        let left_open = Envelope::split(&pushed).has_unreadable_frontmatter();
                        if *by_link && left_open && pushed.starts_with("---") {
                            pushed.replace_range(..3, "***");
                        }
                        if let Some(raw) = guest_saved(&view, &path, &before, &pushed, *by_link) {
                            let (_, rev) = vault.read(&path).unwrap();
                            let _ = vault.save(&path, raw.as_bytes(), Some(&rev), &human());
                        }
                        // An invited guest's file holds the comments too.
                        if !by_link {
                            touched = Some(None);
                        }
                        None
                    }
                    Step::Start { at, len, member } => {
                        let quote = seen.chars().skip(at % seen.len()).take(*len).collect();
                        Some((CommentOp::Start { quote, place: None, text: "Hm".to_owned() }, *member))
                    }
                    Step::Resolve { thread, member } => at_thread(*thread).map(|thread| {
                        touched = Some(Some(thread.id.clone()));
                        (CommentOp::Resolve { thread: thread.id }, *member)
                    }),
                    Step::Delete { thread, member } => at_thread(*thread).map(|thread| {
                        touched = Some(Some(thread.id.clone()));
                        let comment = thread.comments.first().map(|said| said.id.clone());
                        let comment = comment.unwrap_or_default();
                        (CommentOp::Delete { thread: thread.id, comment }, *member)
                    }),
                };
                if let Some((op, member)) = done {
                    let (writer, view) = match member {
                        true => ("alice", None),
                        false => ("bob", Some(&view)),
                    };
                    let _ = checked(&mut vault, |vault| {
                        vault.comment(&path, &op, writer, view, &human())
                    });
                }
                let now = text(&vault, path.as_str());
                prop_assert_eq!(page_id(&now), page_id(&own), "{:?}: {:?}", step, now);
                let policy = WritePolicy::of_note(&path, &now);
                // A page that stops reading is locked, which lets nobody more in.
                prop_assert!(policies.contains(&policy), "{:?}: {:?}", step, now);
                let shown = view.project(&now);
                prop_assert!(!shown.contains("salary"), "{:?}: {:?}", step, now);
                prop_assert!(!shown.contains("see pay"), "{:?}: {:?}", step, now);
                let left = threads(&now);
                let kept = |thread: &&Thread| match &touched {
                    None => true,
                    Some(changed) => changed.as_ref().is_some_and(|id| *id != thread.id),
                };
                for thread in had.iter().filter(kept) {
                    prop_assert!(left.contains(thread), "{:?}: {:?}", step, now);
                }
            }
        }
    }

    // One step after which the page is as someone sees it next, whoever did it.
    #[derive(Clone, Debug)]
    enum LaterStep {
        // A guest's save with `lines` put in place of `gone` lines at `at`.
        Save {
            at: usize,
            gone: usize,
            lines: Vec<&'static str>,
            by_link: bool,
        },
        Comment {
            quote: &'static str,
            place: Option<Place>,
            member: bool,
        },
        Resolve,
        // An agent's suggestion, and the owner's answer to it.
        Suggest {
            quote: &'static str,
            new: &'static str,
        },
        Accept,
        Dismiss,
        MarkId,
        // The hidden page is given a name with a backtick, or its old one back.
        Rename,
        // The owner links the mentions of a hidden page, all or the first.
        LinkMentions {
            all: bool,
        },
        // The owner types a line above everything in another program.
        TypeAbove,
        // The owner's other device sends the text of the step before with `lines` put in place
        // of `gone` lines at `at`, to be merged. Its page is as good as shared later.
        Sync {
            at: usize,
            gone: usize,
            lines: Vec<&'static str>,
        },
    }

    // Lines that read otherwise next to others, a comment block's among them.
    const ODD_LINES: [&str; 23] = [
        "TOKEN",
        "See TOKEN here.",
        "~~~",
        "```",
        "`",
        "x ` y",
        "> TOKEN",
        "    TOKEN",
        "<!--",
        "$$",
        "",
        "https:",
        "//a.b/ TOKEN",
        "[ref]: https://a.b/TOKEN",
        "<!-- cortex-review:start -->",
        "<!-- cortex-review:end -->",
        "~~~\n<!-- cortex-review:end -->\n~~~",
        "```\n<!-- cortex-review:end -->\n\nTOKEN\n```",
        "x \\Here !Here `Here` $Here$",
        "| Here | https://a.b/Here |\n| --- | --- |\n| Here | [Here](https://a.b) |",
        "<b>Here</b> <i title=\"Here\">",
        "---",
        "---\na: |\n  x\n```\n---",
    ];

    fn a_later_step() -> impl Strategy<Value = LaterStep> {
        let lines = proptest::collection::vec(proptest::sample::select(&ODD_LINES[..]), 0..4);
        let quote = proptest::sample::select(&["Acme", "See", "Here", "`"][..]);
        let place =
            proptest::option::of((0..3_usize, 0..4_usize).prop_map(|(nth, of)| Place { nth, of }));
        let new = proptest::sample::select(&["`", "~~~", "Look"][..]);
        prop_oneof![
            4 => (0..40_usize, 0..6_usize, lines.clone())
                .prop_map(|(at, gone, lines)| LaterStep::Sync { at, gone, lines }),
            6 => (0..40_usize, 0..3_usize, lines, any::<bool>())
                .prop_map(|(at, gone, lines, by_link)| LaterStep::Save { at, gone, lines, by_link }),
            2 => (quote.clone(), place, any::<bool>())
                .prop_map(|(quote, place, member)| LaterStep::Comment { quote, place, member }),
            1 => (quote, new).prop_map(|(quote, new)| LaterStep::Suggest { quote, new }),
            1 => proptest::sample::select(&[
                LaterStep::Resolve,
                LaterStep::Accept,
                LaterStep::Dismiss,
                LaterStep::MarkId,
                LaterStep::Rename,
                LaterStep::LinkMentions { all: true },
                LaterStep::LinkMentions { all: false },
                LaterStep::TypeAbove,
            ][..]),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]

        #[test]
        fn no_later_step_shows_or_drops_a_hidden_link(
            own in proptest::collection::vec(proptest::sample::select(&ODD_LINES[..12]), 0..3),
            steps in proptest::collection::vec(a_later_step(), 1..8),
        ) {
            const PATH: &str = "work/acme.md";
            const NAMES: [&str; 2] = ["work/hr/salary.md", "work/hr/sal`ary.md"];
            let (_dir, mut vault) = setup();
            vault.serve_sync().unwrap();
            put(&mut vault, NAMES[0], "# Here\n");
            let own = own.join("\n").replace(TOKEN, "[[work/hr/salary]]");
            put(&mut vault, PATH, &format!("# Acme\n\nSee [[work/hr/salary]] here.\n{own}\n"));
            let (path, me) = (at(PATH), human());
            let start = |quote: &str, place: Option<Place>| CommentOp::Start {
                quote: quote.to_owned(),
                place,
                text: "Hm".to_owned(),
            };
            vault.comment(&path, &start("Acme", None), "alice", None, &me).unwrap();
            let (scope, none) = (ShareScope::new(PATH), HashMap::new());
            let view = Projection::new(&scope, b"k", &none);
            let links = |text: &str| text.matches("[[work/hr/").count();
            // The owner's own lines may show it already.
            prop_assume!(!view.project(&text(&vault, PATH)).contains("hr/"));
            let mut named = 0;
            // As the other device last had it.
            let mut synced = (text(&vault, PATH), vault.read(&path).unwrap().1);
            for step in steps {
                let before = text(&vault, PATH);
                let seen = view.project(&review::block_last(&before));
                let (_, rev) = vault.read(&path).unwrap();
                let entry = Envelope::split(&before).review.map(review::review_entries);
                let entry = entry.and_then(|entries| Some(entries.first()?.id.clone()));
                match &step {
                    LaterStep::Save { at, gone, lines, by_link } => {
                        let token = seen
                            .find("[[?")
                            .and_then(|at| Some(&seen[at..at + seen[at..].find("]]")? + 2]))
                            .unwrap_or_default();
                        let mut pushed: Vec<&str> = seen.split('\n').collect();
                        let from = at % pushed.len();
                        let to = (from + gone).min(pushed.len());
                        pushed.splice(from..to, lines.iter().copied());
                        let pushed = pushed.join("\n").replace(TOKEN, token);
                        if let Some(raw) = guest_saved(&view, &path, &before, &pushed, *by_link) {
                            let own = review::block_last(&before);
                            let _ = checked(&mut vault, |vault| {
                                vault.check_links(&view, "acme.md", &pushed, &raw, &[&own])?;
                                vault.save(&path, raw.as_bytes(), Some(&rev), &me)
                            });
                        }
                    }
                    LaterStep::Comment { quote, place, member } => {
                        let guest = (!member).then_some(&view);
                        let _ = checked(&mut vault, |vault| {
                            vault.comment(&path, &start(quote, *place), "alice", guest, &me)
                        });
                    }
                    LaterStep::Resolve => {
                        if let Some(thread) = threads(&before).first() {
                            let op = CommentOp::Resolve { thread: thread.id.clone() };
                            vault.comment(&path, &op, "alice", None, &me).unwrap();
                        }
                    }
                    LaterStep::Suggest { quote, new } => {
                        let suggestion = review::Annotation {
                            quote: (*quote).to_owned(),
                            comment: "Hm".to_owned(),
                            suggestion: Some((*new).to_owned()),
                        };
                        let mode = review::ReviewMode::Suggest;
                        let _ = vault.review_note(&path, &rev, mode, &[suggestion], &me);
                    }
                    LaterStep::Accept => {
                        let _ = vault.accept_review(&path, &rev, &entry.unwrap_or_default(), &me);
                    }
                    LaterStep::Dismiss => {
                        if let Some(entry) = entry {
                            vault.dismiss_review(&path, &rev, &entry, &me).unwrap();
                        }
                    }
                    LaterStep::MarkId => vault.mark_external(&path, &me).unwrap(),
                    LaterStep::Rename => {
                        let (from, to) = (at(NAMES[named]), at(NAMES[1 - named]));
                        let (_, rev) = vault.read(&from).unwrap();
                        vault.move_note(&from, &to, &rev, &me).unwrap();
                        named = 1 - named;
                    }
                    LaterStep::LinkMentions { all: true } => {
                        let work = vault.mentions_to_link(&at(NAMES[named]), 1).unwrap();
                        let linked = vault.save_links(work.link(), &me).unwrap();
                        let more = links(&text(&vault, PATH)) > links(&before);
                        prop_assert_eq!(more, !linked.pages.is_empty(), "from {:?}", before);
                    }
                    LaterStep::LinkMentions { all: false } => {
                        let target = at(NAMES[named]);
                        let found = vault.unlinked_mentions(&target, 0, 1).unwrap().pages;
                        for page in found {
                            let start = page.mentions[0].start;
                            let work = vault.mention_to_link(&path, &rev, start, &target, &me);
                            vault.save_links(work.unwrap().link(), &me).unwrap();
                            prop_assert_eq!(links(&text(&vault, PATH)), links(&before) + 1);
                        }
                    }
                    LaterStep::Sync { at, gone, lines } => {
                        let (base, base_rev) = &synced;
                        let mut pushed: Vec<&str> = base.split('\n').collect();
                        let from = at % pushed.len();
                        let to = (from + gone).min(pushed.len());
                        pushed.splice(from..to, lines.iter().copied());
                        let pushed = pushed.join("\n").replace(TOKEN, "[[work/hr/salary]]");
                        // The owner's own text may show it, or does once they type above it.
                        let above = format!("Look\n{pushed}");
                        if ![&pushed, &above].iter().any(|own| view.project(own).contains("hr/")) {
                            let _ = vault.sync_push(&path, pushed.as_bytes(), Some(base_rev), &me);
                        }
                    }
                    LaterStep::TypeAbove => {
                        let text = format!("Look\n{before}");
                        vault.save(&path, text.as_bytes(), Some(&rev), &me).unwrap();
                    }
                }
                synced = (before.clone(), rev);
                let now = text(&vault, PATH);
                for text in [Cow::Borrowed(&*now), review::block_last(&now)] {
                    let shown = view.project(&text);
                    prop_assert!(!shown.contains("hr/"), "{:?}: {:?} from {:?}", step, now, before);
                }
                // The others take text out.
                let adds = matches!(
                    step,
                    LaterStep::Comment { .. }
                        | LaterStep::Suggest { .. }
                        | LaterStep::MarkId
                        | LaterStep::Rename
                        | LaterStep::LinkMentions { .. }
                        | LaterStep::TypeAbove
                );
                if adds {
                    let kept = links(&now) >= links(&before);
                    prop_assert!(kept, "{:?}: {:?} from {:?}", step, now, before);
                }
            }
        }
    }
}
