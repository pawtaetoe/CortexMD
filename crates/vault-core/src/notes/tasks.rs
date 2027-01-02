// Task list items and the Obsidian Tasks markers they carry (docs/01 §7): `📅` due, `⏳`
// scheduled, `🛫` start, a priority emoji and `#tags`, all kept as plain text in the file.

use crate::notes::calendar::is_date;
use crate::notes::envelope::Envelope;

const DUE_MARK: &str = "📅";
const SCHEDULED_MARK: &str = "⏳";
const START_MARK: &str = "🛫";
// Marks a task with no date, priority or other tag, as Obsidian Tasks does.
pub const TASK_TAG: &str = "task";
const DATE_LEN: usize = "YYYY-MM-DD".len();
const LIST_MARKERS: [&str; 3] = ["- ", "* ", "+ "];
// Emoji presentation selector some keyboards add after a priority mark.
const VARIATION_SELECTOR: char = '\u{FE0F}';

// Obsidian Tasks' priorities, highest first; a task without one sits between Medium and Low.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Highest,
    High,
    Medium,
    Low,
    Lowest,
}

impl Priority {
    const ALL: [Self; 5] = [
        Self::Highest,
        Self::High,
        Self::Medium,
        Self::Low,
        Self::Lowest,
    ];

    fn mark(self) -> &'static str {
        match self {
            Self::Highest => "🔺",
            Self::High => "⏫",
            Self::Medium => "🔼",
            Self::Low => "🔽",
            Self::Lowest => "⏬",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Highest => "highest",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Lowest => "lowest",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|priority| priority.as_str() == name)
    }
}

// A task list item.
// - `line`: 1-based line in the whole file, frontmatter included.
// - `text`: the item's text without its checkbox, dates or priority; tags stay.
// - `tags`: its `#tags`, lowercased, without the `#`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub line: usize,
    pub text: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub start: Option<String>,
    pub priority: Option<Priority>,
    pub tags: Vec<String>,
}

impl Task {
    // A task on `line`, or None when `text` is no checkbox item.
    fn read(text: &str, line: usize) -> Option<Self> {
        let (done, content) = task_item(text)?;
        let (content, due) = take_date(content.to_owned(), DUE_MARK);
        let (content, scheduled) = take_date(content, SCHEDULED_MARK);
        let (content, start) = take_date(content, START_MARK);
        let (text, priority) = take_priority(content);
        Some(Self {
            line,
            tags: tags(&text),
            text,
            done,
            due,
            scheduled,
            start,
            priority,
        })
    }

    // Has a date, a priority or a tag; a plain checkbox is a checklist's. `IndexDb::tasks`
    // filters by the same rule.
    fn is_marked(&self) -> bool {
        self.due.is_some()
            || self.scheduled.is_some()
            || self.start.is_some()
            || self.priority.is_some()
            || !self.tags.is_empty()
    }
}

// Tasks in `lines`, those of `body` outside code; `first_line` is the body's first line in the
// file.
pub(crate) fn tasks(body: &str, lines: &[(usize, &str)], first_line: usize) -> Vec<Task> {
    let mut found = Vec::new();
    let (mut line, mut counted) = (first_line, 0);
    for &(offset, text) in lines {
        line += body[counted..offset].matches('\n').count();
        counted = offset;
        found.extend(Task::read(text, line));
    }
    found
}

// Ticks or unticks the task on 1-based `line` of `text`; None if that line is no task.
pub fn set_task_done(text: &str, line: usize, done: bool) -> Option<String> {
    let (start, raw) = text
        .split_inclusive('\n')
        .scan(0, |offset, raw| {
            let start = *offset;
            *offset += raw.len();
            Some((start, raw))
        })
        .nth(line.checked_sub(1)?)?;
    let indent = raw.len() - raw.trim_start().len();
    task_item(raw.trim_end_matches(['\n', '\r']))?;
    // The checkbox's mark sits after the list marker and `[`.
    let mark = start + indent + LIST_MARKERS[0].len() + 1;
    let mut ticked = String::with_capacity(text.len());
    ticked.push_str(&text[..mark]);
    ticked.push(if done { 'x' } else { ' ' });
    ticked.push_str(&text[mark + 1..]);
    Some(ticked)
}

// A new open task line, `📅 due` after its text when given; `#task` if nothing else marks it.
pub(crate) fn task_line(text: &str, due: Option<&str>) -> String {
    let line = format!("{}[ ] {text}", LIST_MARKERS[0]);
    if let Some(due) = due {
        return format!("{line} {DUE_MARK} {due}");
    }
    if Task::read(&line, 1).is_some_and(|task| task.is_marked()) {
        return line;
    }
    format!("{line} #{TASK_TAG}")
}

// The note `text` with `line` at the end of its body, before any review block: right after
// a list it joins, else a paragraph apart.
pub(crate) fn with_task(text: &str, line: &str) -> String {
    let envelope = Envelope::split(text);
    let kept = envelope.body.trim_end();
    let gap = match kept.lines().next_back() {
        None => "",
        Some(last) if is_list_item(last) => "\n",
        Some(_) => "\n\n",
    };
    let review = envelope
        .review
        .map(|review| format!("\n{review}"))
        .unwrap_or_default();
    format!(
        "{}{kept}{gap}{line}\n{review}",
        envelope.frontmatter.unwrap_or_default()
    )
}

