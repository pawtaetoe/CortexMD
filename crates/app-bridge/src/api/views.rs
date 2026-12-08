// The Calendar and a page's Table and Kanban views (docs/03 §4 items 3 and 9), from the index
// through app-core; every change is one of app-core's property writes or page creates.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{
    Created, ListedEvent, ListedFolder, ListedTask, invalid, on_runtime, side_named, typed,
};

// An event page; `end` is `date` for a one-day event, `time` None for an all-day one.
pub struct CalendarEvent {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub date: String,
    pub end: String,
    pub time: Option<String>,
    pub end_time: Option<String>,
}

// A dated task line: `title` its page's, `rev` the page's hash to tick it with, `line` 1-based.
pub struct CalendarTask {
    pub path: String,
    pub title: String,
    pub rev: String,
    pub line: u32,
    pub text: String,
    pub date: String,
    pub done: bool,
}

// What a stretch of days holds; `overdue`: tasks not done and due before today, oldest first.
pub struct CalendarRange {
    pub events: Vec<CalendarEvent>,
    pub tasks: Vec<CalendarTask>,
    pub overdue: Vec<CalendarTask>,
}

// A sub-page in a Table or Kanban view; `properties_json` its frontmatter as a JSON object.
pub struct FolderPage {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev: String,
    pub properties_json: String,
}

// `more`: the page holds more sub-pages than a view lists (2,000).
pub struct FolderPages {
    pub pages: Vec<FolderPage>,
    pub more: bool,
}

// One frontmatter key to set to `value_json` (JSON), or to remove when None.
pub struct PropertyEdit {
    pub key: String,
    pub value_json: Option<String>,
}

fn task(task: ListedTask) -> CalendarTask {
    CalendarTask {
        path: task.path,
        title: task.title,
        rev: task.rev,
        line: task.line,
        text: task.text,
        date: task.date,
        done: task.done,
    }
}

// The new event's frontmatter: its date, and its times when given.
fn event_properties(
    date: String,
    time: Option<String>,
    end_time: Option<String>,
) -> Map<String, Value> {
    let mut properties = Map::new();
    properties.insert("date".to_owned(), date.into());
    if let Some(time) = time {
        properties.insert("time".to_owned(), time.into());
        if let Some(end_time) = end_time {
            properties.insert("end_time".to_owned(), end_time.into());
        }
    }
    properties
}

pub(crate) fn edits_of(edits: Vec<PropertyEdit>) -> Result<Vec<(String, Value)>, BridgeError> {
    edits
        .into_iter()
        .map(|edit| {
            let value = match edit.value_json {
                Some(json) => serde_json::from_str(&json)
                    .map_err(|_| invalid("That value can’t be written to a property."))?,
                None => Value::Null,
            };
            Ok((edit.key, value))
        })
        .collect()
}

