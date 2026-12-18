// A page's saved folder views (docs/03 §4 item 3): the named views in `<page>.views.yaml`
// beside it, and the sub-pages one keeps, filtered and sorted in vault-core.

use std::sync::Arc;

use app_core::vault_core::{
    Condition, PropertyDef, PropertyKind, SavedView, ViewFilter, ViewLayout, ViewSort,
    property_name_problem as name_problem,
};
use app_core::view_commands::{
    DeletedEntry, RelatedEntry, RelationEntry, ViewEntry, ViewList, ViewRequest, ViewSet,
};
use flutter_rust_bridge::frb;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{invalid, on_runtime};

// One filter: `condition` is one of is, is not, contains, is empty, is not empty, before,
// after, checked or unchecked; `value` the text or `YYYY-MM-DD` day the first five and the
// date ones compare with.
pub struct FolderViewFilter {
    pub property: String,
    pub condition: String,
    pub value: Option<String>,
}

pub struct FolderViewSort {
    pub property: String,
    pub descending: bool,
}

// A saved view: `layout` table, kanban, gallery, list or calendar; `shown` (the file's `show`)
// None for the layout's default properties; `group` None for a kanban by status or a list
// without sections; `date` None for a calendar on the first date property.
pub struct SavedFolderView {
    pub name: String,
    pub layout: String,
    pub filters: Vec<FolderViewFilter>,
    pub sorts: Vec<FolderViewSort>,
    pub shown: Option<Vec<String>>,
    pub group: Option<String>,
    pub date: Option<String>,
}

// A page's views, its sub-pages' own properties, what in their file couldn't be read, and the
// file's rev to save over (None when it has none yet).
pub struct FolderViewSet {
    pub views: Vec<SavedFolderView>,
    pub properties: Vec<PropertyDefinition>,
    pub warnings: Vec<String>,
    pub rev: Option<String>,
}

// A property a page gives its sub-pages: `name` is also their frontmatter key; `kind` one of
// text, number, select, multi-select, date, checkbox or url; `choices` a select's, in order.
pub struct PropertyDefinition {
    pub name: String,
    pub kind: String,
    pub choices: Vec<String>,
}

// One sub-page's value of a deleted property, as YAML text.
pub struct PropertyValueAt {
    pub path: String,
    pub value_yaml: String,
}

// What deleting a property took (its definition and place, the views as they were, and each
// sub-page's value), handed back whole to put it back.
pub struct DeletedFolderProperty {
    pub property: PropertyDefinition,
    pub at: u32,
    pub views: Vec<SavedFolderView>,
    pub values: Vec<PropertyValueAt>,
}

// A page a relation property names; `path` None when there is no such page.
pub struct RelatedPage {
    pub path: Option<String>,
    pub title: String,
    pub icon: Option<String>,
}

pub struct PageRelation {
    pub property: String,
    pub pages: Vec<RelatedPage>,
}

// A sub-page as a view shows it: `properties_json` its frontmatter as a JSON object;
// `image` the attachment its gallery card shows, as an embed names it, and `excerpt` its
// words, both only when previews were asked for.
pub struct ViewRow {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev: String,
    pub properties_json: String,
    pub relations: Vec<PageRelation>,
    pub image: Option<String>,
    pub excerpt: Option<String>,
}

// `total`: sub-pages before the filters; `more`: the page holds more than a view lists.
pub struct ViewRows {
    pub rows: Vec<ViewRow>,
    pub total: u32,
    pub more: bool,
}

fn view_of(view: SavedView) -> SavedFolderView {
    SavedFolderView {
        name: view.name,
        layout: view.layout.as_str().to_owned(),
        filters: view.filters.into_iter().map(filter_of).collect(),
        sorts: view
            .sorts
            .into_iter()
            .map(|sort| FolderViewSort {
                property: sort.property,
                descending: sort.descending,
            })
            .collect(),
        shown: view.show,
        group: view.group,
        date: view.date,
    }
}

fn filter_of(filter: ViewFilter) -> FolderViewFilter {
    let (condition, value) = match filter.condition {
        Condition::Is(text) => ("is", Some(text)),
        Condition::IsNot(text) => ("is not", Some(text)),
        Condition::Contains(text) => ("contains", Some(text)),
        Condition::IsEmpty => ("is empty", None),
        Condition::IsNotEmpty => ("is not empty", None),
        Condition::Before(day) => ("before", Some(day)),
        Condition::After(day) => ("after", Some(day)),
        Condition::Checked => ("checked", None),
        Condition::Unchecked => ("unchecked", None),
    };
    FolderViewFilter {
        property: filter.property,
        condition: condition.to_owned(),
        value,
    }
}