fn is_list_item(line: &str) -> bool {
    let item = line.trim_start();
    LIST_MARKERS.iter().any(|marker| item.starts_with(marker))
}

// `- [ ] text` (or `*`, `+`; `[x]` or `[X]` when done), indented or not: (done, text).
fn task_item(line: &str) -> Option<(bool, &str)> {
    let item = line.trim_start();
    let rest = LIST_MARKERS
        .iter()
        .find_map(|marker| item.strip_prefix(marker))?;
    let (done, content) = match rest.get(..4)? {
        "[ ] " => (false, &rest[4..]),
        "[x] " | "[X] " => (true, &rest[4..]),
        _ => return None,
    };
    Some((done, content))
}

// The last `mark` followed by a valid date, then a space or the end: the text without it,
// and the date. A later `mark` without one is kept as text.
fn take_date(content: String, mark: &str) -> (String, Option<String>) {
    let found = content.rmatch_indices(mark).find_map(|(at, _)| {
        let after = &content[at + mark.len()..];
        let date_at = after.len() - after.trim_start().len();
        let date = after.get(date_at..date_at + DATE_LEN)?;
        let rest = &after[date_at + DATE_LEN..];
        let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
        (is_date(date) && ends).then(|| (joined(&content[..at], rest), date.to_owned()))
    });
    match found {
        Some((text, date)) => (text, Some(date)),
        None => (content, None),
    }
}

// The last priority mark standing as a word of its own: the text without it, and the
// priority.
fn take_priority(content: String) -> (String, Option<Priority>) {
    let found = Priority::ALL
        .into_iter()
        .flat_map(|priority| {
            content
                .match_indices(priority.mark())
                .map(move |(at, _)| (at, priority))
        })
        .filter(|&(at, priority)| {
            let before = content[..at].chars().next_back();
            let after =
                content[at + priority.mark().len()..].trim_start_matches(VARIATION_SELECTOR);
            before.is_none_or(char::is_whitespace)
                && after.chars().next().is_none_or(char::is_whitespace)
        })
        .max_by_key(|&(at, _)| at);
    match found {
        Some((at, priority)) => {
            let after =
                content[at + priority.mark().len()..].trim_start_matches(VARIATION_SELECTOR);
            (joined(&content[..at], after), Some(priority))
        }
        None => (content.trim().to_owned(), None),
    }
}

// `before` and `after` with one space between, trimmed.
fn joined(before: &str, after: &str) -> String {
    format!("{} {}", before.trim_end(), after.trim_start())
        .trim()
        .to_owned()
}

