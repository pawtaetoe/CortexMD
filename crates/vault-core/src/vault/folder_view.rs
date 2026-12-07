// A page's sub-pages as its Table and Kanban views list them (docs/03 §4 item 3), read from
// the index alone, never from the files.

use super::{Vault, sub_page_folder};
use crate::error::Result;
use crate::index::index_db::FolderNote;
use crate::notes::path::VaultPath;

// Most pages one view lists; the views are budgeted for this many (docs/05 §6).
pub const FOLDER_VIEW_LIMIT: usize = 2000;

// Up to `FOLDER_VIEW_LIMIT` pages by title; `more` when the folder holds others past them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderListing {
    pub notes: Vec<FolderNote>,
    pub more: bool,
}

impl Vault {
    // The pages directly inside the note at `parent`, templates left out (docs/01 §1).
    pub fn sub_pages(&self, parent: &VaultPath) -> Result<FolderListing> {
        let folder = sub_page_folder(parent)?;
        let mut notes = self.indexer.folder_notes(folder, FOLDER_VIEW_LIMIT + 1)?;
        let more = notes.len() > FOLDER_VIEW_LIMIT;
        notes.truncate(FOLDER_VIEW_LIMIT);
        Ok(FolderListing { notes, more })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::{Actor, ActorKind};

    fn me() -> Actor {
        Actor::new("local", ActorKind::Human)
    }

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open(&root, &dir.path().join("cache")).unwrap();
        (dir, vault)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        vault.save(&path, text.as_bytes(), None, &me()).unwrap();
    }

    #[test]
    fn lists_sub_pages_with_their_properties_and_follows_edits() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "board.md", "# Board\n");
        put(
            &mut vault,
            "board/a.md",
            "---\ntitle: A\nstatus: backlog\n---\n",
        );
        put(&mut vault, "board/a/inner.md", "---\ntitle: Inner\n---\n");
        let board = VaultPath::parse("board.md").unwrap();
        let listing = vault.sub_pages(&board).unwrap();
        assert!(!listing.more);
        assert_eq!(listing.notes.len(), 1);
        assert!(
            listing.notes[0]
                .properties
                .contains(r#""status":"backlog""#)
        );

        let a = VaultPath::parse("board/a.md").unwrap();
        let edit = [("status", Some(serde_norway::Value::from("done")))];
        let rev = vault.edit_properties(&a, &edit, &me()).unwrap();
        let note = &vault.sub_pages(&board).unwrap().notes[0];
        assert_eq!(note.rev_hash, rev);
        assert!(note.properties.contains(r#""status":"done""#));
    }
}
