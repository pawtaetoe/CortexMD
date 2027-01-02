// The Tasks view's commands (docs/03 §4, Tasks): every marked task line (one with a date, a
// priority or a tag) on every open side from the index, and a new task added to today's
// note or a chosen page. Ticking one is `set_task_done`, as in the Calendar.

use cortex_mcp::{Clock, SystemClock};
use vault_core::{DueFilter, ListedTask, TASK_TAG, TaskQuery, TaskStatus, Vault, is_date};

use crate::App;
use crate::commands::{CommandResult, each_side, human, side_note, writing};
use crate::invalid::invalid;
use crate::sides::{Side, Sides};

// Most tasks the view lists, across every side.
pub const TASKS_LIMIT: usize = 2000;

// What the view keeps.
// - `status`: `open`, `done` or `all`.
// - `due_from`, `due_to`: `YYYY-MM-DD`, inclusive, either open; `no_due` keeps undated ones.
// - `page`: a page path as the window names it; `tag` without its `#`.
#[derive(Clone, Debug, Default)]
pub struct TaskFilter {
    pub status: String,
    pub due_from: Option<String>,
    pub due_to: Option<String>,
    pub no_due: bool,
    pub page: Option<String>,
    pub tag: Option<String>,
}

// A task line: `title` and `icon` its page's, `rev` the page's hash to tick it with,
// `text` as `task_words` gives it; `tags` without `#task`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskItem {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev: String,
    pub line: usize,
    pub text: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub start: Option<String>,
    pub priority: Option<String>,
    pub tags: Vec<String>,
}

impl TaskItem {
    fn on(side: &Side, listed: ListedTask) -> Self {
        let task = listed.task;
        TaskItem {
            path: side.qualify(&listed.path),
            title: listed.title,
            icon: listed.icon,
            rev: listed.rev_hash.as_str().to_owned(),
            line: task.line,
            text: task_words(&task.text),
            done: task.done,
            due: task.due,
            scheduled: task.scheduled,
            start: task.start,
            priority: task.priority.map(|priority| priority.as_str().to_owned()),
            tags: task
                .tags
                .into_iter()
                .filter(|tag| tag != TASK_TAG)
                .collect(),
        }
    }
}

// A task's words as its page shows them, without the `#task` that only marks it.
pub(crate) fn task_words(text: &str) -> String {
    let words = md_codec::plain_words(text);
    let is_mark = |word: &str| {
        word.strip_prefix('#')
            .is_some_and(|tag| tag.eq_ignore_ascii_case(TASK_TAG))
    };
    if !words.split_whitespace().any(is_mark) {
        return words;
    }
    let kept: Vec<_> = words
        .split_whitespace()
        .filter(|word| !is_mark(word))
        .collect();
    // A task that is only the tag keeps it, or its row would be blank.
    if kept.is_empty() {
        return words;
    }
    kept.join(" ")
}

// `more`: past `TASKS_LIMIT`, so the view says only the first show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskList {
    pub tasks: Vec<TaskItem>,
    pub more: bool,
}

impl App {
    pub async fn tasks(&self, filter: TaskFilter) -> CommandResult<TaskList> {
        tasks_on(&self.sides, filter).await
    }

    pub async fn add_task(
        &self,
        text: String,
        due: Option<String>,
        page: Option<String>,
    ) -> CommandResult<String> {
        add_task_on(&self.sides, text, due, page).await
    }
}

