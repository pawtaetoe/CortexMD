// A page's sub-pages as its folder views list them (docs/03 §4 item 3), read from the index
// alone, never from the files, and the page's saved views beside it.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::{Vault, sub_page_folder};
use crate::error::{Result, VaultError};
use crate::index::index_db::{FolderNote, NoteListing, NotePreview};
use crate::notes::actor::Actor;
use crate::notes::path::VaultPath;
use crate::notes::view_rows::{RelationLink, ViewRow, excerpt, relations};
use crate::notes::views::{SavedView, ViewFilter, ViewSort, read_views, views_problem, views_yaml};
use crate::store::hash::RevHash;
use crate::store::writer::Change;

// Most pages one view lists; the views are budgeted for this many (docs/05 §6).
pub const FOLDER_VIEW_LIMIT: usize = 2000;
// The frontmatter key naming a page's cover picture.
const COVER: &str = "cover";

// Up to `FOLDER_VIEW_LIMIT` pages by title; `more` when the folder holds others past them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderListing {
    pub notes: Vec<FolderNote>,
    pub more: bool,
}

// A page's saved views, what in their file couldn't be read, and the file's rev (None when
// the page has no views file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderViews {
    pub views: Vec<SavedView>,
    pub warnings: Vec<String>,
    pub rev: Option<RevHash>,
}

// What one view asks of a page's sub-pages; `previews` adds each one's gallery card.
#[derive(Clone, Copy, Debug)]
pub struct ViewQuery<'a> {
    pub filters: &'a [ViewFilter],
    pub sorts: &'a [ViewSort],
    pub search: &'a str,
    pub previews: bool,
}

// A page a relation property names; `path` None when no such page exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedPage {
    pub slug: String,
    pub path: Option<String>,
    pub title: String,
    pub icon: Option<String>,
}

// A gallery card: the page's cover, or else the first picture in it, and its first words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagePreview {
    pub image: Option<String>,
    pub excerpt: String,
}

// A sub-page as a view shows it, with its relation properties' pages by key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewPage {
    pub note: FolderNote,
    pub relations: Vec<(String, Vec<RelatedPage>)>,
    pub preview: Option<PagePreview>,
}

