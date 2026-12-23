use serde_norway::{Mapping, Value};

use crate::notes::envelope::frontmatter_str;

const DATE_LEN: usize = "YYYY-MM-DD".len();
// Days in 400 Gregorian years, and from 0000-03-01 to 1970-01-01.
const DAYS_PER_ERA: i64 = 146_097;
const EPOCH_SHIFT: i64 = 719_468;
const MAX_YEAR: i64 = 9999;

// A page's event dates, from its frontmatter (docs/01 §7): local calendar dates
// (`YYYY-MM-DD`) and times (`HH:MM`), never shifted by a time zone. A page's `9:30` reads
// as `09:30`, so times sort and compare as text; the page itself keeps what was typed.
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
        let time = key("time").and_then(padded_time);
        // A one-day event's end time must come after its start.
        let end_time = time.as_ref().and_then(|start| {
            key("end_time")
                .and_then(padded_time)
                .filter(|end_time| end > date || end_time > start)
        });
        Some(Self {
            date: date.to_owned(),
            end: end.to_owned(),
            time,
            end_time,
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
                if !is_time(end_time)
                    || (self.end == self.date
                        && minute_of_day(end_time) <= minute_of_day(time)) =>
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

// A task due on `date`, as the Calendar shows it (`notes::tasks` reads task lines).
// - `line`: 1-based line in the whole file, frontmatter included.
// - `text`: the item's text without its checkbox, dates and priority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatedTask {
    pub line: usize,
    pub text: String,
    pub date: String,
    pub done: bool,
}

// The calendar page among `calendars` (vault paths) that note `path` is an event of: its
// nearest ancestor page that is one, as a sub-page `a/b.md` sits below `a.md`. A calendar
// inside a calendar takes its own events; a page is never its own calendar.
pub fn calendar_of<'a>(path: &str, calendars: &'a [String]) -> Option<&'a str> {
    let mut folder = path.rsplit_once('/').map(|(folder, _)| folder);
    while let Some(slug) = folder {
        let page = format!("{slug}.md");
        if let Some(found) = calendars.iter().find(|calendar| **calendar == page) {
            return Some(found);
        }
        folder = slug.rsplit_once('/').map(|(above, _)| above);
    }
    None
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

// `HH:MM` on a 24-hour clock, or `H:MM` for hours before 10.
pub fn is_time(text: &str) -> bool {
    minute_of_day(text).is_some()
}

// Minutes after midnight of an `is_time` time.
fn minute_of_day(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    let digits = |part: &str, lengths: std::ops::RangeInclusive<usize>| {
        lengths.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    if !digits(hours, 1..=2) || !digits(minutes, 2..=2) {
        return None;
    }
    let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

// An `is_time` time as `HH:MM`.
fn padded_time(text: &str) -> Option<String> {
    let minute = minute_of_day(text)?;
    Some(format!("{:02}:{:02}", minute / 60, minute % 60))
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
            event("2026-12-14", "2026-12-14", Some("9:30"), Some("10:00")),
        ];
        for dates in ok {
            assert_eq!(dates.problem(), None, "{dates:?}");
        }
        let refused = [
            event("2026-02-30", "2026-02-30", None, None),
            event("2026-12-14", "2026-12-13", None, None),
            event("2026-12-14", "2026-12-14", Some("9:3"), None),
            event("2026-12-14", "2026-12-14", None, Some("10:00")),
            event("2026-12-14", "2026-12-14", Some("10:00"), Some("9:30")),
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
        assert!(is_time("9:30"));
        assert!(is_time("0:05"));
        assert!(!is_time("9:3"));
        assert!(!is_time("009:30"));
        assert!(!is_time("25:00"));
        assert!(!is_time("+9:30"));
        assert!(!is_time(":30"));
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
        // A one-digit hour reads padded, so 9:30 is before 10:15 rather than after it.
        assert_eq!(
            dates("date: 2026-12-10\ntime: 9:30\nend_time: '10:15'"),
            Some(event(
                "2026-12-10",
                "2026-12-10",
                Some("09:30"),
                Some("10:15")
            ))
        );
        assert_eq!(
            dates("date: 2026-12-10\ntime: '9:3'"),
            Some(event("2026-12-10", "2026-12-10", None, None))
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
    fn an_event_belongs_to_its_nearest_calendar_above_it() {
        let calendars = ["family.md", "family/kids.md", "work/team.md"].map(str::to_owned);
        let of = |path| calendar_of(path, &calendars);
        assert_eq!(of("family/dinner.md"), Some("family.md"));
        // A calendar inside a calendar takes its own events, however deep.
        assert_eq!(of("family/kids/school.md"), Some("family/kids.md"));
        assert_eq!(of("family/kids/school/trip.md"), Some("family/kids.md"));
        // The calendar page itself, and a calendar inside another, belong to the one above.
        assert_eq!(of("family.md"), None);
        assert_eq!(of("family/kids.md"), Some("family.md"));
        // A folder beside the calendar, or one only named like it, isn't under it.
        assert_eq!(of("work/standup.md"), None);
        assert_eq!(of("family2/dinner.md"), None);
        assert_eq!(of("dinner.md"), None);
        assert_eq!(calendar_of("family/dinner.md", &[]), None);
    }
}
