use serde_norway::{Mapping, Value};

use crate::index::links::code_free_lines;
use crate::notes::envelope::frontmatter_str;

// Obsidian Tasks' due-date marker, kept as plain text after a task (docs/01 §7).
const TASK_DATE_MARK: &str = "📅";
const DATE_LEN: usize = "YYYY-MM-DD".len();
// Days in 400 Gregorian years, and from 0000-03-01 to 1970-01-01.
const DAYS_PER_ERA: i64 = 146_097;
const EPOCH_SHIFT: i64 = 719_468;
const MAX_YEAR: i64 = 9999;
const LIST_MARKERS: [&str; 3] = ["- ", "* ", "+ "];

// A page's event dates, from its frontmatter (docs/01 §7): local calendar dates
// (`YYYY-MM-DD`) and times (`HH:MM`), never shifted by a time zone.
// - `end`: the last day, the same as `date` for a one-day event.
// - `time`: none for an all-day event; `end_time` only with a `time`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventDates {
    pub date: String,
    pub end: String,
    pub time: Option<String>,
    pub end_time: Option<String>,
}

impl EventDates {
    // None unless `date` is a real calendar date; other keys that don't fit are ignored.
    pub(crate) fn from_frontmatter(map: &Mapping) -> Option<Self> {
        let key = |name| frontmatter_str(map, name).map(str::trim);
        let date = key("date").filter(|date| is_date(date))?;
        let end = key("end")
            .filter(|end| is_date(end) && *end >= date)
            .unwrap_or(date);
        let time = key("time").filter(|time| is_time(time));
        // A one-day event's end time must come after its start.
        let end_time = time.and_then(|start| {
            key("end_time")
                .filter(|end_time| is_time(end_time) && (end > date || *end_time > start))
        });
        Some(Self {
            date: date.to_owned(),
            end: end.to_owned(),
            time: time.map(str::to_owned),
            end_time: end_time.map(str::to_owned),
        })
    }

    // Why these dates, as an agent gave them, can't be written, worded for
    // `FrontmatterRejected`; None when they can. Unlike reading, nothing is dropped quietly.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        if !is_date(&self.date) {
            return Some("sets date to something other than a YYYY-MM-DD day");
        }
        if !is_date(&self.end) || self.end < self.date {
            return Some("sets end to something other than a YYYY-MM-DD day on or after date");
        }
        match (&self.time, &self.end_time) {
            (Some(time), _) if !is_time(time) => {
                Some("sets time to something other than an HH:MM time")
            }
            (None, Some(_)) => Some("sets end_time without a time"),
            (Some(time), Some(end_time))
                if !is_time(end_time) || (self.end == self.date && end_time <= time) =>
            {
                Some("sets end_time to something other than an HH:MM time after time")
            }
            _ => None,
        }
    }

    // The frontmatter keys for these dates; `end` only when the event spans days.
    pub(crate) fn properties(&self) -> Mapping {
        let end = (self.end != self.date).then_some(&self.end);
        let keys = [
            ("date", Some(&self.date)),
            ("end", end),
            ("time", self.time.as_ref()),
            ("end_time", self.end_time.as_ref()),
        ];
        let mut map = Mapping::new();
        for (key, value) in keys {
            if let Some(value) = value {
                map.insert(Value::from(key), Value::from(value.as_str()));
            }
        }
        map
    }
}

// `date` moved by `days` (negative moves earlier); None for a date that isn't one, or a
// result outside years 0–9999.
pub(crate) fn shifted_date(date: &str, days: i64) -> Option<String> {
    date_of_day(day_number(date)? + days)
}

// Days from `from` to `to`, negative when `to` is earlier.
pub(crate) fn days_between(from: &str, to: &str) -> Option<i64> {
    Some(day_number(to)? - day_number(from)?)
}

// Days since 1970-01-01 (proleptic Gregorian), after Howard Hinnant's `days_from_civil`.
fn day_number(date: &str) -> Option<i64> {
    if !is_date(date) {
        return None;
    }
    let number = |range: std::ops::Range<usize>| date[range].parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * DAYS_PER_ERA + day_of_era - EPOCH_SHIFT)
}

// The inverse of `day_number` (Hinnant's `civil_from_days`).
fn date_of_day(days: i64) -> Option<String> {
    let days = days + EPOCH_SHIFT;
    let era = days.div_euclid(DAYS_PER_ERA);
    let day_of_era = days - era * DAYS_PER_ERA;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (0..=MAX_YEAR)
        .contains(&year)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

// A task list item with a `📅 YYYY-MM-DD` due date.
// - `line`: 1-based line in the whole file, frontmatter included.
// - `text`: the item's text without its checkbox and date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatedTask {
    pub line: usize,
    pub text: String,
    pub date: String,
    pub done: bool,
}