// Marked task lines matching `filter` on every open side (or the page's own), open first by
// due day, undated last, then by page; no file is read.
async fn tasks_on(sides: &Sides, filter: TaskFilter) -> CommandResult<TaskList> {
    let status = match filter.status.as_str() {
        "open" => TaskStatus::Open,
        "done" => TaskStatus::Done,
        "all" => TaskStatus::Any,
        _ => {
            return Err(invalid(
                "The Tasks view asked for a status it doesn’t know.",
            ));
        }
    };
    let dates = [&filter.due_from, &filter.due_to];
    if dates
        .iter()
        .any(|day| day.as_deref().is_some_and(|day| !is_date(day)))
    {
        return Err(invalid(
            "The Tasks view asked for days that aren’t real dates.",
        ));
    }
    let page = filter.page.as_deref().map(side_note).transpose()?;
    let page_side = page.as_ref().map(|(side, _)| side.clone());
    let work = move |vault: &mut Vault| {
        let due = match (&filter.due_from, &filter.due_to) {
            _ if filter.no_due => DueFilter::None,
            (None, None) => DueFilter::Any,
            (from, to) => DueFilter::Within {
                from: from.as_deref(),
                to: to.as_deref(),
            },
        };
        vault.tasks(&TaskQuery {
            status,
            due,
            page: page.as_ref().map(|(_, path)| path.as_str()),
            tag: filter.tag.as_deref(),
            marked_only: true,
            limit: TASKS_LIMIT + 1,
        })
    };
    let found = match page_side {
        Some(side) => {
            let listed = sides.get(&side).run(work).await?;
            vec![(side, listed)]
        }
        None => each_side(sides, work).await?,
    };
    let mut tasks = Vec::new();
    for (side, listed) in found {
        tasks.extend(listed?.into_iter().map(|task| TaskItem::on(&side, task)));
    }
    // Each side lists in this order; merged sides are sorted the same way.
    tasks.sort_by_cached_key(|task| {
        let order = (task.done, task.due.is_none(), task.due.clone());
        (
            order,
            task.title.to_lowercase(),
            task.path.clone(),
            task.line,
        )
    });
    let more = tasks.len() > TASKS_LIMIT;
    tasks.truncate(TASKS_LIMIT);
    Ok(TaskList { tasks, more })
}

// Adds the open task `text`, due on `due` when given, at the end of `page`, or of today's
// inbox note when None (on the Server side while it is open, as Today); the page's path.
async fn add_task_on(
    sides: &Sides,
    text: String,
    due: Option<String>,
    page: Option<String>,
) -> CommandResult<String> {
    if text.trim().is_empty() {
        return Err(invalid("Type the task first."));
    }
    if due.as_deref().is_some_and(|due| !is_date(due)) {
        return Err(invalid("That due date isn’t a real day."));
    }
    let (side, page) = match page.as_deref().map(side_note).transpose()? {
        Some((side, path)) => (side, Some(path)),
        None => (sides.creating_side().await, None),
    };
    let now = SystemClock.now();
    let (path, _) = writing(sides, &side)?
        .run(move |vault| {
            let at = now.local_time();
            vault.add_task(page.as_ref(), &text, due.as_deref(), at, &human())
        })
        .await??;
    Ok(side.qualify(path.as_str()))
}

#[cfg(test)]
mod tests {
    use vault_core::{ErrorCode, VaultService};

    use super::*;

    fn opened(dir: &tempfile::TempDir, name: &str, files: &[(&str, &str)]) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        for (path, text) in files {
            std::fs::write(root.join(path), text).unwrap();
        }
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    fn both_sides(dir: &tempfile::TempDir) -> Sides {
        let local = opened(
            dir,
            "local",
            &[(
                "home.md",
                "- [ ] Paint #task\n- [x] Rent #task\n- [ ] Eggs\n",
            )],
        );
        let server = opened(
            dir,
            "server",
            &[(
                "work.md",
                "- [ ] Ship 📅 2026-12-10 #release\n- [ ] Plan ⏫\n- [ ] Milk\n",
            )],
        );
        Sides::new(local, server).unwrap()
    }

    fn filter(status: &str) -> TaskFilter {
        TaskFilter {
            status: status.to_owned(),
            ..TaskFilter::default()
        }
    }

