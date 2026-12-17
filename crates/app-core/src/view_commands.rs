// A page's saved folder views (docs/03 §4 item 3): the views in `<page>.views.yaml`, and the
// sub-pages one of them keeps, filtered and sorted by vault-core from the index.

use vault_core::{
    DeletedProperty, PropertyDef, RelatedPage, SavedView, VaultError, ViewFilter, ViewPage,
    ViewQuery, ViewSort, YamlValue,
};

use crate::App;
use crate::commands::{CommandResult, human, side_note, version_hash, writing};
use crate::sides::{Side, Sides};

const ATTACHMENTS_PREFIX: &str = ".attachments/";

// A page's views and its sub-pages' own properties; `rev` the views file's, None when it has
// none yet, to save over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSet {
    pub views: Vec<SavedView>,
    pub properties: Vec<PropertyDef>,
    pub warnings: Vec<String>,
    pub rev: Option<String>,
}

// What deleting a property took, to put back: each sub-page's value as JSON, by its path in
// the folder page's vault.
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedEntry {
    pub property: PropertyDef,
    pub at: usize,
    pub views: Vec<SavedView>,
    pub values: Vec<(String, serde_json::Value)>,
}

// What a view asks for; `previews` adds each page's gallery card.
#[derive(Clone, Debug, Default)]
pub struct ViewRequest {
    pub filters: Vec<ViewFilter>,
    pub sorts: Vec<ViewSort>,
    pub search: String,
    pub previews: bool,
}

// A page a relation names; `path` as the window names it, None when there's no such page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedEntry {
    pub path: Option<String>,
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationEntry {
    pub property: String,
    pub pages: Vec<RelatedEntry>,
}

// A sub-page as a view shows it: `properties` its frontmatter as a JSON object, `image` the
// attachment its gallery card shows (as an embed names it), `excerpt` the card's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewEntry {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev: String,
    pub properties: String,
    pub relations: Vec<RelationEntry>,
    pub image: Option<String>,
    pub excerpt: Option<String>,
}

// `total`: sub-pages before the view's filters; `more`: past the most a view lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewList {
    pub pages: Vec<ViewEntry>,
    pub total: usize,
    pub more: bool,
}

impl App {
    pub async fn folder_views(&self, path: String) -> CommandResult<ViewSet> {
        folder_views_on(&self.sides, path).await
    }

    pub async fn save_folder_views(
        &self,
        path: String,
        views: Vec<SavedView>,
        rev: Option<String>,
    ) -> CommandResult<Option<String>> {
        save_folder_views_on(&self.sides, path, views, rev).await
    }

    pub async fn view_pages(&self, path: String, request: ViewRequest) -> CommandResult<ViewList> {
        view_pages_on(&self.sides, path, request).await
    }

    // Adds a property to the sub-pages of the page at `path`, or changes the type or choices
    // of the one by its name.
    pub async fn define_property(&self, path: String, property: PropertyDef) -> CommandResult<()> {
        define_property_on(&self.sides, path, property).await
    }

    // Renames a property of the page's sub-pages, with every value and view naming it.
    pub async fn rename_property(
        &self,
        path: String,
        from: String,
        to: String,
    ) -> CommandResult<()> {
        let (side, path) = side_note(&path)?;
        writing(&self.sides, &side)?
            .run(move |vault| vault.rename_property(&path, &from, &to, &human()))
            .await??;
        Ok(())
    }

    // Deletes a property of the page's sub-pages, with every value and view mention of it.
    pub async fn delete_property(&self, path: String, name: String) -> CommandResult<DeletedEntry> {
        delete_property_on(&self.sides, path, name).await
    }

    // Puts a deleted property back as `delete_property` took it.
    pub async fn restore_property(&self, path: String, deleted: DeletedEntry) -> CommandResult<()> {
        restore_property_on(&self.sides, path, deleted).await
    }
}

async fn define_property_on(
    sides: &Sides,
    path: String,
    property: PropertyDef,
) -> CommandResult<()> {
    let (side, path) = side_note(&path)?;
    writing(sides, &side)?
        .run(move |vault| vault.define_property(&path, &property, &human()))
        .await??;
    Ok(())
}