fn saved_view(view: SavedFolderView) -> Result<SavedView, BridgeError> {
    let layout = match view.layout.as_str() {
        "table" => ViewLayout::Table,
        "kanban" => ViewLayout::Kanban,
        "gallery" => ViewLayout::Gallery,
        "list" => ViewLayout::List,
        "calendar" => ViewLayout::Calendar,
        _ => return Err(invalid("That view’s layout isn’t one CortexMD has.")),
    };
    Ok(SavedView {
        name: view.name,
        layout,
        filters: filters_of(view.filters)?,
        sorts: sorts_of(view.sorts),
        show: view.shown,
        group: view.group,
        date: view.date,
    })
}

fn filters_of(filters: Vec<FolderViewFilter>) -> Result<Vec<ViewFilter>, BridgeError> {
    filters
        .into_iter()
        .map(|filter| {
            let value = filter.value.unwrap_or_default();
            let condition = match filter.condition.as_str() {
                "is" => Condition::Is(value),
                "is not" => Condition::IsNot(value),
                "contains" => Condition::Contains(value),
                "is empty" => Condition::IsEmpty,
                "is not empty" => Condition::IsNotEmpty,
                "before" => Condition::Before(value),
                "after" => Condition::After(value),
                "checked" => Condition::Checked,
                "unchecked" => Condition::Unchecked,
                _ => return Err(invalid("That filter’s condition isn’t one CortexMD has.")),
            };
            Ok(ViewFilter {
                property: filter.property,
                condition,
            })
        })
        .collect()
}

fn sorts_of(sorts: Vec<FolderViewSort>) -> Vec<ViewSort> {
    sorts
        .into_iter()
        .map(|sort| ViewSort {
            property: sort.property,
            descending: sort.descending,
        })
        .collect()
}

fn definition_of(property: PropertyDef) -> PropertyDefinition {
    PropertyDefinition {
        name: property.name,
        kind: property.kind.as_str().to_owned(),
        choices: property.choices,
    }
}

fn property_def(property: PropertyDefinition) -> Result<PropertyDef, BridgeError> {
    let kind = PropertyKind::parse(&property.kind)
        .ok_or_else(|| invalid("That property’s type isn’t one CortexMD has."))?;
    Ok(PropertyDef {
        name: property.name,
        kind,
        choices: property.choices,
    })
}

// Why `name` can't name a page's own property beside the ones named `others`, or None when it
// can: vault-core's rules, so the panel says what a save would.
#[frb(sync)]
pub fn property_name_problem(name: String, others: Vec<String>) -> Option<String> {
    let others: Vec<PropertyDef> = others
        .into_iter()
        .map(|name| PropertyDef {
            name,
            ..PropertyDef::default()
        })
        .collect();
    name_problem(&name, &others).map(str::to_owned)
}

fn row_of(entry: ViewEntry) -> ViewRow {
    ViewRow {
        path: entry.path,
        title: entry.title,
        icon: entry.icon,
        rev: entry.rev,
        properties_json: entry.properties,
        relations: entry.relations.into_iter().map(relation_of).collect(),
        image: entry.image,
        excerpt: entry.excerpt,
    }
}

fn relation_of(relation: RelationEntry) -> PageRelation {
    PageRelation {
        property: relation.property,
        pages: relation
            .pages
            .into_iter()
            .map(|page: RelatedEntry| RelatedPage {
                path: page.path,
                title: page.title,
                icon: page.icon,
            })
            .collect(),
    }
}

fn rows_of(list: ViewList) -> ViewRows {
    ViewRows {
        rows: list.pages.into_iter().map(row_of).collect(),
        total: u32::try_from(list.total).unwrap_or(u32::MAX),
        more: list.more,
    }
}

