// What a saved view does to a page's sub-pages (docs/03 §4 item 3): the filters it keeps
// them by, the order it sorts them in, the relations it shows as page chips, and a gallery
// card's text. Every client and agent gets these from here.

use std::cmp::Ordering;

use serde_json::{Map, Value};

use crate::index::links::note_links;
use crate::notes::calendar::is_date;
use crate::notes::property_defs::{PropertyDef, same_name};
use crate::notes::views::{Condition, ViewFilter, ViewSort};

// The workflow's statuses in order, as a status column sorts.
const STATUSES: [&str; 5] = ["active", "review", "backlog", "done", "archived"];
// Longest gallery card text, in characters, before an ellipsis.
const EXCERPT_CHARS: usize = 180;
// The row's own title, which filters and sorts name like a property.
pub const TITLE: &str = "title";

// A sub-page as a view sees it.
pub struct ViewRow<'a> {
    pub title: &'a str,
    pub properties: &'a Map<String, Value>,
}

impl ViewRow<'_> {
    fn value(&self, property: &str) -> Option<&Value> {
        self.properties.get(property)
    }

    // The property's value as texts: one per list item, none when empty or missing.
    fn texts(&self, property: &str) -> Vec<String> {
        if property == TITLE {
            return vec![self.title.to_owned()];
        }
        let mut texts = Vec::new();
        if let Some(value) = self.value(property) {
            push_texts(value, &mut texts);
        }
        texts.retain(|text| !text.trim().is_empty());
        texts
    }

    // Whether the row passes every filter and holds `search` (any case) in its title or a
    // property; a blank search holds everything.
    pub fn keeps(&self, filters: &[ViewFilter], search: &str) -> bool {
        filters.iter().all(|filter| self.passes(filter)) && self.holds(search)
    }

    fn holds(&self, search: &str) -> bool {
        let needle = search.trim().to_lowercase();
        if needle.is_empty() || self.title.to_lowercase().contains(&needle) {
            return true;
        }
        self.properties.values().any(|value| {
            let mut texts = Vec::new();
            push_texts(value, &mut texts);
            texts
                .iter()
                .any(|text| text.to_lowercase().contains(&needle))
        })
    }

    fn passes(&self, filter: &ViewFilter) -> bool {
        let texts = self.texts(&filter.property);
        let equal = |wanted: &str| {
            texts
                .iter()
                .any(|text| text.trim().to_lowercase() == wanted.trim().to_lowercase())
        };
        let days = || texts.iter().filter_map(|text| day_of(text));
        match &filter.condition {
            Condition::Is(wanted) => equal(wanted),
            Condition::IsNot(wanted) => !equal(wanted),
            Condition::Contains(part) => {
                let part = part.trim().to_lowercase();
                texts.iter().any(|text| text.to_lowercase().contains(&part))
            }
            Condition::IsEmpty => texts.is_empty(),
            Condition::IsNotEmpty => !texts.is_empty(),
            Condition::Before(day) => days().any(|have| have < day.as_str()),
            Condition::After(day) => days().any(|have| have > day.as_str()),
            Condition::Checked => self.value(&filter.property) == Some(&Value::Bool(true)),
            Condition::Unchecked => self.value(&filter.property) != Some(&Value::Bool(true)),
        }
    }

    // The order of `self` before `other` by each sort in turn: a status in workflow order,
    // a select among `properties` in its choices' order, numbers by value, other text any case,
    // and empty values last either way.
    pub fn compare_with(
        &self,
        other: &ViewRow,
        sorts: &[ViewSort],
        properties: &[PropertyDef],
    ) -> Ordering {
        sorts
            .iter()
            .map(|sort| {
                let choices = properties
                    .iter()
                    .find(|property| property.name == sort.property)
                    .map_or(&[][..], |property| property.choices.as_slice());
                self.compare_by(other, sort, choices)
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }

    fn compare_by(&self, other: &ViewRow, sort: &ViewSort, choices: &[String]) -> Ordering {
        let key = sort.property.as_str();
        let (a, b) = (self.sort_text(key), other.sort_text(key));
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            (false, false) => {}
        }
        let order = match (self.value(key), other.value(key)) {
            _ if key == "status" => status_rank(&a)
                .cmp(&status_rank(&b))
                .then_with(|| compare_text(&a, &b)),
            _ if !choices.is_empty() => {
                let rank = |row: &ViewRow| {
                    let first = row.texts(key).into_iter().next().unwrap_or_default();
                    choice_rank(choices, &first)
                };
                rank(self)
                    .cmp(&rank(other))
                    .then_with(|| compare_text(&a, &b))
            }
            (Some(Value::Number(x)), Some(Value::Number(y))) => {
                let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
                x.partial_cmp(&y).unwrap_or(Ordering::Equal)
            }
            _ => compare_text(&a, &b),
        };
        if sort.descending {
            order.reverse()
        } else {
            order
        }
    }

    fn sort_text(&self, key: &str) -> String {
        self.texts(key).join(", ")
    }
}

