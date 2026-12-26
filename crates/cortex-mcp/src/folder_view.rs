// The kb_folder_view tool: a page's saved views and the sub-pages one keeps.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use serde_json::{Value, json};
use vault_core::{RevHash, SavedView, ViewQuery, view_value};

use crate::params::FolderViewParams;
use crate::reply::{self, ToolError};
use crate::server::{Access, CortexMcp, MAX_TASK_LIMIT};

#[tool_router(router = folder_view_router, vis = "pub(crate)")]
impl CortexMcp {
    #[tool(
        description = "A page's saved folder views and the sub-pages one keeps. Lists every view (name, layout: table, kanban, gallery, list or calendar, filter, sort, show, group: the property a kanban's columns or a list's sections go by, date: the date property a calendar places pages by) from <page>.views.yaml beside the page, the sub-pages' own properties defined there (name, which is the frontmatter key; type: text, number, select, multi-select, date, checkbox or url; a select's choices), warnings for what in that file couldn't be read, and the pages the chosen view keeps in its order (path, title, rev_hash, properties, and relations: properties whose values are [[links]], with the pages they name). Read or edit the views file itself as plain YAML at views_file. Renaming a property there renames only its definition: each sub-page keeps its value under the old key until its frontmatter is edited too."
    )]
    async fn kb_folder_view(
        &self,
        Parameters(params): Parameters<FolderViewParams>,
    ) -> CallToolResult {
        let limit = params.limit.min(MAX_TASK_LIMIT);
        let result = self
            .on_parsed(
                &params.path,
                Access::Read,
                move |vault, _, side, path, lens| {
                    if lens.is_some() {
                        let message = "saved views aren't shared with guests";
                        return Err(ToolError::Invalid(message.to_owned()));
                    }
                    let saved = vault.folder_views(&path)?;
                    let chosen = match &params.view {
                        Some(name) => Some(
                            saved
                                .views
                                .iter()
                                .find(|view| view.name.to_lowercase() == name.trim().to_lowercase())
                                .ok_or_else(|| {
                                    ToolError::Invalid(format!("{} has no view called {name}", path.as_str()))
                                })?,
                        ),
                        None => saved.views.first(),
                    };
                    let (filters, sorts) = chosen
                        .map(|view| (view.filters.as_slice(), view.sorts.as_slice()))
                        .unwrap_or_default();
                    let query = ViewQuery {
                        filters,
                        sorts,
                        search: "",
                        previews: false,
                    };
                    let listed = vault.view_pages(&path, query)?;
                    let views_text = |view: &SavedView| -> Value {
                        serde_json::to_value(view_value(view)).unwrap_or(Value::Null)
                    };
                    let pages: Vec<Value> = listed
                        .pages
                        .iter()
                        .take(limit)
                        .map(|page| {
                            let relations: serde_json::Map<String, Value> = page
                                .relations
                                .iter()
                                .map(|(key, pages)| {
                                    let named = pages
                                        .iter()
                                        .map(|page| {
                                            json!({
                                                "path": page.path.as_deref().map(|path| side.name(path)),
                                                "title": page.title,
                                            })
                                        })
                                        .collect();
                                    (key.clone(), Value::Array(named))
                                })
                                .collect();
                            json!({
                                "path": side.name(&page.note.path),
                                "title": page.note.title,
                                "rev_hash": page.note.rev_hash.as_str(),
                                "properties": serde_json::from_str::<Value>(&page.note.properties)
                                    .unwrap_or(Value::Null),
                                "relations": relations,
                            })
                        })
                        .collect();
                    Ok(json!({
                        "path": side.name(path.as_str()),
                        "views_file": path.views_file().map(|file| side.name(file.as_str())),
                        "views_rev_hash": saved.rev.as_ref().map(RevHash::as_str),
                        "views": saved.views.iter().map(views_text).collect::<Vec<Value>>(),
                        "properties": saved.properties.iter().map(|property| json!({
                            "name": property.name,
                            "type": property.kind.as_str(),
                            "choices": property.choices,
                        })).collect::<Vec<Value>>(),
                        "warnings": saved.warnings,
                        "view": chosen.map(|view| view.name.clone()),
                        "total": listed.total,
                        "kept": listed.pages.len(),
                        "pages": pages,
                    }))
                },
            )
            .await;
        reply::json(result)
    }
}