// The sub-pages a view keeps, in its order; `total` counts every sub-page listed before the
// filters, and `more` says the folder holds pages past `FOLDER_VIEW_LIMIT`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewPages {
    pub pages: Vec<ViewPage>,
    pub total: usize,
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

    // The saved views of the note at `page`, read leniently: a file that can't be read
    // gives warnings, never an error, and is left as it is.
    pub fn folder_views(&self, page: &VaultPath) -> Result<FolderViews> {
        let file = views_file(page)?;
        let (bytes, rev) = match self.read(&file) {
            Ok(read) => read,
            Err(VaultError::NotFound(_)) => {
                return Ok(FolderViews {
                    views: Vec::new(),
                    warnings: Vec::new(),
                    rev: None,
                });
            }
            Err(error) => return Err(error),
        };
        let name = file.segments().last().unwrap_or_default();
        let (views, warnings) = match std::str::from_utf8(&bytes) {
            Ok(text) => {
                let read = read_views(text, name);
                (read.views, read.warnings)
            }
            Err(_) => (
                Vec::new(),
                vec![format!("{name} isn’t text, so its views can’t be read.")],
            ),
        };
        Ok(FolderViews {
            views,
            warnings,
            rev: Some(rev),
        })
    }

    // Writes `views` as the note at `page`'s views file over the version `expected` (None
    // for a new file); no views at all removes the file. Returns the file's new rev.
    pub fn save_folder_views(
        &mut self,
        page: &VaultPath,
        views: &[SavedView],
        expected: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<Option<RevHash>> {
        if let Some(reason) = views_problem(views) {
            return Err(VaultError::PathInvalid {
                path: page.as_str().to_owned(),
                reason,
            });
        }
        if self.indexer.note_listing(page.as_str())?.is_none() {
            return Err(VaultError::NotFound(page.as_str().to_owned()));
        }
        let file = views_file(page)?;
        let change = match (views, expected) {
            ([], Some(rev)) => Change::Delete {
                path: file,
                expected: rev.clone(),
                op: None,
            },
            ([], None) => return Ok(None),
            (views, expected) => Change::Write {
                path: file,
                bytes: views_yaml(views).into_bytes(),
                expected: expected.cloned(),
                op: None,
            },
        };
        Ok(self
            .commit(vec![change], actor)?
            .into_iter()
            .flatten()
            .next())
    }

    // The sub-pages of the note at `page` that `query` keeps, in its order (by title when
    // it has no sorts), each with its relations and, when asked, its gallery card.
    pub fn view_pages(&self, page: &VaultPath, query: ViewQuery) -> Result<ViewPages> {
        let listing = self.sub_pages(page)?;
        let total = listing.notes.len();
        let mut kept: Vec<(FolderNote, Map<String, Value>)> = listing
            .notes
            .into_iter()
            .map(|note| {
                let properties = match serde_json::from_str(&note.properties) {
                    Ok(Value::Object(map)) => map,
                    _ => Map::new(),
                };
                (note, properties)
            })
            .filter(|(note, properties)| {
                let row = ViewRow {
                    title: &note.title,
                    properties,
                };
                row.keeps(query.filters, query.search)
            })
            .collect();
        if !query.sorts.is_empty() {
            // Stable, so pages the sorts leave equal keep their title order.
            kept.sort_by(|(a, a_properties), (b, b_properties)| {
                let a = ViewRow {
                    title: &a.title,
                    properties: a_properties,
                };
                let b = ViewRow {
                    title: &b.title,
                    properties: b_properties,
                };
                a.compare(&b, query.sorts)
            });
        }
        let previews = match query.previews {
            true => Some(self.indexer.folder_previews(sub_page_folder(page)?)?),
            false => None,
        };
        let mut related = RelatedPages::new(self);
        let mut pages = Vec::with_capacity(kept.len());
        for (note, properties) in kept {
            let relations = relations(&properties)
                .into_iter()
                .map(|(key, links)| Ok((key, related.pages(&links)?)))
                .collect::<Result<_>>()?;
            let preview = previews
                .as_ref()
                .map(|previews| card(&properties, previews.get(&note.path)));
            pages.push(ViewPage {
                note,
                relations,
                preview,
            });
        }
        Ok(ViewPages {
            pages,
            total,
            more: listing.more,
        })
    }
}

fn views_file(page: &VaultPath) -> Result<VaultPath> {
    page.views_file().ok_or_else(|| VaultError::PathInvalid {
        path: page.as_str().to_owned(),
        reason: "only pages have saved views",
    })
}

// A page's gallery card from its cover property or its first embedded picture.
fn card(properties: &Map<String, Value>, preview: Option<&NotePreview>) -> PagePreview {
    let cover = properties
        .get(COVER)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .map(|name| format!(".attachments/{name}"))
        .filter(|cover| VaultPath::parse(cover).is_ok());
    PagePreview {
        image: cover.or_else(|| preview.and_then(|preview| preview.image.clone())),
        excerpt: preview
            .map(|preview| excerpt(&preview.body))
            .unwrap_or_default(),
    }
}

// Pages relation links name, looked up once each.
struct RelatedPages<'v> {
    vault: &'v Vault,
    found: HashMap<String, Option<NoteListing>>,
}

impl<'v> RelatedPages<'v> {
    fn new(vault: &'v Vault) -> Self {
        Self {
            vault,
            found: HashMap::new(),
        }
    }

    fn pages(&mut self, links: &[RelationLink]) -> Result<Vec<RelatedPage>> {
        links.iter().map(|link| self.page(link)).collect()
    }