// A value's texts: scalars as written, list items each, a map as JSON.
fn push_texts(value: &Value, texts: &mut Vec<String>) {
    match value {
        Value::Null => {}
        Value::String(text) => texts.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| push_texts(item, texts)),
        other => texts.push(other.to_string()),
    }
}

// The day a date or date-time value starts with.
fn day_of(text: &str) -> Option<&str> {
    let day = text.trim().get(..10)?;
    is_date(day).then_some(day)
}

// A choice's place among `choices` (any case); one not among them after every choice.
fn choice_rank(choices: &[String], value: &str) -> usize {
    let value = value.trim();
    choices
        .iter()
        .position(|choice| same_name(choice, value))
        .unwrap_or(choices.len())
}

fn status_rank(status: &str) -> usize {
    let status = status.trim().to_lowercase();
    STATUSES
        .iter()
        .position(|known| *known == status)
        .unwrap_or(STATUSES.len())
}

// Natural order any case, then exact, so "a" and "A" keep one order. Mirrors the
// app's `compareNatural`: "Item 2" before "Item 10", and "02" ties with "2".
pub fn compare_text(a: &str, b: &str) -> Ordering {
    compare_folded(a, b).then_with(|| a.cmp(b))
}

// Lowercased chars compared one by one, digit runs by value.
fn compare_folded(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().flat_map(char::to_lowercase).peekable();
    let mut right = b.chars().flat_map(char::to_lowercase).peekable();
    // Inside a text run, where a run of digits ends it and so sorts first.
    let mut in_text = false;
    loop {
        let (x, y) = match (left.peek(), right.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&x), Some(&y)) => (x, y),
        };
        let order = match (x.is_ascii_digit(), y.is_ascii_digit()) {
            (true, true) => {
                in_text = false;
                compare_numbers(&mut left, &mut right)
            }
            (true, false) if in_text => Ordering::Less,
            (false, true) if in_text => Ordering::Greater,
            _ => {
                in_text = true;
                left.next();
                right.next();
                x.cmp(&y)
            }
        };
        if order.is_ne() {
            return order;
        }
    }
}

// Takes a digit run from each side and orders them by value, leading zeros ignored.
fn compare_numbers(
    left: &mut std::iter::Peekable<impl Iterator<Item = char>>,
    right: &mut std::iter::Peekable<impl Iterator<Item = char>>,
) -> Ordering {
    while left.next_if_eq(&'0').is_some() {}
    while right.next_if_eq(&'0').is_some() {}
    let mut first_difference = Ordering::Equal;
    loop {
        let x = left.next_if(char::is_ascii_digit);
        let y = right.next_if(char::is_ascii_digit);
        match (x, y) {
            (None, None) => return first_difference,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                if first_difference.is_eq() {
                    first_difference = x.cmp(&y);
                }
            }
        }
    }
}

// A page a relation property names: `[[slug#heading|alias]]` as `slug` and its alias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationLink {
    pub slug: String,
    pub alias: Option<String>,
}

