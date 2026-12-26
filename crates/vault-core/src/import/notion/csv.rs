// A Notion database's CSV as typed frontmatter for its rows (docs/03 §6, Databases).

use std::collections::HashSet;

use serde_norway::{Mapping, Number, Value};

use super::rows::Values;
use crate::vault::slugify;

// Keys docs/01 §2 gives a meaning, or the importer writes itself: a column by one of these
// names is kept as `notion-<key>`, so no row's frontmatter is refused or overwritten.
const RESERVED_KEYS: &[&str] = &[
    "title", "type", "status", "author", "tags", "icon", "cover", "id",
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
// Between a date range's start and end.
const RANGE_ARROW: &str = "→";

// A database's columns, as Notion named them, and each row's title and other values.
pub(crate) struct Table {
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Row>,
}

pub(crate) struct Row {
    pub(crate) title: String,
    pub(crate) properties: Mapping,
    // Non-empty values by column name, as a page's property lines show them.
    pub(crate) cells: Values,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Date,
    YesNo,
    Number,
    Text,
}

impl Table {
    // The first column is the title; the rest become frontmatter keys.
    pub(crate) fn parse(text: &str) -> Self {
        let mut records = records(text.trim_start_matches('\u{feff}')).into_iter();
        let columns = records.next().unwrap_or_default();
        let cells: Vec<Vec<String>> = records
            .filter(|record| record.iter().any(|cell| !cell.trim().is_empty()))
            .collect();
        let keys = column_keys(&columns);
        let kinds: Vec<Kind> = (0..columns.len())
            .map(|column| kind_of(cells.iter().filter_map(|row| row.get(column))))
            .collect();
        let rows = cells
            .iter()
            .map(|row| {
                let mut properties = Mapping::new();
                let mut shown = Values::new();
                for (column, key) in keys.iter().enumerate().skip(1) {
                    let cell = row.get(column).map_or("", |cell| cell.trim());
                    // A property line holds only a value's first line.
                    if let Some(line) = cell.lines().next() {
                        shown
                            .entry(columns[column].clone())
                            .or_insert_with(|| line.trim_end().to_owned());
                    }
                    if let Some(value) = typed(cell, kinds[column]) {
                        properties.insert(Value::String(key.clone()), value);
                    }
                }
                Row {
                    title: row.first().map_or("", |cell| cell.trim()).to_owned(),
                    properties,
                    cells: shown,
                }
            })
            .collect();
        Self { columns, rows }
    }
}

// RFC 4180 records: `"` quotes a cell, `""` inside one is a quote, and quoted cells may span
// lines.
fn records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let (mut record, mut cell) = (Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            (false, '"') if cell.is_empty() => quoted = true,
            (false, ',') => record.push(std::mem::take(&mut cell)),
            (false, '\r') if chars.peek() == Some(&'\n') => {}
            (false, '\n' | '\r') => {
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            (false, c) => cell.push(c),
        }
    }
    if !cell.is_empty() || !record.is_empty() {
        record.push(cell);
        records.push(record);
    }
    records
}

// Lowercased, kebab-cased keys; reserved names get `notion-`, repeats `-2`, `-3`, ….
fn column_keys(columns: &[String]) -> Vec<String> {
    let mut used = HashSet::new();
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if index == 0 {
                return "title".to_owned();
            }
            let slug = slugify(column);
            let base = match RESERVED_KEYS.contains(&slug.as_str()) {
                true => format!("notion-{slug}"),
                false => slug,
            };
            let mut key = base.clone();
            let mut attempt = 1;
            while !used.insert(key.clone()) {
                attempt += 1;
                key = format!("{base}-{attempt}");
            }
            key
        })
        .collect()
}

// The one kind every non-empty value of a column fits; text when they differ or all are empty.
fn kind_of<'a>(cells: impl Iterator<Item = &'a String>) -> Kind {
    let mut values = cells
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty());
    let Some(first) = values.next() else {
        return Kind::Text;
    };
    let mut fits = [Kind::Date, Kind::YesNo, Kind::Number]
        .into_iter()
        .filter(|kind| typed(first, *kind).is_some())
        .collect::<Vec<_>>();
    for value in values {
        fits.retain(|kind| typed(value, *kind).is_some());
    }
    fits.first().copied().unwrap_or(Kind::Text)
}

// `cell` as `kind`, or None when it is empty or doesn't fit.
fn typed(cell: &str, kind: Kind) -> Option<Value> {
    if cell.is_empty() {
        return None;
    }
    match kind {
        Kind::Date => notion_date(cell).map(Value::String),
        Kind::YesNo => match cell {
            "Yes" => Some(Value::Bool(true)),
            "No" => Some(Value::Bool(false)),
            _ => None,
        },
        Kind::Number => number(cell).map(Value::Number),
        Kind::Text => Some(Value::String(cell.to_owned())),
    }
}

fn number(cell: &str) -> Option<Number> {
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !all_digits(whole) || !all_digits(fraction) {
        return None;
    }
    // A number would lose a leading zero.
    if whole.len() > 1 && whole.starts_with('0') {
        return None;
    }
    if digits.contains('.') {
        if fraction.is_empty() {
            return None;
        }
        let value = cell.parse::<f64>().ok()?;
        // Text when a digit would be lost; trailing zeros don't count.
        let written = cell.trim_end_matches('0').trim_end_matches('.');
        return (value.to_string() == written).then(|| Number::from(value));
    }
    cell.parse::<i64>().ok().map(Number::from)
}

// `YYYY-MM-DD` from a Notion date: "December 8, 2026", optionally with a time after it, or
// ISO `2026-12-08`; a range "A → B" keeps its start.
fn notion_date(cell: &str) -> Option<String> {
    let start = cell.split(RANGE_ARROW).next()?.trim();
    iso_date(start).or_else(|| written_date(start))
}

fn iso_date(text: &str) -> Option<String> {
    let date = text.get(..10)?;
    let rest = &text[10..];
    if !(rest.is_empty() || rest.starts_with(['T', ' '])) {
        return None;
    }
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    checked_date(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

// "December 8, 2026" or "Dec 8, 2026", then nothing or a time.
fn written_date(text: &str) -> Option<String> {
    let (month, rest) = text.split_once(' ')?;
    let (day, rest) = rest.split_once(", ")?;
    let year = rest.get(..4)?;
    let after = &rest[4..];
    if !(after.is_empty() || after.starts_with(' ')) {
        return None;
    }
    let month = month.to_lowercase();
    let number = MONTHS
        .iter()
        .position(|name| *name == month || (month.len() == 3 && name.starts_with(&month)))?;
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(day) || !all_digits(year) {
        return None;
    }
    checked_date(year.parse().ok()?, number as u32 + 1, day.parse().ok()?)
}

fn checked_date(year: u32, month: u32, day: u32) -> Option<String> {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (1..=days)
        .contains(&day)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}
