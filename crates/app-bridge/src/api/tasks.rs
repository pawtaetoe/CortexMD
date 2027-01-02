// The Tasks view (docs/03 §4, Tasks): every marked task line (one with a date, a priority or
// a tag) on every open side from vault-core's index through app-core, and a new task added to today's note or a page. Ticking one is
// `set_task_done` (views.rs).

use std::sync::Arc;

use app_core::task_commands::{TaskFilter as CoreFilter, TaskItem as CoreItem};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::on_runtime;

// What the view lists.
// - `status`: `open`, `done` or `all`.
// - `due_from`, `due_to`: `YYYY-MM-DD`, inclusive, either open; `no_due` keeps undated ones.
// - `page`: a page path; `tag` without its `#`.
pub struct TaskFilter {
    pub status: String,
    pub due_from: Option<String>,
    pub due_to: Option<String>,
    pub no_due: bool,
    pub page: Option<String>,
    pub tag: Option<String>,
}

// A task line: `title` and `icon` its page's, `rev` the page's hash to tick it with, `line`
// 1-based; `priority` one of highest, high, medium, low, lowest.
pub struct TaskItem {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev: String,
    pub line: u32,
    pub text: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub start: Option<String>,
    pub priority: Option<String>,
    pub tags: Vec<String>,
}

// `more`: more tasks match than the view lists (2,000).
pub struct TaskList {
    pub tasks: Vec<TaskItem>,
    pub more: bool,
}

fn item(task: CoreItem) -> TaskItem {
    TaskItem {
        path: task.path,
        title: task.title,
        icon: task.icon,
        rev: task.rev,
        line: u32::try_from(task.line).unwrap_or(u32::MAX),
        text: task.text,
        done: task.done,
        due: task.due,
        scheduled: task.scheduled,
        start: task.start,
        priority: task.priority,
        tags: task.tags,
    }
}

impl CortexApp {
    // Task lines matching `filter` on every open side, open first by due day, undated last.
    pub async fn tasks(&self, filter: TaskFilter) -> Result<TaskList, BridgeError> {
        let app = Arc::clone(&self.app);
        let filter = CoreFilter {
            status: filter.status,
            due_from: filter.due_from,
            due_to: filter.due_to,
            no_due: filter.no_due,
            page: filter.page,
            tag: filter.tag,
        };
        on_runtime(async move {
            let listed = app.tasks(filter).await?;
            Ok(TaskList {
                tasks: listed.tasks.into_iter().map(item).collect(),
                more: listed.more,
            })
        })
        .await
    }

    // Adds the open task `text`, due on `due` when given, to the end of `page`, or of today's
    // note when None; the page's path.
    pub async fn add_task(
        &self,
        text: String,
        due: Option<String>,
        page: Option<String>,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.add_task(text, due, page).await?) }).await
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

    fn open() -> TaskFilter {
        TaskFilter {
            status: "open".to_owned(),
            due_from: None,
            due_to: None,
            no_due: false,
            page: None,
            tag: None,
        }
    }

    #[test]
    fn a_task_added_to_a_page_lists_with_its_markers_and_ticks() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("CortexMD");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("plan.md"), "---\ntitle: Plan\n---\nIdeas\n").unwrap();
        let app = started(dir.path());
        let (path, listed, left) = runtime().block_on(async {
            let path = app
                .add_task(
                    "Ship ⏫ #Release".to_owned(),
                    Some("2026-12-12".to_owned()),
                    Some("plan.md".to_owned()),
                )
                .await
                .unwrap();
            let listed = app.tasks(open()).await.unwrap();
            let task = &listed.tasks[0];
            app.set_task_done(task.path.clone(), task.rev.clone(), task.line, true)
                .await
                .unwrap();
            (path, listed, app.tasks(open()).await.unwrap().tasks.len())
        });
        assert_eq!(path, "plan.md");
        let task = &listed.tasks[0];
        assert_eq!(
            (task.title.as_str(), task.text.as_str()),
            ("Plan", "Ship #Release")
        );
        assert_eq!(task.due.as_deref(), Some("2026-12-12"));
        assert_eq!(task.priority.as_deref(), Some("high"));
        assert_eq!(task.tags, ["release"]);
        assert!(!listed.more);
        assert_eq!(left, 0);
    }
}