// Dated tasks in `body` outside code; `first_line` is the body's first line in the file.
pub(crate) fn dated_tasks(body: &str, first_line: usize) -> Vec<DatedTask> {
    let mut tasks = Vec::new();
    let (mut line, mut counted) = (first_line, 0);
    for (offset, text) in code_free_lines(body) {
        line += body[counted..offset].matches('\n').count();
        counted = offset;
        let Some((done, content)) = task_item(text) else {
            continue;
        };
        if let Some((text, date)) = due_date(content) {
            tasks.push(DatedTask {
                line,
                text,
                date: date.to_owned(),
                done,
            });
        }
    }
    tasks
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

// The last `📅` followed by a valid date, then a space or the end: (the text without it,
// the date). A later `📅` without one is kept as text.
fn due_date(content: &str) -> Option<(String, &str)> {
    content.rmatch_indices(TASK_DATE_MARK).find_map(|(at, _)| {
        let after = &content[at + TASK_DATE_MARK.len()..];
        let date_at = after.len() - after.trim_start().len();
        let date = after.get(date_at..date_at + DATE_LEN)?;
        let rest = &after[date_at + DATE_LEN..];
        let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
        if !is_date(date) || !ends {
            return None;
        }
        let text = format!("{} {}", content[..at].trim_end(), rest.trim_start());
        Some((text.trim().to_owned(), date))
    })
}

// `YYYY-MM-DD` naming a real day.
pub fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let shaped = bytes.len() == DATE_LEN
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && [0..4, 5..7, 8..10]
            .into_iter()
            .all(|range| bytes[range].iter().all(u8::is_ascii_digit));
    if !shaped {
        return false;
    }
    let number = |range: std::ops::Range<usize>| text[range].parse::<u32>().unwrap_or(0);
    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    (1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day)
}

