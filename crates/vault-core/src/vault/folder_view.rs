// A page's sub-pages as its folder views list them (docs/03 §4 item 3), read from the index
// alone, never from the files, and the page's saved views beside it.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::{Vault, sub_page_folder, with_properties};
use crate::error::{Result, VaultError};
use crate::index::index_db::{FolderNote, NoteListing, NotePreview};
use crate::notes::actor::Actor;
use crate::notes::envelope::Envelope;
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;
use crate::notes::property_defs::{
    PropertyDef, drop_from_views, name_problem, properties_problem, rename_in_views,
    restore_in_views, same_name,
};
use crate::notes::view_rows::{RelationLink, ViewRow, excerpt, relations};
use crate::notes::views::{
    SavedView, ViewFilter, ViewSort, ViewsFile, read_views, views_problem, views_yaml,
};
use crate::notes::yaml::read_yaml;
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

// A page's saved views, its sub-pages' own properties, what in their file couldn't be read,
// and the file's rev (None when the page has no views file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderViews {
    pub views: Vec<SavedView>,
    pub properties: Vec<PropertyDef>,
    pub warnings: Vec<String>,
    pub rev: Option<RevHash>,
}

// What deleting a property took away, for `restore_property` to put back: its definition and
// place, the views as they were, and each sub-page's value by path, as YAML text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedProperty {
    pub property: PropertyDef,
    pub at: usize,
    pub views: Vec<SavedView>,
    pub values: Vec<(String, String)>,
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
        let (_, read, rev) = self.views_now(page)?;
        Ok(FolderViews {
            views: read.views,
            properties: read.properties,
            warnings: read.warnings,
            rev,
        })
    }

    // The views file of the note at `page` as it is now: its path, what it holds, its rev.
    fn views_now(&self, page: &VaultPath) -> Result<(VaultPath, ViewsFile, Option<RevHash>)> {
        let file = views_file(page)?;
        let (bytes, rev) = match self.read(&file) {
            Ok(read) => read,
            Err(VaultError::NotFound(_)) => return Ok((file, ViewsFile::default(), None)),
            Err(error) => return Err(error),
        };
        let name = file.segments().last().unwrap_or_default();
        let read = match std::str::from_utf8(&bytes) {
            Ok(text) => read_views(text, name),
            Err(_) => ViewsFile {
                warnings: vec![format!("{name} isn’t text, so its views can’t be read.")],
                damaged: true,
                ..ViewsFile::default()
            },
        };
        Ok((file, read, Some(rev)))
    }

    // The views file as `views_now` reads it, to change its properties: refused when it
    // couldn't be read, as writing it back would lose what it holds.
    fn views_to_change(&self, page: &VaultPath) -> Result<(VaultPath, ViewsFile, Option<RevHash>)> {
        let now = self.views_now(page)?;
        if now.1.damaged {
            return Err(invalid(
                page,
                "the page’s saved views file can’t be read; fix it or remove it first",
            ));
        }
        Ok(now)
    }

    // Writes `views` as the note at `page`'s views file over the version `expected` (None
    // for a new file), keeping the file's properties; a file left with neither is removed.
    // Returns the file's new rev.
    pub fn save_folder_views(
        &mut self,
        page: &VaultPath,
        views: &[SavedView],
        expected: Option<&RevHash>,
        actor: &Actor,
    ) -> Result<Option<RevHash>> {
        if let Some(reason) = views_problem(views) {
            return Err(invalid(page, reason));
        }
        self.must_exist(page)?;
        let (file, mut read, _) = self.views_now(page)?;
        read.views = views.to_vec();
        let Some(change) = file_change(file, &read, expected.cloned()) else {
            return Ok(None);
        };
        self.commit_one(vec![change], actor)
    }

    // Adds `property` to the sub-pages of the note at `page`, or changes the type or choices
    // of the one by its name; the pages' values stay as they are.
    pub fn define_property(
        &mut self,
        page: &VaultPath,
        property: &PropertyDef,
        actor: &Actor,
    ) -> Result<Option<RevHash>> {
        self.must_exist(page)?;
        let (file, mut read, rev) = self.views_to_change(page)?;
        let property = PropertyDef {
            name: property.name.trim().to_owned(),
            ..property.clone()
        };
        match read.properties.iter().position(|p| p.name == property.name) {
            Some(at) => read.properties[at] = property,
            None => {
                if let Some(reason) = name_problem(&property.name, &read.properties) {
                    return Err(invalid(page, reason));
                }
                read.properties.push(property);
            }
        }
        if let Some(reason) = properties_problem(&read.properties) {
            return Err(invalid(page, reason));
        }
        let change = file_change(file, &read, rev);
        self.commit_one(change.into_iter().collect(), actor)
    }

    // Renames property `from` of the note at `page`'s sub-pages to `to`, in one write: its
    // definition, every view naming it, and the key in each sub-page that has it.
    pub fn rename_property(
        &mut self,
        page: &VaultPath,
        from: &str,
        to: &str,
        actor: &Actor,
    ) -> Result<()> {
        self.must_exist(page)?;
        let to = to.trim();
        let (file, mut read, rev) = self.views_to_change(page)?;
        let at = defined_at(page, &read, from)?;
        if from == to {
            return Ok(());
        }
        let others: Vec<PropertyDef> = read
            .properties
            .iter()
            .filter(|property| property.name != from)
            .cloned()
            .collect();
        if let Some(reason) = name_problem(to, &others) {
            return Err(invalid(page, reason));
        }
        // A sub-page's own value under the new name, in any case, would read as the renamed
        // property's. Its value under `from` is the one that moves, so a case-only rename works.
        let collides = |key: &str| key != from && same_name(key, to);
        if let Some((path, ..)) = self.holding_where(page, collides)?.first() {
            return Err(invalid(
                path,
                "a sub-page already has a property by that name",
            ));
        }
        read.properties[at].name = to.to_owned();
        rename_in_views(&mut read.views, from, to);
        let mut changes = Vec::new();
        for (path, text, rev, value) in self.holding(page, from)? {
            let edits = [(from, None), (to, Some(value))];
            changes.push(page_change(path, &text, rev, &edits)?);
        }
        changes.extend(file_change(file, &read, rev));
        self.commit_one(changes, actor).map(|_| ())
    }

    // Deletes property `name` of the note at `page`'s sub-pages, in one write: its definition,
    // every view's mention of it, and its value in each sub-page. What was taken comes back,
    // for `restore_property`.
    pub fn delete_property(
        &mut self,
        page: &VaultPath,
        name: &str,
        actor: &Actor,
    ) -> Result<DeletedProperty> {
        self.must_exist(page)?;
        let (file, mut read, rev) = self.views_to_change(page)?;
        let at = defined_at(page, &read, name)?;
        let property = read.properties.remove(at);
        let views = read.views.clone();
        drop_from_views(&mut read.views, name);
        let mut changes = Vec::new();
        let mut values = Vec::new();
        for (path, text, rev, value) in self.holding(page, name)? {
            // Turned to text before anything is written, so a value that can't be kept stops it.
            let kept =
                serde_norway::to_string(&value).map_err(|_| VaultError::FrontmatterInvalid)?;
            read_yaml::<serde_norway::Value>(&kept).map_err(|_| VaultError::FrontmatterInvalid)?;
            changes.push(page_change(path.clone(), &text, rev, &[(name, None)])?);
            values.push((path.as_str().to_owned(), kept));
        }
        changes.extend(file_change(file, &read, rev));
        self.commit_one(changes, actor)?;
        Ok(DeletedProperty {
            property,
            at,
            views,
            values,
        })
    }

    // Puts a deleted property back as `delete_property` took it: its definition in its place,
    // the views' mentions of it, and its value in each sub-page still there without one.
    // Other changes to the views since stay.
    pub fn restore_property(
        &mut self,
        page: &VaultPath,
        deleted: &DeletedProperty,
        actor: &Actor,
    ) -> Result<()> {
        self.must_exist(page)?;
        let (file, mut read, rev) = self.views_to_change(page)?;
        let name = deleted.property.name.as_str();
        if let Some(reason) = name_problem(name, &read.properties) {
            return Err(invalid(page, reason));
        }
        let at = deleted.at.min(read.properties.len());
        read.properties.insert(at, deleted.property.clone());
        restore_in_views(&mut read.views, &deleted.views, name);
        let mut changes = Vec::new();
        for (path, value) in &deleted.values {
            let value: serde_norway::Value =
                read_yaml(value).map_err(|_| VaultError::FrontmatterInvalid)?;
            let path = VaultPath::parse(path)?;
            let (text, rev) = match self.read_text(&path) {
                Ok(read) => read,
                Err(VaultError::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            let has = Envelope::split(&text)
                .frontmatter_map()
                .is_some_and(|map| map.contains_key(name));
            if !has {
                let edits = [(name, Some(value))];
                changes.push(page_change(path, &text, rev, &edits)?);
            }
        }
        changes.extend(file_change(file, &read, rev));
        self.commit_one(changes, actor).map(|_| ())
    }

    // Each sub-page of the note at `page` whose frontmatter has `key`: its path, text, rev
    // and the value as written.
    fn holding(
        &self,
        page: &VaultPath,
        key: &str,
    ) -> Result<Vec<(VaultPath, String, RevHash, serde_norway::Value)>> {
        self.holding_where(page, |held| held == key)
    }

    // Each sub-page of the note at `page` whose frontmatter has a key `matches` accepts: its
    // path, text, rev and the first such key's value as written.
    fn holding_where(
        &self,
        page: &VaultPath,
        matches: impl Fn(&str) -> bool,
    ) -> Result<Vec<(VaultPath, String, RevHash, serde_norway::Value)>> {
        let folder = sub_page_folder(page)?;
        let mut held = Vec::new();
        for note in self.indexer.folder_notes(folder, i64::MAX as usize)? {
            let indexed = serde_json::from_str::<Map<String, Value>>(&note.properties);
            if !indexed.is_ok_and(|properties| properties.keys().any(|key| matches(key))) {
                continue;
            }
            let path = VaultPath::parse(&note.path)?;
            let (text, rev) = self.read_text(&path)?;
            let value = Envelope::split(&text).frontmatter_map().and_then(|map| {
                map.iter()
                    .find(|(key, _)| key.as_str().is_some_and(&matches))
                    .map(|(_, value)| value.clone())
            });
            if let Some(value) = value {
                held.push((path, text, rev, value));
            }
        }
        Ok(held)
    }

    fn must_exist(&self, page: &VaultPath) -> Result<()> {
        match self.indexer.note_listing(page.as_str())? {
            Some(_) => Ok(()),
            None => Err(VaultError::NotFound(page.as_str().to_owned())),
        }
    }

    // Commits `changes` together; the first one's new rev.
    fn commit_one(&mut self, changes: Vec<Change>, actor: &Actor) -> Result<Option<RevHash>> {
        if changes.is_empty() {
            return Ok(None);
        }
        Ok(self.commit(changes, actor)?.into_iter().flatten().next())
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
            // A select sorts in its choices' order.
            let defined = self.views_now(page)?.1.properties;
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
                a.compare_with(&b, query.sorts, &defined)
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

fn invalid(path: &VaultPath, reason: &'static str) -> VaultError {
    VaultError::PathInvalid {
        path: path.as_str().to_owned(),
        reason,
    }
}

// Where property `name` is defined in `read`; NOT_FOUND when it isn't.
fn defined_at(page: &VaultPath, read: &ViewsFile, name: &str) -> Result<usize> {
    read.properties
        .iter()
        .position(|property| property.name == name)
        .ok_or_else(|| VaultError::NotFound(format!("the property {name} of {}", page.as_str())))
}

// The views file written as `read` over `rev`; removed once it holds no views or properties,
// and nothing to do when there was none.
fn file_change(path: VaultPath, read: &ViewsFile, rev: Option<RevHash>) -> Option<Change<'static>> {
    if read.views.is_empty() && read.properties.is_empty() {
        return rev.map(|expected| Change::Delete {
            path,
            expected,
            op: None,
        });
    }
    Some(Change::Write {
        path,
        bytes: views_yaml(&read.views, &read.properties).into_bytes(),
        expected: rev,
        op: None,
    })
}

// A sub-page's text at `rev` with frontmatter keys set or removed.
fn page_change(
    path: VaultPath,
    text: &str,
    rev: RevHash,
    edits: &[(&str, Option<serde_norway::Value>)],
) -> Result<Change<'static>> {
    let edited = with_properties(&path, text, edits)?;
    Ok(Change::Write {
        path,
        bytes: edited.into_bytes(),
        expected: Some(rev),
        op: Some(AgentOp::PatchReplace),
    })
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
    use crate::notes::property_defs::PropertyKind;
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

    fn priority() -> PropertyDef {
        PropertyDef {
            name: "Priority".into(),
            kind: PropertyKind::Select,
            choices: vec!["Low".into(), "High".into()],
        }
    }

    fn text_of(vault: &Vault, at: &str) -> String {
        String::from_utf8(vault.read(&path(at)).unwrap().0).unwrap()
    }

    #[test]
    fn a_property_is_defined_beside_the_views_and_kept_when_they_change() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        let read = vault.folder_views(&page).unwrap();
        assert_eq!((read.views.len(), read.properties), (0, vec![priority()]));

        // Changing its type keeps its place; saving views keeps it; no views keeps the file.
        let number = PropertyDef {
            name: "Priority".into(),
            kind: PropertyKind::Number,
            choices: Vec::new(),
        };
        vault.define_property(&page, &number, &me()).unwrap();
        let views = vec![SavedView {
            name: "All".into(),
            ..SavedView::default()
        }];
        let rev = vault.folder_views(&page).unwrap().rev;
        let rev = vault
            .save_folder_views(&page, &views, rev.as_ref(), &me())
            .unwrap();
        vault
            .save_folder_views(&page, &[], rev.as_ref(), &me())
            .unwrap();
        let read = vault.folder_views(&page).unwrap();
        assert_eq!((read.views.len(), read.properties), (0, vec![number]));

        let taken = PropertyDef {
            name: "status".into(),
            ..PropertyDef::default()
        };
        assert!(matches!(
            vault.define_property(&page, &taken, &me()),
            Err(VaultError::PathInvalid { .. })
        ));
    }

    #[test]
    fn values_of_every_type_round_trip_through_frontmatter() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\n---\nBody.\n");
        let a = path("p/a.md");
        let values: [(&str, &str); 7] = [
            ("Note", "Call back: soon"),
            ("Estimate", "2.5"),
            ("Priority", "High"),
            ("Labels", "[Red, 'Blue: dark']"),
            ("Due", "2026-12-20"),
            ("Done", "true"),
            ("Link", "https://example.com/a?b=c#d"),
        ];
        let parsed: Vec<(&str, Option<serde_norway::Value>)> = values
            .iter()
            .map(|(key, yaml)| (*key, Some(serde_norway::from_str(yaml).unwrap())))
            .collect();
        vault.edit_properties(&a, &parsed, &me()).unwrap();
        let text = text_of(&vault, "p/a.md");
        assert!(text.ends_with("---\nBody.\n"), "{text}");
        let map = Envelope::split(&text).frontmatter_map().unwrap();
        for (key, value) in &parsed {
            assert_eq!(map.get(*key), value.as_ref(), "{key} in {text}");
        }
        let note = &vault.sub_pages(&path("p.md")).unwrap().notes[0];
        let json: Value = serde_json::from_str(&note.properties).unwrap();
        assert_eq!(json["Estimate"], serde_json::json!(2.5));
        assert_eq!(json["Done"], Value::Bool(true));
        assert_eq!(json["Due"], Value::from("2026-12-20"));
        assert_eq!(json["Labels"], serde_json::json!(["Red", "Blue: dark"]));
    }

    #[test]
    fn a_rename_moves_every_value_and_view_mention_in_one_write() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nPriority: High\n---\n");
        put(&mut vault, "p/b.md", "---\ntitle: B\n---\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        let views = vec![SavedView {
            name: "Board".into(),
            group: Some("Priority".into()),
            ..SavedView::default()
        }];
        let rev = vault.folder_views(&page).unwrap().rev;
        vault
            .save_folder_views(&page, &views, rev.as_ref(), &me())
            .unwrap();

        vault
            .rename_property(&page, "Priority", "Urgency", &me())
            .unwrap();
        assert_eq!(
            text_of(&vault, "p/a.md"),
            "---\ntitle: A\nUrgency: High\n---\n"
        );
        assert_eq!(text_of(&vault, "p/b.md"), "---\ntitle: B\n---\n");
        let read = vault.folder_views(&page).unwrap();
        assert_eq!(read.properties[0].name, "Urgency");
        assert_eq!(read.views[0].group.as_deref(), Some("Urgency"));

        // Another property's name, or a key a sub-page already holds, is refused, and
        // nothing changes.
        put(
            &mut vault,
            "p/c.md",
            "---\ntitle: C\nOwner: Ann\nSize: 3\n---\n",
        );
        let size = PropertyDef {
            name: "Size".into(),
            ..PropertyDef::default()
        };
        vault.define_property(&page, &size, &me()).unwrap();
        assert!(
            vault
                .rename_property(&page, "Size", "Urgency", &me())
                .is_err()
        );
        assert!(
            vault
                .rename_property(&page, "Size", "Owner", &me())
                .is_err()
        );
        assert!(text_of(&vault, "p/c.md").contains("Size: 3"));
        assert_eq!(
            vault.folder_views(&page).unwrap().properties[1].name,
            "Size"
        );
    }

    #[test]
    fn a_deleted_property_comes_back_as_it_was() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(
            &mut vault,
            "p/a.md",
            "---\ntitle: A\nPriority: High\n---\nA.\n",
        );
        put(&mut vault, "p/b.md", "---\ntitle: B\nPriority: Low\n---\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        let views = vec![SavedView {
            name: "High".into(),
            filters: vec![ViewFilter {
                property: "Priority".into(),
                condition: Condition::Is("High".into()),
            }],
            ..SavedView::default()
        }];
        let rev = vault.folder_views(&page).unwrap().rev;
        vault
            .save_folder_views(&page, &views, rev.as_ref(), &me())
            .unwrap();

        let deleted = vault.delete_property(&page, "Priority", &me()).unwrap();
        assert_eq!(deleted.values.len(), 2);
        assert_eq!(text_of(&vault, "p/a.md"), "---\ntitle: A\n---\nA.\n");
        let read = vault.folder_views(&page).unwrap();
        assert!(read.properties.is_empty());
        assert!(read.views[0].filters.is_empty());

        vault.restore_property(&page, &deleted, &me()).unwrap();
        assert_eq!(
            text_of(&vault, "p/a.md"),
            "---\ntitle: A\nPriority: High\n---\nA.\n"
        );
        let read = vault.folder_views(&page).unwrap();
        assert_eq!((read.properties, read.views), (vec![priority()], views));
        assert!(matches!(
            vault.delete_property(&page, "Missing", &me()),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn an_undo_puts_back_only_the_deleted_propertys_mentions() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nA: 1\nB: 2\n---\n");
        let page = path("p.md");
        for name in ["A", "B"] {
            let property = PropertyDef {
                name: name.into(),
                ..PropertyDef::default()
            };
            vault.define_property(&page, &property, &me()).unwrap();
        }
        let filter = |property: &str| ViewFilter {
            property: property.into(),
            condition: Condition::IsNotEmpty,
        };
        let views = vec![SavedView {
            name: "All".into(),
            filters: vec![filter("A"), filter("B")],
            ..SavedView::default()
        }];
        let rev = vault.folder_views(&page).unwrap().rev;
        vault
            .save_folder_views(&page, &views, rev.as_ref(), &me())
            .unwrap();

        let a = vault.delete_property(&page, "A", &me()).unwrap();
        vault.delete_property(&page, "B", &me()).unwrap();
        // A filter added after the deletes stays through the undo.
        let read = vault.folder_views(&page).unwrap();
        let edited = vec![SavedView {
            filters: vec![filter("status")],
            ..read.views[0].clone()
        }];
        vault
            .save_folder_views(&page, &edited, read.rev.as_ref(), &me())
            .unwrap();

        vault.restore_property(&page, &a, &me()).unwrap();
        let read = vault.folder_views(&page).unwrap();
        let filtered: Vec<_> = read.views[0]
            .filters
            .iter()
            .map(|filter| filter.property.as_str())
            .collect();
        assert_eq!(filtered, ["A", "status"]);
        assert_eq!(text_of(&vault, "p/a.md"), "---\ntitle: A\nA: 1\n---\n");
    }

    #[test]
    fn a_value_that_isnt_plain_comes_back_as_it_was() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nScore: .nan\n---\n");
        let page = path("p.md");
        let score = PropertyDef {
            name: "Score".into(),
            kind: PropertyKind::Number,
            choices: Vec::new(),
        };
        vault.define_property(&page, &score, &me()).unwrap();
        let deleted = vault.delete_property(&page, "Score", &me()).unwrap();
        vault.restore_property(&page, &deleted, &me()).unwrap();
        assert_eq!(
            text_of(&vault, "p/a.md"),
            "---\ntitle: A\nScore: .nan\n---\n"
        );
    }

    #[test]
    fn a_rename_onto_a_key_any_sub_page_has_is_refused() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nPriority: High\n---\n");
        put(&mut vault, "p/b.md", "---\ntitle: B\nUrgency: Low\n---\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        assert!(matches!(
            vault.rename_property(&page, "Priority", "Urgency", &me()),
            Err(VaultError::PathInvalid { .. })
        ));
        assert!(text_of(&vault, "p/a.md").contains("Priority: High"));
        assert_eq!(
            vault.folder_views(&page).unwrap().properties[0].name,
            "Priority"
        );
    }

    #[test]
    fn renaming_onto_a_sub_page_key_in_another_case_is_refused() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nPriority: High\n---\n");
        put(&mut vault, "p/b.md", "---\ntitle: B\nurgency: Low\n---\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        assert!(matches!(
            vault.rename_property(&page, "Priority", "Urgency", &me()),
            Err(VaultError::PathInvalid { .. })
        ));
        assert_eq!(
            text_of(&vault, "p/a.md"),
            "---\ntitle: A\nPriority: High\n---\n"
        );
        assert_eq!(
            vault.folder_views(&page).unwrap().properties[0].name,
            "Priority"
        );
    }

    #[test]
    fn a_case_only_rename_moves_each_sub_page_value() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\npriority: High\n---\n");
        put(&mut vault, "p/b.md", "---\ntitle: B\n---\n");
        let page = path("p.md");
        let lower = PropertyDef {
            name: "priority".into(),
            ..priority()
        };
        vault.define_property(&page, &lower, &me()).unwrap();
        vault
            .rename_property(&page, "priority", "Priority", &me())
            .unwrap();
        assert_eq!(
            text_of(&vault, "p/a.md"),
            "---\ntitle: A\nPriority: High\n---\n"
        );
        assert_eq!(text_of(&vault, "p/b.md"), "---\ntitle: B\n---\n");
        assert_eq!(
            vault.folder_views(&page).unwrap().properties[0].name,
            "Priority"
        );
    }

    #[test]
    fn property_changes_leave_a_views_file_that_cant_be_read_alone() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nPriority: High\n---\n");
        let page = path("p.md");
        vault.define_property(&page, &priority(), &me()).unwrap();
        let deleted = vault.delete_property(&page, "Priority", &me()).unwrap();
        let broken = "views: [oops\nproperties:\n- name: Priority\n";
        put(&mut vault, "p.views.yaml", broken);

        let refused = [
            vault.define_property(&page, &priority(), &me()).map(|_| ()),
            vault.rename_property(&page, "Priority", "Urgency", &me()),
            vault.delete_property(&page, "Priority", &me()).map(|_| ()),
            vault.restore_property(&page, &deleted, &me()),
        ];
        for result in refused {
            assert!(matches!(result, Err(VaultError::PathInvalid { .. })));
        }
        assert_eq!(text_of(&vault, "p.views.yaml"), broken);
        assert_eq!(text_of(&vault, "p/a.md"), "---\ntitle: A\n---\n");
    }

    #[test]
    fn a_select_sorts_in_its_choices_order() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "p.md", "# P\n");
        put(&mut vault, "p/a.md", "---\ntitle: A\nPriority: Low\n---\n");
        put(&mut vault, "p/b.md", "---\ntitle: B\nPriority: High\n---\n");
        put(&mut vault, "p/c.md", "---\ntitle: C\n---\n");
        let page = path("p.md");
        let by = [ViewSort {
            property: "Priority".into(),
            descending: false,
        }];
        let before = vault.view_pages(&page, query(&[], &by)).unwrap();
        assert_eq!(titles(&before), ["B", "A", "C"]);
        let low_first = PropertyDef {
            choices: vec!["Low".into(), "High".into()],
            ..priority()
        };
        vault.define_property(&page, &low_first, &me()).unwrap();
        let after = vault.view_pages(&page, query(&[], &by)).unwrap();
        assert_eq!(titles(&after), ["A", "B", "C"]);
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