async fn delete_property_on(
    sides: &Sides,
    path: String,
    name: String,
) -> CommandResult<DeletedEntry> {
    let (side, path) = side_note(&path)?;
    let deleted = writing(sides, &side)?
        .run(move |vault| vault.delete_property(&path, &name, &human()))
        .await??;
    let values = deleted
        .values
        .into_iter()
        .map(|(path, value)| {
            let json = serde_json::to_value(value).map_err(|_| VaultError::FrontmatterInvalid);
            Ok((path, json?))
        })
        .collect::<vault_core::Result<_>>()?;
    Ok(DeletedEntry {
        property: deleted.property,
        at: deleted.at,
        views: deleted.views,
        values,
    })
}

async fn restore_property_on(
    sides: &Sides,
    path: String,
    deleted: DeletedEntry,
) -> CommandResult<()> {
    let (side, path) = side_note(&path)?;
    let values = deleted
        .values
        .into_iter()
        .map(|(path, json)| {
            let value = serde_json::from_value::<YamlValue>(json)
                .map_err(|_| VaultError::FrontmatterInvalid);
            Ok((path, value?))
        })
        .collect::<vault_core::Result<_>>()?;
    let deleted = DeletedProperty {
        property: deleted.property,
        at: deleted.at,
        views: deleted.views,
        values,
    };
    writing(sides, &side)?
        .run(move |vault| vault.restore_property(&path, &deleted, &human()))
        .await??;
    Ok(())
}

// The saved views of the page at `path`; a file that can't be read gives warnings.
async fn folder_views_on(sides: &Sides, path: String) -> CommandResult<ViewSet> {
    let (side, path) = side_note(&path)?;
    let read = sides
        .get(&side)
        .run(move |vault| vault.folder_views(&path))
        .await??;
    Ok(ViewSet {
        views: read.views,
        properties: read.properties,
        warnings: read.warnings,
        rev: read.rev.map(|rev| rev.as_str().to_owned()),
    })
}

// Writes `views` over the views file at `rev` (None when it has none yet); the new rev, None
// once no views are left. STALE_REV if the file changed since.
async fn save_folder_views_on(
    sides: &Sides,
    path: String,
    views: Vec<SavedView>,
    rev: Option<String>,
) -> CommandResult<Option<String>> {
    let (side, path) = side_note(&path)?;
    let expected = rev.as_deref().map(version_hash).transpose()?;
    let rev = writing(sides, &side)?
        .run(move |vault| vault.save_folder_views(&path, &views, expected.as_ref(), &human()))
        .await??;
    Ok(rev.map(|rev| rev.as_str().to_owned()))
}

// The sub-pages of the page at `path` that `request` keeps, in its order.
async fn view_pages_on(
    sides: &Sides,
    path: String,
    request: ViewRequest,
) -> CommandResult<ViewList> {
    let (side, path) = side_note(&path)?;
    let listed = sides
        .get(&side)
        .run(move |vault| {
            let query = ViewQuery {
                filters: &request.filters,
                sorts: &request.sorts,
                search: &request.search,
                previews: request.previews,
            };
            vault.view_pages(&path, query)
        })
        .await??;
    Ok(ViewList {
        pages: listed
            .pages
            .into_iter()
            .map(|page| entry(&side, page))
            .collect(),
        total: listed.total,
        more: listed.more,
    })
}

fn entry(side: &Side, page: ViewPage) -> ViewEntry {
    let (image, excerpt) = match page.preview {
        Some(preview) => (
            preview.image.map(|image| attachment_name(&image)),
            Some(preview.excerpt),
        ),
        None => (None, None),
    };
    ViewEntry {
        path: side.qualify(&page.note.path),
        title: page.note.title,
        icon: page.note.icon,
        rev: page.note.rev_hash.as_str().to_owned(),
        properties: page.note.properties,
        relations: page
            .relations
            .into_iter()
            .map(|(property, pages)| RelationEntry {
                property,
                pages: pages.into_iter().map(|page| related(side, page)).collect(),
            })
            .collect(),
        image,
        excerpt,
    }
}