    fn page(&mut self, link: &RelationLink) -> Result<RelatedPage> {
        let path = format!("{}.md", link.slug);
        let note = match self.found.get(&path) {
            Some(note) => note.clone(),
            None => {
                let note = self.vault.indexer.note_listing(&path)?;
                self.found.insert(path, note.clone());
                note
            }
        };
        let fallback = link.slug.rsplit('/').next().unwrap_or(&link.slug);
        let title = match (&link.alias, &note) {
            (Some(alias), _) => alias.clone(),
            (None, Some(note)) => note.title.clone(),
            (None, None) => fallback.to_owned(),
        };
        Ok(RelatedPage {
            slug: link.slug.clone(),
            title,
            icon: note.as_ref().and_then(|note| note.icon.clone()),
            path: note.map(|note| note.path),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::ActorKind;
    use crate::notes::views::{Condition, ViewLayout};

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

    fn path(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn titles(pages: &ViewPages) -> Vec<&str> {
        pages
            .pages
            .iter()
            .map(|page| page.note.title.as_str())
            .collect()
    }

    fn query<'a>(filters: &'a [ViewFilter], sorts: &'a [ViewSort]) -> ViewQuery<'a> {
        ViewQuery {
            filters,
            sorts,
            search: "",
            previews: false,
        }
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

    #[test]
    fn saved_views_round_trip_through_the_file_beside_the_page() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        let page = path("projects.md");
        let none = vault.folder_views(&page).unwrap();
        assert_eq!((none.views.len(), none.rev), (0, None));

        let views = vec![SavedView {
            name: "Board".into(),
            layout: ViewLayout::Kanban,
            ..SavedView::default()
        }];
        let rev = vault.save_folder_views(&page, &views, None, &me()).unwrap();
        let read = vault.folder_views(&page).unwrap();
        assert_eq!(read.views, views);
        assert_eq!(read.rev, rev);
        let (bytes, _) = vault.read(&path("projects.views.yaml")).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("layout: kanban"));

        // A stale rev is refused, and no views removes the file.
        let stale = RevHash::of(b"other");
        assert!(matches!(
            vault.save_folder_views(&page, &[], Some(&stale), &me()),
            Err(VaultError::StaleRev { .. })
        ));
        let gone = vault
            .save_folder_views(&page, &[], rev.as_ref(), &me())
            .unwrap();
        assert_eq!(gone, None);
        assert!(vault.folder_views(&page).unwrap().rev.is_none());
    }

    #[test]
    fn a_views_file_that_cant_be_read_warns_and_is_left_alone() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        put(&mut vault, "projects.views.yaml", "views: [oops\n");
        let read = vault.folder_views(&path("projects.md")).unwrap();
        assert!(read.views.is_empty());
        assert_eq!(read.warnings.len(), 1);
        let (bytes, _) = vault.read(&path("projects.views.yaml")).unwrap();
        assert_eq!(bytes, b"views: [oops\n");
    }

    #[test]
    fn views_files_are_not_pages_and_move_with_their_page() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        put(&mut vault, "projects.views.yaml", "views:\n- name: All\n");
        let listed: Vec<String> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        assert_eq!(listed, ["projects.md"]);

        let (_, rev) = vault.read(&path("projects.md")).unwrap();
        vault
            .move_note(&path("projects.md"), &path("work/projects.md"), &rev, &me())
            .unwrap();
        assert!(vault.read(&path("projects.views.yaml")).is_err());
        let moved = vault.folder_views(&path("work/projects.md")).unwrap();
        assert_eq!(moved.views[0].name, "All");
    }

    #[test]
    fn binned_views_files_leave_with_their_pages_and_come_back_on_restore() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        put(&mut vault, "projects.views.yaml", "views:\n- name: All\n");
        put(&mut vault, "projects/a.md", "# A\n");
        put(
            &mut vault,
            "projects/a.views.yaml",
            "views:\n- name: Mine\n",
        );
        let (_, rev) = vault.read(&path("projects.md")).unwrap();
        vault.bin_page(&path("projects.md"), &rev, &me()).unwrap();
        assert!(vault.read(&path("projects.views.yaml")).is_err());
        assert!(vault.read(&path("projects/a.views.yaml")).is_err());

        let entry = &vault.bin_entries().unwrap()[0];
        assert!(entry.pages[0].top);
        let notes = entry.pages.iter().filter(|page| page.path.is_note());
        assert_eq!(notes.count(), 2);

        let back = vault.restore_binned(entry.batch, &me()).unwrap();
        assert_eq!(back.as_str(), "projects.md");
        assert_eq!(vault.folder_views(&back).unwrap().views[0].name, "All");
        let inner = vault.folder_views(&path("projects/a.md")).unwrap();
        assert_eq!(inner.views[0].name, "Mine");
    }