impl CortexApp {
    // Events and dated tasks from `from` to `to` (`YYYY-MM-DD`, inclusive) on every open
    // side, and the tasks overdue on the device's `today`.
    pub async fn calendar(
        &self,
        from: String,
        to: String,
        today: String,
    ) -> Result<CalendarRange, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let range: crate::core_calls::ListedRange =
                typed(app.calendar(from, to, today).await?)?;
            Ok(CalendarRange {
                events: range
                    .events
                    .into_iter()
                    .map(|event: ListedEvent| CalendarEvent {
                        path: event.path,
                        title: event.title,
                        icon: event.icon,
                        date: event.date,
                        end: event.end,
                        time: event.time,
                        end_time: event.end_time,
                    })
                    .collect(),
                tasks: range.tasks.into_iter().map(task).collect(),
                overdue: range.overdue.into_iter().map(task).collect(),
            })
        })
        .await
    }

    // Ticks or unticks the task on `line` of the page still at `rev`; the page's new rev.
    pub async fn set_task_done(
        &self,
        path: String,
        rev: String,
        line: u32,
        done: bool,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.set_task_done(path, rev, line as usize, done).await?) })
            .await
    }

    // A new event page titled `title` on `date`, at `time` to `end_time` when given, inside
    // `parent` or at the top of `side`, its dates written with it; its path.
    pub async fn create_event(
        &self,
        title: String,
        date: String,
        time: Option<String>,
        end_time: Option<String>,
        parent: Option<String>,
        side: String,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move {
            let properties = event_properties(date, time, end_time);
            let created: Created = match parent {
                Some(parent) => typed(app.create_sub_page(parent, title, Some(properties)).await?)?,
                None => typed(
                    app.create_note(Some(title), Some(properties), Some(side))
                        .await?,
                )?,
            };
            Ok(created.path)
        })
        .await
    }

    // The sub-pages of the page at `path` with their frontmatter, by title.
    pub async fn folder_view(&self, path: String) -> Result<FolderPages, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let listed: ListedFolder = typed(app.folder_view(path).await?)?;
            Ok(FolderPages {
                pages: listed
                    .notes
                    .into_iter()
                    .map(|note| FolderPage {
                        path: note.path,
                        title: note.title,
                        icon: note.icon,
                        rev: note.rev,
                        properties_json: note.properties.to_string(),
                    })
                    .collect(),
                more: listed.more,
            })
        })
        .await
    }

    // Sets or removes frontmatter keys of the page as it is now, in one write that never
    // leaves a conflict copy; the page's new rev.
    pub async fn edit_properties(
        &self,
        path: String,
        edits: Vec<PropertyEdit>,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let edits = edits_of(edits)?;
        on_runtime(async move { Ok(app.edit_properties(path, edits).await?) }).await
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

    #[test]
    fn a_new_event_shows_on_its_day_and_moves_by_its_properties() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (made, before, after) = runtime().block_on(async {
            let made = app
                .create_event(
                    "Standup".to_owned(),
                    "2026-12-09".to_owned(),
                    Some("09:30".to_owned()),
                    Some("10:00".to_owned()),
                    None,
                    "local".to_owned(),
                )
                .await
                .unwrap();
            let range = |from: &str, to: &str| {
                app.calendar(from.to_owned(), to.to_owned(), "2026-12-08".to_owned())
            };
            let before = range("2026-12-01", "2026-12-31").await.unwrap();
            app.edit_properties(
                made.clone(),
                vec![
                    PropertyEdit {
                        key: "date".to_owned(),
                        value_json: Some("\"2026-12-11\"".to_owned()),
                    },
                    PropertyEdit {
                        key: "end".to_owned(),
                        value_json: None,
                    },
                ],
            )
            .await
            .unwrap();
            let after = range("2026-12-01", "2026-12-31").await.unwrap();
            (made, before, after)
        });
        assert_eq!(before.events.len(), 1);
        let event = &before.events[0];
        assert_eq!(event.path, made);
        assert_eq!(event.title, "Standup");
        assert_eq!(
            (event.date.as_str(), event.end.as_str()),
            ("2026-12-09", "2026-12-09")
        );
        assert_eq!(event.time.as_deref(), Some("09:30"));
        assert_eq!(event.end_time.as_deref(), Some("10:00"));
        assert_eq!(after.events[0].date, "2026-12-11");
    }

    #[test]
    fn a_dated_task_lists_overdue_and_ticks_at_its_rev() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "plan.md",
            "---\ntitle: Plan\n---\n- [ ] Send it 📅 2026-12-01\n",
        );
        let app = started(dir.path());
        let (overdue, rev, left) = runtime().block_on(async {
            let range = || {
                app.calendar(
                    "2026-12-08".to_owned(),
                    "2026-12-14".to_owned(),
                    "2026-12-08".to_owned(),
                )
            };
            let overdue = range().await.unwrap().overdue;
            let task = &overdue[0];
            let rev = app
                .set_task_done(task.path.clone(), task.rev.clone(), task.line, true)
                .await
                .unwrap();
            (overdue, rev, range().await.unwrap().overdue.len())
        });
        assert_eq!(overdue[0].title, "Plan");
        assert_eq!(overdue[0].date, "2026-12-01");
        assert_ne!(rev, overdue[0].rev);
        assert_eq!(left, 0);
    }

    #[test]
    fn a_folder_lists_sub_pages_with_their_properties_as_json() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "work.md", "---\ntitle: Work\n---\n");
        write(
            dir.path(),
            "work/a.md",
            "---\ntitle: A\nstatus: active\npoints: 3\n---\n",
        );
        write(dir.path(), "work/b.md", "---\ntitle: B\n---\n");
        let app = started(dir.path());
        let listed = runtime()
            .block_on(app.folder_view("work.md".to_owned()))
            .unwrap();
        let titles: Vec<_> = listed
            .pages
            .iter()
            .map(|page| page.title.as_str())
            .collect();
        assert_eq!(titles, ["A", "B"]);
        assert!(!listed.more);
        let properties: Value = serde_json::from_str(&listed.pages[0].properties_json).unwrap();
        assert_eq!(properties["status"], "active");
        assert_eq!(properties["points"], 3);
    }

    #[test]
    fn a_value_that_isnt_json_is_refused_before_anything_is_written() {
        let refused = edits_of(vec![PropertyEdit {
            key: "status".to_owned(),
            value_json: Some("not json".to_owned()),
        }])
        .unwrap_err();
        assert_eq!(refused.code, "PATH_INVALID");
    }
}