impl CortexApp {
    // The saved views of the page at `path`; a views file that can't be read gives warnings
    // and is left as it is.
    pub async fn folder_views(&self, path: String) -> Result<FolderViewSet, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let set: ViewSet = app.folder_views(path).await?;
            Ok(FolderViewSet {
                views: set.views.into_iter().map(view_of).collect(),
                properties: set.properties.into_iter().map(definition_of).collect(),
                warnings: set.warnings,
                rev: set.rev,
            })
        })
        .await
    }

    // Writes `views` as the page's views over the file at `rev` (None when it has none);
    // the file's new rev, None once no views are left.
    pub async fn save_folder_views(
        &self,
        path: String,
        views: Vec<SavedFolderView>,
        rev: Option<String>,
    ) -> Result<Option<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        let views = views
            .into_iter()
            .map(saved_view)
            .collect::<Result<Vec<_>, _>>()?;
        on_runtime(async move { Ok(app.save_folder_views(path, views, rev).await?) }).await
    }

    // Adds `property` to the sub-pages of the page at `path`, or changes the type or choices of
    // the one by its name; their values stay as they are.
    pub async fn define_property(
        &self,
        path: String,
        property: PropertyDefinition,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let property = property_def(property)?;
        on_runtime(async move { Ok(app.define_property(path, property).await?) }).await
    }

    // Renames property `from` of the page's sub-pages to `to`, with every value and view
    // naming it, in one write.
    pub async fn rename_property(
        &self,
        path: String,
        from: String,
        to: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.rename_property(path, from, to).await?) }).await
    }

    // Deletes property `name` of the page's sub-pages, with every value and view mention of
    // it, in one write; what was taken, for `restore_property`.
    pub async fn delete_property(
        &self,
        path: String,
        name: String,
    ) -> Result<DeletedFolderProperty, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let deleted: DeletedEntry = app.delete_property(path, name).await?;
            Ok(DeletedFolderProperty {
                property: definition_of(deleted.property),
                at: u32::try_from(deleted.at).unwrap_or(u32::MAX),
                views: deleted.views.into_iter().map(view_of).collect(),
                values: deleted
                    .values
                    .into_iter()
                    .map(|(path, value_yaml)| PropertyValueAt { path, value_yaml })
                    .collect(),
            })
        })
        .await
    }

    // Puts back what `delete_property` took.
    pub async fn restore_property(
        &self,
        path: String,
        deleted: DeletedFolderProperty,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let values = deleted
            .values
            .into_iter()
            .map(|value| (value.path, value.value_yaml))
            .collect();
        let deleted = DeletedEntry {
            property: property_def(deleted.property)?,
            at: deleted.at as usize,
            views: deleted
                .views
                .into_iter()
                .map(saved_view)
                .collect::<Result<_, _>>()?,
            values,
        };
        on_runtime(async move { Ok(app.restore_property(path, deleted).await?) }).await
    }

    // The sub-pages of the page at `path` that pass `filters` and hold `search`, in `sorts`'
    // order (by title without), with gallery cards when `previews`.
    pub async fn view_rows(
        &self,
        path: String,
        filters: Vec<FolderViewFilter>,
        sorts: Vec<FolderViewSort>,
        search: String,
        previews: bool,
    ) -> Result<ViewRows, BridgeError> {
        let app = Arc::clone(&self.app);
        let request = ViewRequest {
            filters: filters_of(filters)?,
            sorts: sorts_of(sorts),
            search,
            previews,
        };
        on_runtime(async move { Ok(rows_of(app.view_pages(path, request).await?)) }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::StartPaths;
    use crate::runtime::runtime;

    fn started(dir: &std::path::Path) -> CortexApp {
        CortexApp::start(StartPaths {
            data_dir: dir.join("data").display().to_string(),
            cache_dir: dir.join("cache").display().to_string(),
            home: Some(dir.display().to_string()),
            default_vault: dir.join("CortexMD").display().to_string(),
            isolated: true,
        })
        .unwrap()
    }

    fn write(dir: &std::path::Path, path: &str, text: &str) {
        let file = dir.join("CortexMD").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn board() -> SavedFolderView {
        SavedFolderView {
            name: "Open".to_owned(),
            layout: "list".to_owned(),
            filters: vec![FolderViewFilter {
                property: "status".to_owned(),
                condition: "is not".to_owned(),
                value: Some("done".to_owned()),
            }],
            sorts: vec![FolderViewSort {
                property: "title".to_owned(),
                descending: true,
            }],
            shown: Some(vec!["status".to_owned()]),
            group: None,
            date: None,
        }
    }

    #[test]
    fn views_save_and_read_back_and_their_filters_choose_the_rows() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "work.md", "# Work\n");
        write(
            dir.path(),
            "work/a.md",
            "---\ntitle: A\nstatus: active\n---\n",
        );
        write(dir.path(), "work/b.md", "---\ntitle: B\n---\n");
        write(
            dir.path(),
            "work/c.md",
            "---\ntitle: C\nstatus: done\n---\n",
        );
        let app = started(dir.path());
        let (set, rows) = runtime().block_on(async {
            let rev = app
                .save_folder_views("work.md".to_owned(), vec![board()], None)
                .await
                .unwrap();
            assert!(rev.is_some());
            let set = app.folder_views("work.md".to_owned()).await.unwrap();
            let view = &set.views[0];
            let filters = view
                .filters
                .iter()
                .map(|filter| FolderViewFilter {
                    property: filter.property.clone(),
                    condition: filter.condition.clone(),
                    value: filter.value.clone(),
                })
                .collect();
            let sorts = vec![FolderViewSort {
                property: "title".to_owned(),
                descending: true,
            }];
            let rows = app
                .view_rows("work.md".to_owned(), filters, sorts, String::new(), false)
                .await
                .unwrap();
            (set, rows)
        });
        assert_eq!(set.views[0].layout, "list");
        assert_eq!(set.views[0].filters[0].condition, "is not");
        assert!(set.warnings.is_empty());
        let titles: Vec<_> = rows.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["B", "A"]);
        assert_eq!(rows.total, 3);
    }

    #[test]
    fn a_calendar_view_keeps_its_date_property_beside_the_grouping() {
        let calendar = SavedFolderView {
            layout: "calendar".to_owned(),
            group: Some("Priority".to_owned()),
            date: Some("due".to_owned()),
            ..board()
        };
        let view = saved_view(calendar).unwrap();
        assert_eq!(view.layout, ViewLayout::Calendar);
        let back = view_of(view);
        assert_eq!(back.layout, "calendar");
        assert_eq!(
            (back.group.as_deref(), back.date.as_deref()),
            (Some("Priority"), Some("due"))
        );
    }

    #[test]
    fn a_property_name_is_checked_by_vault_cores_rules() {
        let others = vec!["Effort".to_owned()];
        assert_eq!(property_name_problem("Owner".into(), others.clone()), None);
        for taken in ["", "Status", " effort ", "Two\nlines"] {
            assert!(
                property_name_problem(taken.into(), others.clone()).is_some(),
                "{taken:?}"
            );
        }
    }

    #[test]
    fn a_condition_or_layout_it_doesnt_know_is_refused() {
        let bad_layout = saved_view(SavedFolderView {
            layout: "timeline".to_owned(),
            ..board()
        });
        assert_eq!(bad_layout.unwrap_err().code, "PATH_INVALID");
        let bad_filter = filters_of(vec![FolderViewFilter {
            property: "x".to_owned(),
            condition: "near".to_owned(),
            value: None,
        }]);
        assert_eq!(bad_filter.unwrap_err().code, "PATH_INVALID");
        let bad_kind = property_def(PropertyDefinition {
            name: "Size".to_owned(),
            kind: "colour".to_owned(),
            choices: Vec::new(),
        });
        assert_eq!(bad_kind.err().unwrap().code, "PATH_INVALID");
    }

    #[test]
    fn a_property_is_defined_renamed_deleted_and_put_back() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "work.md", "# Work\n");
        write(
            dir.path(),
            "work/a.md",
            "---\ntitle: A\nPriority: High\n---\n",
        );
        let app = started(dir.path());
        let page = || "work.md".to_owned();
        let set = runtime().block_on(async {
            let priority = PropertyDefinition {
                name: "Priority".to_owned(),
                kind: "select".to_owned(),
                choices: vec!["Low".to_owned(), "High".to_owned()],
            };
            app.define_property(page(), priority).await.unwrap();
            app.rename_property(page(), "Priority".to_owned(), "Urgency".to_owned())
                .await
                .unwrap();
            let deleted = app
                .delete_property(page(), "Urgency".to_owned())
                .await
                .unwrap();
            assert_eq!(deleted.values[0].value_yaml, "High\n");
            assert!(
                app.folder_views(page())
                    .await
                    .unwrap()
                    .properties
                    .is_empty()
            );
            app.restore_property(page(), deleted).await.unwrap();
            app.folder_views(page()).await.unwrap()
        });
        let urgency = &set.properties[0];
        assert_eq!(
            (urgency.name.as_str(), urgency.kind.as_str()),
            ("Urgency", "select")
        );
        assert_eq!(urgency.choices, ["Low", "High"]);
        let text = std::fs::read_to_string(dir.path().join("CortexMD/work/a.md")).unwrap();
        assert_eq!(text, "---\ntitle: A\nUrgency: High\n---\n");
    }
}