    #[test]
    fn a_restore_to_a_numbered_place_brings_the_views_there() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        put(&mut vault, "projects.views.yaml", "views:\n- name: All\n");
        let (_, rev) = vault.read(&path("projects.md")).unwrap();
        vault.bin_page(&path("projects.md"), &rev, &me()).unwrap();
        put(&mut vault, "projects.md", "# Taken\n");
        let batch = vault.bin_entries().unwrap()[0].batch;
        let back = vault.restore_binned(batch, &me()).unwrap();
        assert_eq!(back.as_str(), "projects-2.md");
        assert_eq!(vault.folder_views(&back).unwrap().views[0].name, "All");
        assert!(
            vault
                .folder_views(&path("projects.md"))
                .unwrap()
                .rev
                .is_none()
        );
    }

    #[test]
    fn a_duplicate_keeps_each_pages_views_and_a_page_without_gets_none() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "projects.md", "# Projects\n");
        put(&mut vault, "projects.views.yaml", "views:\n- name: All\n");
        put(&mut vault, "projects/a.md", "# A\n");
        let copy = vault.duplicate_page(&path("projects.md"), &me()).unwrap();
        assert_eq!(copy.as_str(), "projects-copy.md");
        assert_eq!(vault.folder_views(&copy).unwrap().views[0].name, "All");
        // The original keeps its own.
        assert_eq!(
            vault.folder_views(&path("projects.md")).unwrap().views[0].name,
            "All"
        );
        let inner = vault.folder_views(&path("projects-copy/a.md")).unwrap();
        assert!(inner.rev.is_none());
    }

    #[test]
    fn a_view_filters_and_sorts_the_sub_pages() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(
            &mut vault,
            "p/a.md",
            "---\ntitle: A\nstatus: done\nn: 3\n---\n",
        );
        put(
            &mut vault,
            "p/b.md",
            "---\ntitle: B\nstatus: active\nn: 10\n---\n",
        );
        put(&mut vault, "p/c.md", "---\ntitle: C\nn: 1\n---\n");
        let page = path("p.md");
        let all = vault.view_pages(&page, query(&[], &[])).unwrap();
        assert_eq!((titles(&all), all.total), (vec!["A", "B", "C"], 3));

        let not_done = [ViewFilter {
            property: "status".into(),
            condition: Condition::IsNot("done".into()),
        }];
        let by_n = [ViewSort {
            property: "n".into(),
            descending: true,
        }];
        let kept = vault.view_pages(&page, query(&not_done, &by_n)).unwrap();
        assert_eq!((titles(&kept), kept.total), (vec!["B", "C"], 3));

        let search = ViewQuery {
            search: "activ",
            ..query(&[], &[])
        };
        assert_eq!(titles(&vault.view_pages(&page, search).unwrap()), ["B"]);
    }

    #[test]
    fn relations_name_their_pages_and_gallery_cards_find_a_picture_and_words() {
        let (_dir, mut vault) = vault();
        put(
            &mut vault,
            "people/ann.md",
            "---\ntitle: Ann Lee\nicon: 🌱\n---\n",
        );
        put(&mut vault, "p.md", "# P\n");
        put(
            &mut vault,
            "p/a.md",
            "---\ntitle: A\nowner: \"[[people/ann]]\"\nhelp: [\"[[people/gone|Gone]]\"]\n---\n\
             # A\n\nFirst words here.\n\n![[0123456789ab.png|Shot]]\n",
        );
        put(
            &mut vault,
            "p/b.md",
            "---\ntitle: B\ncover: abcdef012345.jpg\n---\n![[0123456789ab.pdf]]\n",
        );
        let cards = ViewQuery {
            previews: true,
            ..query(&[], &[])
        };
        let pages = vault.view_pages(&path("p.md"), cards).unwrap().pages;
        let (key, ann) = &pages[0].relations[1];
        assert_eq!(key, "owner");
        assert_eq!(
            ann[0],
            RelatedPage {
                slug: "people/ann".into(),
                path: Some("people/ann.md".into()),
                title: "Ann Lee".into(),
                icon: Some("🌱".into()),
            }
        );
        let gone = &pages[0].relations[0].1[0];
        assert_eq!((gone.path.as_ref(), gone.title.as_str()), (None, "Gone"));
        assert_eq!(
            pages[0].preview,
            Some(PagePreview {
                image: Some(".attachments/0123456789ab.png".into()),
                excerpt: "A First words here.".into(),
            })
        );
        let b = pages[1].preview.as_ref().unwrap();
        assert_eq!(b.image.as_deref(), Some(".attachments/abcdef012345.jpg"));
        assert_eq!(b.excerpt, "");
    }
}