// `HH:MM` on a 24-hour clock.
pub fn is_time(text: &str) -> bool {
    let Some((hours, minutes)) = text.split_once(':') else {
        return false;
    };
    let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    two_digits(hours)
        && two_digits(minutes)
        && hours.parse::<u32>().is_ok_and(|h| h < 24)
        && minutes.parse::<u32>().is_ok_and(|m| m < 60)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dates(yaml: &str) -> Option<EventDates> {
        EventDates::from_frontmatter(&serde_norway::from_str(yaml).unwrap())
    }

    fn event(date: &str, end: &str, time: Option<&str>, end_time: Option<&str>) -> EventDates {
        EventDates {
            date: date.to_owned(),
            end: end.to_owned(),
            time: time.map(str::to_owned),
            end_time: end_time.map(str::to_owned),
        }
    }

    #[test]
    fn dates_must_name_real_days() {
        assert!(is_date("2026-12-10"));
        assert!(is_date("2028-02-29"));
        assert!(is_date("2000-02-29"));
        assert!(!is_date("2026-02-29"));
        assert!(!is_date("1900-02-29"));
        assert!(!is_date("2026-04-31"));
        assert!(!is_date("2026-13-01"));
        assert!(!is_date("2026-00-10"));
        assert!(!is_date("2026-12-00"));
        assert!(!is_date("2026-1-10"));
        assert!(!is_date("2026/12/10"));
        assert!(!is_date("2026-12-10T09:00"));
    }

    #[test]
    fn dates_shift_across_months_years_and_leap_days() {
        assert_eq!(shifted_date("2026-12-14", 3).as_deref(), Some("2026-12-17"));
        assert_eq!(shifted_date("2026-12-30", 3).as_deref(), Some("2027-01-02"));
        assert_eq!(shifted_date("2028-02-28", 1).as_deref(), Some("2028-02-29"));
        assert_eq!(shifted_date("2026-02-28", 1).as_deref(), Some("2026-03-01"));
        assert_eq!(
            shifted_date("2026-03-01", -1).as_deref(),
            Some("2026-02-28")
        );
        assert_eq!(shifted_date("1970-01-01", 0).as_deref(), Some("1970-01-01"));
        assert_eq!(shifted_date("9999-12-31", 1), None);
        assert_eq!(shifted_date("2026-02-30", 1), None);
        assert_eq!(days_between("2026-12-14", "2027-01-02"), Some(19));
        assert_eq!(days_between("2027-01-02", "2026-12-14"), Some(-19));
        assert_eq!(days_between("2026-12-14", "soon"), None);
    }

    #[test]
    fn agent_event_dates_are_refused_rather_than_dropped() {
        let ok = [
            event("2026-12-14", "2026-12-14", None, None),
            event("2026-12-14", "2026-12-16", Some("09:30"), Some("08:00")),
            event("2026-12-14", "2026-12-14", Some("09:30"), Some("10:00")),
        ];
        for dates in ok {
            assert_eq!(dates.problem(), None, "{dates:?}");
        }
        let refused = [
            event("2026-02-30", "2026-02-30", None, None),
            event("2026-12-14", "2026-12-13", None, None),
            event("2026-12-14", "2026-12-14", Some("9:30"), None),
            event("2026-12-14", "2026-12-14", None, Some("10:00")),
            event("2026-12-14", "2026-12-14", Some("09:30"), Some("09:30")),
            event("2026-12-14", "2026-12-14", Some("09:30"), Some("25:00")),
        ];
        for dates in refused {
            assert!(dates.problem().is_some(), "{dates:?}");
        }
    }

    #[test]
    fn event_properties_leave_out_what_the_event_does_not_have() {
        let one_day = event("2026-12-14", "2026-12-14", None, None).properties();
        assert_eq!(
            serde_norway::to_string(&one_day).unwrap(),
            "date: 2026-12-14\n"
        );
        let span = event("2026-12-14", "2026-12-16", Some("09:30"), None).properties();
        let keys: Vec<&str> = span.keys().filter_map(Value::as_str).collect();
        assert_eq!(keys, vec!["date", "end", "time"]);
    }

    #[test]
    fn times_are_24_hour_clock_readings() {
        assert!(is_time("00:00"));
        assert!(is_time("23:59"));
        assert!(!is_time("24:00"));
        assert!(!is_time("12:60"));
        assert!(!is_time("9:30"));
        assert!(!is_time("09:30:00"));
        assert!(!is_time("noon"));
    }

    #[test]
    fn a_page_with_a_date_is_an_all_day_event() {
        assert_eq!(
            dates("date: 2026-12-10"),
            Some(event("2026-12-10", "2026-12-10", None, None))
        );
        assert_eq!(dates("title: Plan"), None);
        assert_eq!(dates("date: 2026-02-30"), None);
        assert_eq!(dates("date: [2026-12-10]"), None);
    }

    #[test]
    fn times_and_ends_are_kept_only_when_they_fit() {
        assert_eq!(
            dates("date: 2026-12-10\ntime: 09:30\nend_time: '10:15'"),
            Some(event(
                "2026-12-10",
                "2026-12-10",
                Some("09:30"),
                Some("10:15")
            ))
        );
        assert_eq!(
            dates("date: 2026-12-10\nend: 2026-12-12"),
            Some(event("2026-12-10", "2026-12-12", None, None))
        );
        // An end before the start, an end time without a start, or before it, are dropped.
        assert_eq!(
            dates("date: 2026-12-10\nend: 2026-12-09"),
            Some(event("2026-12-10", "2026-12-10", None, None))
        );
        assert_eq!(
            dates("date: 2026-12-10\nend_time: '10:00'"),
            Some(event("2026-12-10", "2026-12-10", None, None))
        );
        assert_eq!(
            dates("date: 2026-12-10\ntime: '10:00'\nend_time: '09:00'"),
            Some(event("2026-12-10", "2026-12-10", Some("10:00"), None))
        );
        assert_eq!(
            dates("date: 2026-12-10\nend: 2026-12-11\ntime: '22:00'\nend_time: '02:00'"),
            Some(event(
                "2026-12-10",
                "2026-12-11",
                Some("22:00"),
                Some("02:00")
            ))
        );
    }

    // The property bar sets each key as text through `set_properties`.
    #[test]
    fn dates_set_as_text_read_back_as_the_event() {
        use crate::notes::envelope::{Envelope, edit_frontmatter};
        let set = |key: &'static str, value: &str| (key, Some(serde_norway::Value::from(value)));
        let edits = [
            set("date", "2026-12-14"),
            set("end", "2026-12-16"),
            set("time", "09:30"),
            set("end_time", "17:00"),
        ];
        let block = edit_frontmatter("---\ntitle: Offsite\n---\n", &edits).unwrap();
        assert!(block.contains("date: 2026-12-14\n") && block.contains("end_time: '17:00'\n"));
        let map = Envelope::split(&block).frontmatter_map().unwrap();
        assert_eq!(
            EventDates::from_frontmatter(&map),
            Some(event(
                "2026-12-14",
                "2026-12-16",
                Some("09:30"),
                Some("17:00")
            ))
        );
    }

    #[test]
    fn finds_dated_tasks_with_their_file_lines() {
        let body = "# Plan\n\
            - [ ] Pay rent 📅 2026-12-10\n\
            - [x] Book flights 📅 2026-12-01 #travel\n\
            \x20 * [X] Nested 📅 2026-12-02\n\
            - [ ] No date\n\
            - Plain item 📅 2026-12-03\n\
            ```\n\
            - [ ] In code 📅 2026-12-04\n\
            ```\n\
            + [ ] Bad date 📅 2026-12-40\n\
            - [ ] Glued 📅 2026-12-05x\n\
            - [ ] Two dates 📅 2026-12-06 then 📅 2026-12-07\n\
            - [ ] Pay rent 📅 2026-12-10 (see 📅 notes)\n\
            - [ ] Late mark 📅 2026-12-11 then 📅 2026-12-1x\n";
        let tasks = dated_tasks(body, 5);
        let found: Vec<_> = tasks
            .iter()
            .map(|task| (task.line, task.text.as_str(), task.date.as_str(), task.done))
            .collect();
        assert_eq!(
            found,
            vec![
                (6, "Pay rent", "2026-12-10", false),
                (7, "Book flights #travel", "2026-12-01", true),
                (8, "Nested", "2026-12-02", true),
                (16, "Two dates 📅 2026-12-06 then", "2026-12-07", false),
                (17, "Pay rent (see 📅 notes)", "2026-12-10", false),
                (18, "Late mark then 📅 2026-12-1x", "2026-12-11", false),
            ]
        );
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
}