    fn texts(list: &TaskList) -> Vec<(&str, &str)> {
        list.tasks
            .iter()
            .map(|task| (task.path.as_str(), task.text.as_str()))
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn marked_tasks_span_both_sides_in_one_order() {
        let dir = tempfile::tempdir().unwrap();
        let sides = both_sides(&dir);
        let all = tasks_on(&sides, filter("all")).await.unwrap();
        assert_eq!(
            texts(&all),
            [
                ("server:work.md", "Ship #release"),
                ("home.md", "Paint"),
                ("server:work.md", "Plan"),
                ("home.md", "Rent"),
            ]
        );
        assert!(!all.more);
        let ship = &all.tasks[0];
        assert_eq!(ship.tags, ["release"]);
        assert_eq!(ship.line, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_task_lists_as_its_words_without_their_markdown() {
        let dir = tempfile::tempdir().unwrap();
        let line = "- [ ] Get the **licence plate** from [[Car|the car]] #trip\n";
        let local = opened(&dir, "local", &[("trip.md", line)]);
        let server = opened(&dir, "server", &[]);
        let sides = Sides::new(local, server).unwrap();
        let open = tasks_on(&sides, filter("open")).await.unwrap();
        assert_eq!(
            texts(&open),
            [("trip.md", "Get the licence plate from the car #trip")]
        );
        assert_eq!(open.tasks[0].tags, ["trip"]);
    }

    #[test]
    fn a_task_reads_without_the_tag_that_only_marks_it() {
        let cases = [
            ("Call #task", "Call"),
            ("#Task Call **Mum** #home", "Call Mum #home"),
            ("Call #tasks #task/work", "Call #tasks #task/work"),
            ("#task", "#task"),
            ("Call  twice", "Call  twice"),
        ];
        for (text, words) in cases {
            assert_eq!(task_words(text), words, "{text}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_filter_reads_its_own_side_alone() {
        let dir = tempfile::tempdir().unwrap();
        let sides = both_sides(&dir);
        let on_page = TaskFilter {
            page: Some("server:work.md".to_owned()),
            no_due: true,
            ..filter("open")
        };
        let listed = tasks_on(&sides, on_page).await.unwrap();
        assert_eq!(texts(&listed), [("server:work.md", "Plan")]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_filter_with_a_status_or_day_it_doesnt_know_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let sides = both_sides(&dir);
        let unknown = tasks_on(&sides, filter("doing")).await.unwrap_err();
        assert_eq!(unknown.code(), ErrorCode::PathInvalid);
        let bad_day = TaskFilter {
            due_to: Some("2026-13-01".to_owned()),
            ..filter("open")
        };
        let refused = tasks_on(&sides, bad_day).await.unwrap_err();
        assert_eq!(refused.code(), ErrorCode::PathInvalid);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_task_goes_to_todays_server_note_or_its_page() {
        let dir = tempfile::tempdir().unwrap();
        let sides = both_sides(&dir);
        let today = SystemClock.now().date;
        let inbox = add_task_on(&sides, "Call".to_owned(), None, None)
            .await
            .unwrap();
        assert_eq!(inbox, format!("server:inbox/{today}.md"));
        let page = add_task_on(
            &sides,
            "Fix gate".to_owned(),
            Some("2026-12-11".to_owned()),
            Some("home.md".to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(page, "home.md");
        let open = tasks_on(&sides, filter("open")).await.unwrap();
        let added: Vec<_> = texts(&open)
            .into_iter()
            .filter(|(_, text)| ["Call", "Fix gate"].contains(text))
            .collect();
        assert_eq!(added, [("home.md", "Fix gate"), (inbox.as_str(), "Call")]);
        assert!(open.tasks.iter().all(|task| task.tags != [TASK_TAG]));

        let blank = add_task_on(&sides, "  ".to_owned(), None, None).await;
        assert_eq!(blank.unwrap_err().code(), ErrorCode::PathInvalid);
    }
}