// The relation properties of a page: each key whose value is a `[[link]]`, or a list of
// nothing but `[[links]]`, with the pages they name, by key.
pub fn relations(properties: &Map<String, Value>) -> Vec<(String, Vec<RelationLink>)> {
    let mut found: Vec<(String, Vec<RelationLink>)> = properties
        .iter()
        .filter_map(|(key, value)| {
            let links: Option<Vec<RelationLink>> = match value {
                Value::String(text) => relation_link(text).map(|link| vec![link]),
                Value::Array(items) if !items.is_empty() => items
                    .iter()
                    .map(|item| item.as_str().and_then(relation_link))
                    .collect(),
                _ => None,
            };
            Some((key.clone(), links?))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn relation_link(text: &str) -> Option<RelationLink> {
    let text = text.trim();
    let inner = text.strip_prefix("[[")?.strip_suffix("]]")?;
    if inner.contains("[[") || inner.contains("]]") {
        return None;
    }
    let [link] = note_links(text).try_into().ok()?;
    let alias = inner
        .split_once('|')
        .map(|(_, alias)| alias.trim())
        .filter(|alias| !alias.is_empty());
    Some(RelationLink {
        slug: link.slug.to_owned(),
        alias: alias.map(str::to_owned),
    })
}

// A gallery card's text: the start of the body's prose, Markdown marks dropped, on one line.
pub fn excerpt(body: &str) -> String {
    let mut words = String::new();
    let mut open_fence: Option<(char, usize)> = None;
    for line in body.lines() {
        let line = line.trim();
        let run = fence_run(line);
        match (open_fence, run) {
            (None, Some(run)) => {
                open_fence = Some(run);
                continue;
            }
            // Closes only on the same mark, at least as long, with nothing after it.
            (Some((mark, length)), Some((run_mark, run_length)))
                if run_mark == mark && run_length >= length && line.len() == run_length =>
            {
                open_fence = None;
                continue;
            }
            _ => {}
        }
        if open_fence.is_some() || line.is_empty() || is_markup_line(line) {
            continue;
        }
        let text = plain_line(line);
        if text.is_empty() {
            continue;
        }
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(&text);
        if words.chars().count() > EXCERPT_CHARS {
            break;
        }
    }
    match words.char_indices().nth(EXCERPT_CHARS) {
        Some((cut, _)) => format!("{}…", words[..cut].trim_end()),
        None => words,
    }
}

// The backtick or tilde run of three or more opening `line`, as `(mark, length)`.
fn fence_run(line: &str) -> Option<(char, usize)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.len() - line.trim_start_matches(mark).len();
    (length >= 3).then_some((mark, length))
}

// Lines with no prose of their own: embeds, rules, tables, math and HTML.
fn is_markup_line(line: &str) -> bool {
    ["![[", "![", "---", "***", "|", "$$", "<"]
        .iter()
        .any(|start| line.starts_with(start))
}

// A line's words: its block marker, emphasis and code marks and link brackets dropped.
fn plain_line(line: &str) -> String {
    let mut line = line.trim_start_matches('#').trim_start();
    for marker in ["> ", "- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        line = line.strip_prefix(marker).unwrap_or(line);
    }
    if let Some((number, rest)) = line.split_once(". ")
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
    {
        line = rest;
    }
    let mut plain = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        plain.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            plain.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let inner = &after[..end];
        let shown = match inner.split_once('|') {
            Some((_, alias)) => alias,
            None => inner
                .split('#')
                .next()
                .unwrap_or(inner)
                .rsplit('/')
                .next()
                .unwrap_or(inner),
        };
        plain.push_str(shown.trim());
        rest = &after[end + 2..];
    }
    plain.push_str(rest);
    plain
        .replace("**", "")
        .replace("__", "")
        .replace(['`', '*', '~'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn filter(property: &str, condition: Condition) -> ViewFilter {
        ViewFilter {
            property: property.into(),
            condition,
        }
    }

    fn keeps(properties: Value, condition: Condition, property: &str) -> bool {
        let properties = map(properties);
        let row = ViewRow {
            title: "Plan",
            properties: &properties,
        };
        row.keeps(&[filter(property, condition)], "")
    }

    #[test]
    fn is_and_is_not_compare_text_any_case_and_any_list_item() {
        let row = json!({"status": "Active", "tags": ["web", "app"], "points": 3});
        assert!(keeps(row.clone(), Condition::Is("active".into()), "status"));
        assert!(keeps(row.clone(), Condition::Is("app".into()), "tags"));
        assert!(keeps(row.clone(), Condition::Is("3".into()), "points"));
        assert!(!keeps(row.clone(), Condition::Is("done".into()), "status"));
        assert!(keeps(
            row.clone(),
            Condition::IsNot("done".into()),
            "status"
        ));
        assert!(!keeps(row.clone(), Condition::IsNot("web".into()), "tags"));
        // A page without the property is not "done".
        assert!(keeps(row, Condition::IsNot("done".into()), "owner"));
    }

    #[test]
    fn contains_finds_part_of_a_value_and_the_title_counts_as_a_property() {
        let row = json!({"owner": "Ann Lee"});
        assert!(keeps(
            row.clone(),
            Condition::Contains("lee".into()),
            "owner"
        ));
        assert!(!keeps(
            row.clone(),
            Condition::Contains("bob".into()),
            "owner"
        ));
        assert!(keeps(row, Condition::Contains("pla".into()), TITLE));
    }

    #[test]
    fn empty_means_missing_blank_or_an_empty_list() {
        for value in [
            json!({}),
            json!({"owner": ""}),
            json!({"owner": []}),
            json!({"owner": null}),
        ] {
            assert!(keeps(value.clone(), Condition::IsEmpty, "owner"), "{value}");
            assert!(!keeps(value, Condition::IsNotEmpty, "owner"));
        }
        assert!(keeps(
            json!({"owner": "Ann"}),
            Condition::IsNotEmpty,
            "owner"
        ));
    }

    #[test]
    fn before_and_after_compare_days_and_skip_values_that_arent_dates() {
        let row = json!({"due": "2026-12-10", "start": "2026-12-10T09:00", "note": "soon"});
        let before = |day: &str, key: &str| keeps(row.clone(), Condition::Before(day.into()), key);
        let after = |day: &str, key: &str| keeps(row.clone(), Condition::After(day.into()), key);
        assert!(before("2026-12-11", "due"));
        assert!(!before("2026-12-10", "due"));
        assert!(after("2026-12-09", "due"));
        assert!(!after("2026-12-10", "due"));
        assert!(before("2026-12-11", "start"));
        assert!(!before("2027-01-01", "note"));
        assert!(!after("2000-01-01", "missing"));
    }

    #[test]
    fn checked_takes_only_true() {
        assert!(keeps(json!({"done": true}), Condition::Checked, "done"));
        assert!(!keeps(json!({"done": "true"}), Condition::Checked, "done"));
        assert!(keeps(json!({"done": false}), Condition::Unchecked, "done"));
        assert!(keeps(json!({}), Condition::Unchecked, "done"));
    }

    #[test]
    fn search_finds_the_title_or_any_value() {
        let properties = map(json!({"tags": ["flutter"]}));
        let row = ViewRow {
            title: "Native app",
            properties: &properties,
        };
        assert!(row.keeps(&[], "NATIVE"));
        assert!(row.keeps(&[], "flut"));
        assert!(row.keeps(&[], "  "));
        assert!(!row.keeps(&[], "rust"));
    }

    fn sorted(rows: &[(&str, Value)], sorts: &[ViewSort]) -> Vec<String> {
        let maps: Vec<_> = rows
            .iter()
            .map(|(title, value)| (*title, map(value.clone())))
            .collect();
        let mut views: Vec<ViewRow> = maps
            .iter()
            .map(|(title, properties)| ViewRow { title, properties })
            .collect();
        views.sort_by(|a, b| a.compare_with(b, sorts, &[]));
        views.iter().map(|row| row.title.to_owned()).collect()
    }

    fn by(property: &str, descending: bool) -> ViewSort {
        ViewSort {
            property: property.into(),
            descending,
        }
    }

    #[test]
    fn numbers_sort_by_value_and_empty_values_go_last_either_way() {
        let rows = [
            ("Ten", json!({"n": 10})),
            ("None", json!({})),
            ("Two", json!({"n": 2})),
        ];
        assert_eq!(sorted(&rows, &[by("n", false)]), ["Two", "Ten", "None"]);
        assert_eq!(sorted(&rows, &[by("n", true)]), ["Ten", "Two", "None"]);
    }

    #[test]
    fn status_sorts_in_workflow_order_then_unknown_ones_by_name() {
        let rows = [
            ("A", json!({"status": "done"})),
            ("B", json!({"status": "parked"})),
            ("C", json!({"status": "active"})),
            ("D", json!({"status": "backlog"})),
        ];
        assert_eq!(sorted(&rows, &[by("status", false)]), ["C", "D", "A", "B"]);
    }

    #[test]
    fn a_second_sort_orders_what_the_first_leaves_equal() {
        let rows = [
            ("A", json!({"owner": "Bo", "due": "2026-12-02"})),
            ("B", json!({"owner": "ann", "due": "2026-12-03"})),
            ("C", json!({"owner": "Bo", "due": "2026-12-01"})),
        ];
        assert_eq!(
            sorted(&rows, &[by("owner", false), by("due", true)]),
            ["B", "A", "C"]
        );
        assert_eq!(sorted(&rows, &[by(TITLE, true)]), ["C", "B", "A"]);
    }

    #[test]
    fn text_sorts_numbers_in_it_by_value() {
        use Ordering::{Equal, Greater, Less};
        let cases = [
            ("Item 2", "Item 10", Less),
            ("item 10", "Item 9", Greater),
            ("v1.10", "v1.9", Greater),
            ("9", "10", Less),
            // Leading zeros tie on value, then the exact text decides.
            ("02", "2", Less),
            ("Item 007", "item 7", Less),
            ("0", "00", Less),
            // Any case first, then exact.
            ("apple", "Banana", Less),
            ("A", "a", Less),
            ("same", "same", Equal),
            // A shorter text run, ended by digits or nothing, sorts first.
            ("a1", "a b", Less),
            ("a", "a1", Less),
            ("", "a", Less),
            // At the start of a run, digits and other text compare as written.
            ("1", " ", Greater),
            ("99", "a", Less),
        ];
        for (a, b, order) in cases {
            assert_eq!(compare_text(a, b), order, "{a:?} vs {b:?}");
            assert_eq!(compare_text(b, a), order.reverse(), "{b:?} vs {a:?}");
        }
    }

    #[test]
    fn title_sorts_are_natural() {
        let rows = [
            ("Week 10", json!({})),
            ("week 2", json!({})),
            ("Week 1", json!({})),
        ];
        assert_eq!(
            sorted(&rows, &[by(TITLE, false)]),
            ["Week 1", "week 2", "Week 10"]
        );
    }

    #[test]
    fn relations_are_values_made_only_of_links() {
        let properties = map(json!({
            "project": "[[projects/alpha]]",
            "people": ["[[people/ann|Ann]]", "[[people/bo#Notes]]"],
            "mixed": ["[[people/ann]]", "Bo"],
            "text": "see [[x]]",
            "empty": [],
        }));
        let found = relations(&properties);
        let keys: Vec<&str> = found.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["people", "project"]);
        assert_eq!(
            found[0].1,
            [
                RelationLink {
                    slug: "people/ann".into(),
                    alias: Some("Ann".into())
                },
                RelationLink {
                    slug: "people/bo".into(),
                    alias: None
                },
            ]
        );
        assert_eq!(found[1].1[0].slug, "projects/alpha");
    }

    #[test]
    fn an_excerpt_is_the_bodys_prose_on_one_line() {
        let body = "# Plan\n\n![[a1b2.png]]\n```\ncode\n```\n- [ ] Ship **the** app with [[people/ann|Ann]]\n> Quote `x`\n";
        assert_eq!(excerpt(body), "Plan Ship the app with Ann Quote x");
        let long = "word ".repeat(100);
        let cut = excerpt(&long);
        assert!(cut.ends_with('…'));
        assert_eq!(cut.chars().count(), EXCERPT_CHARS);
        assert_eq!(excerpt("![[x.png]]\n"), "");
    }

    #[test]
    fn an_excerpt_skips_a_code_block_until_its_own_fence_closes_it() {
        let nested = "````md\n```\ninner code\n```\n````\nAfter\n";
        assert_eq!(excerpt(nested), "After");
        let tilde = "~~~\n```\nstill code\n~~~\nAfter\n";
        assert_eq!(excerpt(tilde), "After");
        let info = "```\ncode\n```rust\nstill code\n```\nAfter\n";
        assert_eq!(excerpt(info), "After");
    }
}