fn related(side: &Side, page: RelatedPage) -> RelatedEntry {
    RelatedEntry {
        path: page.path.map(|path| side.qualify(&path)),
        title: page.title,
        icon: page.icon,
    }
}

// `.attachments/<name>` as an embed names it.
fn attachment_name(path: &str) -> String {
    path.strip_prefix(ATTACHMENTS_PREFIX)
        .unwrap_or(path)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use vault_core::{Condition, ErrorCode, Vault, VaultService, ViewLayout};

    use super::*;

    fn opened(dir: &tempfile::TempDir, name: &str, files: &[(&str, &str)]) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    fn sides(dir: &tempfile::TempDir) -> Sides {
        let server = opened(
            dir,
            "server",
            &[
                ("people/ann.md", "---\ntitle: Ann\n---\n"),
                ("work.md", "# Work\n"),
                (
                    "work/a.md",
                    "---\ntitle: A\nstatus: active\nowner: \"[[people/ann]]\"\n---\nShip it.\n",
                ),
                ("work/b.md", "---\ntitle: B\nstatus: done\n---\n"),
            ],
        );
        Sides::new(opened(dir, "local", &[]), server).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn views_save_beside_the_page_and_a_stale_save_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let page = "server:work.md".to_owned();
        let none = folder_views_on(&sides, page.clone()).await.unwrap();
        assert_eq!((none.views.len(), none.rev), (0, None));

        let views = vec![SavedView {
            name: "Gallery".into(),
            layout: ViewLayout::Gallery,
            ..SavedView::default()
        }];
        let rev = save_folder_views_on(&sides, page.clone(), views.clone(), None)
            .await
            .unwrap();
        let read = folder_views_on(&sides, page.clone()).await.unwrap();
        assert_eq!((read.views, read.rev.clone()), (views.clone(), rev));

        let old = vault_core::RevHash::of(b"views: []\n").as_str().to_owned();
        let stale = save_folder_views_on(&sides, page, views, Some(old)).await;
        assert_eq!(stale.unwrap_err().code(), ErrorCode::StaleRev);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_deleted_property_comes_back_through_json() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let page = "server:work.md".to_owned();
        let effort = PropertyDef {
            name: "Effort".into(),
            kind: vault_core::PropertyKind::Number,
            choices: Vec::new(),
        };
        sides
            .get(&Side::Server)
            .run(|vault| {
                let path = vault_core::VaultPath::parse("work/a.md").unwrap();
                let edits = [("Effort", Some(YamlValue::from(2.5)))];
                vault.edit_properties(&path, &edits, &human())
            })
            .await
            .unwrap()
            .unwrap();
        define_property_on(&sides, page.clone(), effort.clone())
            .await
            .unwrap();
        let deleted = delete_property_on(&sides, page.clone(), "Effort".into())
            .await
            .unwrap();
        assert_eq!(
            deleted.values,
            [("work/a.md".to_owned(), serde_json::json!(2.5))]
        );
        restore_property_on(&sides, page.clone(), deleted)
            .await
            .unwrap();
        let set = folder_views_on(&sides, page).await.unwrap();
        assert_eq!(set.properties, [effort]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_view_lists_its_pages_on_their_side_with_relations_and_cards() {
        let dir = tempfile::tempdir().unwrap();
        let sides = sides(&dir);
        let request = ViewRequest {
            filters: vec![ViewFilter {
                property: "status".into(),
                condition: Condition::Is("active".into()),
            }],
            previews: true,
            ..ViewRequest::default()
        };
        let listed = view_pages_on(&sides, "server:work.md".to_owned(), request)
            .await
            .unwrap();
        assert_eq!((listed.total, listed.more), (2, false));
        let a = &listed.pages[0];
        assert_eq!(a.path, "server:work/a.md");
        assert_eq!(a.excerpt.as_deref(), Some("Ship it."));
        assert_eq!(
            a.relations,
            [RelationEntry {
                property: "owner".into(),
                pages: vec![RelatedEntry {
                    path: Some("server:people/ann.md".into()),
                    title: "Ann".into(),
                    icon: None,
                }],
            }]
        );
    }
}
