// The Calendar with its calendars and their activity, and the property writes of a page's
// folder views (docs/03 §4 items 3 and 9), through app-core; every change is one of
// app-core's property writes or page creates.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::api::app::{BridgeError, CortexApp};
use crate::api::spaces::{SpaceChange, space_change};
use crate::core_calls::{
    Created, ListedCalendar, ListedChange, ListedEvent, ListedTask, invalid, on_runtime,
    side_named, typed,
};

// An event page; `end` is `date` for a one-day event, `time` None for an all-day one.
// `calendar` is the path of the calendar page it belongs to, None for My events.
pub struct CalendarEvent {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub date: String,
    pub end: String,
    pub time: Option<String>,
    pub end_time: Option<String>,
    pub calendar: Option<String>,
}

// What the user may do with a calendar's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarLevel {
    Owner,
    Edit,
    Comment,
    View,
}

// A calendar page (`calendar: true`).
// - `color`: one of red orange amber green teal blue violet pink, None when it names none.
// - `side`: `local`, `server`, `space:<slug>` or `shared:<root-slug>`.
// - `shared`: anyone else sees it (a share or link on it or above, a space, a share root).
pub struct CalendarInfo {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub side: String,
    pub shared: bool,
    pub level: CalendarLevel,
}

fn calendar_info(calendar: ListedCalendar) -> CalendarInfo {
    let level = match calendar.level.as_str() {
        "owner" => CalendarLevel::Owner,
        "edit" => CalendarLevel::Edit,
        "comment" => CalendarLevel::Comment,
        _ => CalendarLevel::View,
    };
    CalendarInfo {
        path: calendar.path,
        title: calendar.title,
        icon: calendar.icon,
        color: calendar.color,
        side: calendar.side,
        shared: calendar.shared,
        level,
    }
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
                        calendar: event.calendar,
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

    // Every calendar on every open side: Local, Server, then each space and share root.
    pub async fn calendars(&self) -> Result<Vec<CalendarInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let calendars: Vec<ListedCalendar> = typed(app.calendars().await?)?;
            Ok(calendars.into_iter().map(calendar_info).collect())
        })
        .await
    }

    // A new calendar page titled `title` in swatch `color`, inside `parent` or at the top of
    // `side`; its path. A colour change is an `edit_properties` of `color`.
    pub async fn create_calendar(
        &self,
        title: String,
        color: String,
        side: String,
        parent: Option<String>,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move { Ok(app.create_calendar(title, color, side, parent).await?) }).await
    }

    // The 50 newest changes to the page at `path` and the pages below it (a calendar, or one
    // event), before the commit `before` when given; NOT_SYNCED for a Local page.
    pub async fn calendar_changes(
        &self,
        path: String,
        before: Option<String>,
    ) -> Result<Vec<SpaceChange>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let changes: Vec<ListedChange> = typed(app.calendar_changes(path, before).await?)?;
            Ok(changes.into_iter().map(space_change).collect())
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
    fn an_event_inside_a_calendar_names_it_and_the_calendar_lists_with_its_colour() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let day = || "2026-12-19".to_owned();
        let (family, inside, outside, range, calendars, recoloured) = runtime().block_on(async {
            let local = || "local".to_owned();
            let family = app
                .create_calendar("Family".to_owned(), "teal".to_owned(), local(), None)
                .await
                .unwrap();
            let inside = app
                .create_event(
                    "Rehearsal".to_owned(),
                    day(),
                    None,
                    None,
                    Some(family.clone()),
                    local(),
                )
                .await
                .unwrap();
            let outside = app
                .create_event("Dentist".to_owned(), day(), None, None, None, local())
                .await
                .unwrap();
            let range = app.calendar(day(), day(), day()).await.unwrap();
            let calendars = app.calendars().await.unwrap();
            let violet = PropertyEdit {
                key: "color".to_owned(),
                value_json: Some("\"violet\"".to_owned()),
            };
            app.edit_properties(family.clone(), vec![violet])
                .await
                .unwrap();
            let recoloured = app.calendars().await.unwrap()[0].color.clone();
            (family, inside, outside, range, calendars, recoloured)
        });
        let of = |path: &str| {
            let event = range
                .events
                .iter()
                .find(|event| event.path == path)
                .unwrap();
            event.calendar.clone()
        };
        assert_eq!(of(&inside), Some(family.clone()));
        assert_eq!(of(&outside), None);
        assert_eq!(range.events.len(), 2);
        assert_eq!(calendars.len(), 1);
        let calendar = &calendars[0];
        assert_eq!(
            (
                calendar.path.as_str(),
                calendar.title.as_str(),
                calendar.side.as_str()
            ),
            (family.as_str(), "Family", "local")
        );
        assert_eq!(calendar.color.as_deref(), Some("teal"));
        assert!(!calendar.shared);
        assert_eq!(calendar.level, CalendarLevel::Owner);
        assert_eq!(recoloured.as_deref(), Some("violet"));
    }

    #[test]
    fn a_calendar_needs_a_swatch_and_a_name_and_local_has_no_activity() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (bad_colour, no_name, activity) = runtime().block_on(async {
            let make = |title: &str, color: &str| {
                app.create_calendar(title.to_owned(), color.to_owned(), "local".to_owned(), None)
            };
            let bad_colour = make("Family", "#00ff00").await.unwrap_err();
            let no_name = make("  ", "teal").await.unwrap_err();
            let family = make("Family", "teal").await.unwrap();
            let activity = app.calendar_changes(family, None).await.err().unwrap();
            (bad_colour, no_name, activity)
        });
        assert_eq!(bad_colour.code, "PATH_INVALID");
        assert_eq!(no_name.code, "PATH_INVALID");
        assert_eq!(activity.code, "NOT_SYNCED");
        assert_eq!(
            activity.message,
            "Activity shows once the calendar is on Server."
        );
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
    fn a_value_that_isnt_json_is_refused_before_anything_is_written() {
        let refused = edits_of(vec![PropertyEdit {
            key: "status".to_owned(),
            value_json: Some("not json".to_owned()),
        }])
        .unwrap_err();
        assert_eq!(refused.code, "PATH_INVALID");
    }
}