// `#tag` words: a `#` at the start or after a space, then letters, digits, `_`, `-` or `/`,
// not all digits (a `#3` is a number).
fn tags(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(name) = word.strip_prefix('#') else {
            continue;
        };
        let name: String = name
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
            .collect();
        let tag = name.to_lowercase();
        if !tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()) && !found.contains(&tag) {
            found.push(tag);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::code::code_free_lines;

    fn task(text: &str) -> Task {
        tasks(text, &code_free_lines(text), 1)
            .pop()
            .expect("a task")
    }

    #[test]
    fn finds_tasks_with_their_file_lines_outside_code() {
        let body = "# Plan\n\
            - [ ] Pay rent 📅 2026-12-10\n\
            - [x] Book flights 📅 2026-12-01 #travel\n\
            \x20 * [X] Nested\n\
            - Plain item 📅 2026-12-03\n\
            ```\n\
            - [ ] In code 📅 2026-12-04\n\
            ```\n\
            + [ ] Bad date 📅 2026-12-40\n\
            -  [ ] Two spaces\n\
            - [/] In progress\n";
        let found = tasks(body, &code_free_lines(body), 5);
        let found: Vec<_> = found
            .iter()
            .map(|task| {
                (
                    task.line,
                    task.text.as_str(),
                    task.due.as_deref(),
                    task.done,
                )
            })
            .collect();
        assert_eq!(
            found,
            vec![
                (6, "Pay rent", Some("2026-12-10"), false),
                (7, "Book flights #travel", Some("2026-12-01"), true),
                (8, "Nested", None, true),
                (13, "Bad date 📅 2026-12-40", None, false),
            ]
        );
    }

    #[test]
    fn the_last_valid_date_after_each_mark_counts() {
        let cases = [
            ("- [ ] Glued 📅 2026-12-05x", "Glued 📅 2026-12-05x", None),
            (
                "- [ ] Two dates 📅 2026-12-06 then 📅 2026-12-07",
                "Two dates 📅 2026-12-06 then",
                Some("2026-12-07"),
            ),
            (
                "- [ ] Pay rent 📅 2026-12-10 (see 📅 notes)",
                "Pay rent (see 📅 notes)",
                Some("2026-12-10"),
            ),
            (
                "- [ ] Late mark 📅 2026-12-11 then 📅 2026-12-1x",
                "Late mark then 📅 2026-12-1x",
                Some("2026-12-11"),
            ),
        ];
        for (line, text, due) in cases {
            let found = task(line);
            assert_eq!(
                (found.text.as_str(), found.due.as_deref()),
                (text, due),
                "{line}"
            );
        }
    }

    #[test]
    fn scheduled_start_and_priority_come_off_the_text() {
        let found = task("- [ ] Draft talk ⏫ 🛫 2026-12-01 ⏳ 2026-12-08 📅 2026-12-12 #work");
        assert_eq!(found.text, "Draft talk #work");
        assert_eq!(found.due.as_deref(), Some("2026-12-12"));
        assert_eq!(found.scheduled.as_deref(), Some("2026-12-08"));
        assert_eq!(found.start.as_deref(), Some("2026-12-01"));
        assert_eq!(found.priority, Some(Priority::High));
        assert_eq!(found.tags, vec!["work"]);
    }

    #[test]
    fn each_priority_mark_reads_as_its_priority() {
        let marks = [
            ("🔺", Priority::Highest),
            ("⏫", Priority::High),
            ("🔼", Priority::Medium),
            ("🔽", Priority::Low),
            ("⏬", Priority::Lowest),
        ];
        for (mark, priority) in marks {
            let found = task(&format!("- [ ] Call {mark}\u{FE0F}"));
            assert_eq!(
                (found.text.as_str(), found.priority),
                ("Call", Some(priority))
            );
            assert_eq!(Priority::parse(priority.as_str()), Some(priority));
        }
        // Inside a word it stays text, and the later of two marks wins.
        assert_eq!(task("- [ ] a⏫b").priority, None);
        assert_eq!(task("- [ ] Both 🔼 then 🔽").priority, Some(Priority::Low));
        assert_eq!(task("- [ ] Both 🔼 then 🔽").text, "Both 🔼 then");
        assert_eq!(Priority::parse("urgent"), None);
    }

    #[test]
    fn tags_are_hash_words_lowercased_once_each() {
        assert_eq!(
            task("- [ ] Ship #Work and #home/garden, #work again #3 a#b #").tags,
            vec!["work", "home/garden"]
        );
        assert!(task("- [ ] No tags").tags.is_empty());
    }

    #[test]
    fn ticks_and_unticks_one_task_line() {
        let text = "---\ntitle: T\n---\n- [ ] Pay 📅 2026-12-10\r\n  - [x] Done 📅 2026-12-11\n";
        assert_eq!(
            set_task_done(text, 4, true).as_deref(),
            Some("---\ntitle: T\n---\n- [x] Pay 📅 2026-12-10\r\n  - [x] Done 📅 2026-12-11\n")
        );
        assert_eq!(
            set_task_done(text, 5, false).as_deref(),
            Some("---\ntitle: T\n---\n- [ ] Pay 📅 2026-12-10\r\n  - [ ] Done 📅 2026-12-11\n")
        );
        assert_eq!(set_task_done(text, 2, true), None);
        assert_eq!(set_task_done(text, 0, true), None);
        assert_eq!(set_task_done(text, 9, true), None);
    }

    #[test]
    fn a_new_task_line_reads_back_as_that_task() {
        let line = task_line("Buy milk", Some("2026-12-10"));
        assert_eq!(line, "- [ ] Buy milk 📅 2026-12-10");
        let found = task(&line);
        assert_eq!(
            (found.text.as_str(), found.due.as_deref()),
            ("Buy milk", Some("2026-12-10"))
        );
    }

    #[test]
    fn a_new_task_line_gets_the_task_tag_only_when_nothing_else_marks_it() {
        let cases = [
            ("Call", "- [ ] Call #task"),
            ("Call room #3", "- [ ] Call room #3 #task"),
            ("Call 📅 soon", "- [ ] Call 📅 soon #task"),
            ("Call #home", "- [ ] Call #home"),
            ("Call #Task", "- [ ] Call #Task"),
            ("Call ⏫", "- [ ] Call ⏫"),
            ("Call 📅 2026-12-10", "- [ ] Call 📅 2026-12-10"),
            ("Call ⏳ 2026-12-10", "- [ ] Call ⏳ 2026-12-10"),
            ("Call 🛫 2026-12-10", "- [ ] Call 🛫 2026-12-10"),
        ];
        for (text, line) in cases {
            assert_eq!(task_line(text, None), line);
        }
    }

    #[test]
    fn a_new_task_joins_a_list_ending_the_body_else_stands_apart() {
        let line = "- [ ] Call";
        assert_eq!(with_task("", line), "- [ ] Call\n");
        assert_eq!(
            with_task("---\ntitle: T\n---\n\n- [ ] Pay\n\n\n", line),
            "---\ntitle: T\n---\n\n- [ ] Pay\n- [ ] Call\n"
        );
        assert_eq!(with_task("Some words", line), "Some words\n\n- [ ] Call\n");
        let review = "<!-- cortex-review:start -->\n### [c1] Note\n<!-- cortex-review:end -->\n";
        assert_eq!(
            with_task(&format!("Text\n\n{review}"), line),
            format!("Text\n\n- [ ] Call\n\n{review}")
        );
    }
}
