// Markers of ordered list lines: numbers, letters and roman numerals. Text that starts with
// initials, like `J. Kim`, looks the same, so letters make a list only as `starts_item` says.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::extensions::{
    HEADING_LINE, indent_units, interrupts_lazy_continuation, starts_other_block, starts_toggle,
};
use crate::js::{self, DOT, WS, captures, group, re, test};

static ORDERED_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^([{WS}]*)([0-9]+|[ivxlcdmIVXLCDM]+|[a-zA-Z]{{1,2}})([.)])[{WS}]+({DOT}*)$"
    ))
});

const ROMAN: [(i64, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];

fn to_roman(mut value: i64) -> String {
    let mut out = String::new();
    for (amount, numeral) in ROMAN {
        while value >= amount {
            out.push_str(numeral);
            value -= amount;
        }
    }
    out
}

fn from_roman(marker: &str) -> i64 {
    let lower = marker.to_ascii_lowercase();
    let mut index = 0;
    let mut total = 0;
    while index < lower.len() {
        let Some((amount, numeral)) = ROMAN
            .iter()
            .find(|(_, numeral)| lower[index..].starts_with(numeral))
        else {
            return 0;
        };
        total += amount;
        index += numeral.len();
    }
    total
}

fn is_valid_roman(marker: &str) -> bool {
    if marker.is_empty() || !marker.chars().all(|c| "ivxlcdmIVXLCDM".contains(c)) {
        return false;
    }
    let value = from_roman(marker);
    if value <= 0 {
        return false;
    }
    let expected = to_roman(value);
    if marker == marker.to_ascii_lowercase() {
        expected == marker
    } else {
        expected.to_ascii_uppercase() == marker
    }
}

fn detect_marker_type(marker: &str) -> Option<&'static str> {
    if marker.is_empty() || is_number(marker) {
        return None;
    }
    if is_valid_roman(marker) {
        return Some(if marker == marker.to_ascii_lowercase() {
            "i"
        } else {
            "I"
        });
    }
    let short = (1..=2).contains(&marker.len());
    if short && marker.chars().all(|c| c.is_ascii_lowercase()) {
        return Some("a");
    }
    if short && marker.chars().all(|c| c.is_ascii_uppercase()) {
        return Some("A");
    }
    None
}

// One or two letters as a position, `z` before `aa`.
fn from_alpha(marker: &str) -> i64 {
    marker.to_ascii_lowercase().bytes().fold(0, |position, b| {
        position * 26 + i64::from(b.wrapping_sub(b'a')) + 1
    })
}

fn marker_to_start(marker: &str) -> i64 {
    if is_number(marker) {
        return marker.parse().unwrap_or(i64::MAX);
    }
    match detect_marker_type(marker) {
        Some("i" | "I") => from_roman(marker),
        Some(_) => from_alpha(marker),
        None => 1,
    }
}

fn to_alpha(position: i64) -> String {
    const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    let letter = |index: i64| {
        usize::try_from(index)
            .ok()
            .and_then(|i| ALPHA.get(i))
            .map_or("undefined".to_string(), |b| (*b as char).to_string())
    };
    if position <= 26 {
        return letter(position - 1);
    }
    let first = (position - 1) / 26 - 1;
    let second = (position - 1) % 26;
    if first < 0 {
        letter(second)
    } else {
        format!("{}{}", letter(first), letter(second))
    }
}

// `getListMarker` without its delimiter: the marker of the item at `position`.
pub(crate) fn marker_at(kind: Option<&str>, position: i64) -> String {
    match kind {
        Some("a") => to_alpha(position),
        Some("A") => to_alpha(position).to_uppercase(),
        Some("i") => to_roman(position),
        Some("I") => to_roman(position).to_uppercase(),
        _ => position.to_string(),
    }
}

pub(crate) struct MarkerLine<'a> {
    // Width of the leading whitespace.
    pub indent: usize,
    pub marker: &'a str,
    pub delimiter: &'a str,
    pub content: &'a str,
}

// `line` as an ordered item's marker line.
pub(crate) fn marker_line(line: &str) -> Option<MarkerLine<'_>> {
    let caps = captures(&ORDERED_ITEM, line)?;
    let marker = group(&caps, 2)?;
    (is_number(marker) || detect_marker_type(marker).is_some()).then_some(MarkerLine {
        indent: js::utf16_len(group(&caps, 1)?),
        marker,
        delimiter: group(&caps, 3)?,
        content: group(&caps, 4)?,
    })
}

fn is_number(marker: &str) -> bool {
    marker.bytes().all(|b| b.is_ascii_digit())
}

// The markers of one list, read in order.
#[derive(Clone, Copy)]
pub(crate) struct ListMarkers {
    kind: Option<&'static str>,
    start: i64,
    // The first marker read as a letter where it is a roman numeral too, until the second
    // item tells which.
    letter: Option<(&'static str, i64)>,
    position: i64,
}

impl ListMarkers {
    pub(crate) fn new(first: &str) -> Self {
        let kind = detect_marker_type(first);
        let start = marker_to_start(first);
        let letter = match kind {
            Some("i") if first.len() <= 2 => Some(("a", from_alpha(first))),
            Some("I") if first.len() <= 2 => Some(("A", from_alpha(first))),
            _ => None,
        };
        Self {
            kind,
            start,
            letter,
            position: start,
        }
    }

    // Those of a list from `start`, up to its item at `index`.
    pub(crate) fn up_to(kind: &str, start: i64, index: usize) -> Self {
        let mut markers = Self::new(&marker_at(Some(kind), start));
        if index > 0 {
            markers.advance(&marker_at(Some(kind), start + 1));
            markers.position = start + index as i64;
        }
        markers
    }

    pub(crate) fn kind(&self) -> Option<&'static str> {
        self.kind
    }

    pub(crate) fn start(&self) -> i64 {
        self.start
    }

    pub(crate) fn goes_on_with(mut self, marker: &str) -> bool {
        self.advance(marker)
    }

    // Takes `marker` as the next item's, if it is: any number, or the next letter.
    pub(crate) fn advance(&mut self, marker: &str) -> bool {
        if self.kind.is_none() {
            return is_number(marker);
        }
        let letter = self.letter.take();
        if marker_at(self.kind, self.position + 1) == marker {
            self.position += 1;
            return true;
        }
        match letter {
            Some((kind, start)) if marker_at(Some(kind), start + 1) == marker => {
                *self = Self {
                    kind: Some(kind),
                    start,
                    letter: None,
                    position: start + 1,
                };
                true
            }
            _ => false,
        }
    }
}

// Whether `lines` start with an ordered item, or `None` if they end before that is clear.
// Any number starts one. Letters do only where the item is empty, holds more than text, or
// comes before the item with the next letter.
pub(crate) fn starts_item<S: AsRef<str>>(lines: &[S]) -> Option<bool> {
    let first = lines.first().and_then(|line| marker_line(line.as_ref()));
    let Some(first) = first else {
        return Some(false);
    };
    if is_number(first.marker) || is_empty_item(&first, &lines[1..]) {
        return Some(true);
    }
    // The text of a marker without any is on the lines below.
    let mut has_text = !first.content.is_empty();
    if !has_text {
        let next = 1 + lines[1..]
            .iter()
            .take_while(|line| js::is_blank(line.as_ref()))
            .count();
        let starts = starts_item(&lines[next..]);
        if starts != Some(false) {
            return starts;
        }
    }
    let markers = ListMarkers::new(first.marker);
    let mut after_blank = false;
    let mut nested: Option<(usize, ListMarkers)> = None;
    for (at, line) in lines.iter().enumerate().skip(1) {
        let line = line.as_ref();
        if js::is_blank(line) {
            after_blank = true;
            continue;
        }
        let item = marker_line(line);
        if indent_units(line) <= first.indent {
            if let Some(item) = item {
                let same_list = !after_blank || item.delimiter == first.delimiter;
                return Some(same_list && markers.goes_on_with(item.marker));
            }
            let toggle = lines
                .get(at + 1)
                .is_some_and(|next| starts_toggle(line, next.as_ref()));
            if after_blank || toggle || interrupts_lazy_continuation(line) {
                return Some(false);
            }
            has_text = true;
            continue;
        }
        if after_blank && has_text {
            return Some(true);
        }
        let is_text = !has_text && is_heading(line);
        after_blank = false;
        has_text = true;
        let Some(item) = item else {
            if !is_text && starts_other_block(&lines[at..]) {
                return Some(true);
            }
            continue;
        };
        let goes_on = nested.is_some_and(|(indent, markers)| {
            indent == item.indent && markers.goes_on_with(item.marker)
        });
        if goes_on || is_number(item.marker) || is_empty_item(&item, &lines[at + 1..]) {
            return Some(true);
        }
        nested = Some((item.indent, ListMarkers::new(item.marker)));
    }
    None
}

// Whether `item`, above `after`, has no text. A marker line that does not go on with its list
// may be that text.
fn is_empty_item<S: AsRef<str>>(item: &MarkerLine<'_>, after: &[S]) -> bool {
    if !item.content.is_empty() {
        return item.content == "&nbsp;";
    }
    let Some(at) = after.iter().position(|line| !js::is_blank(line.as_ref())) else {
        return true;
    };
    let line = after[at].as_ref();
    // Below a blank line, any indent sets text in.
    if at > 0 && indent_units(line) == 0 {
        return true;
    }
    let set_in = indent_units(line) > item.indent;
    match marker_line(line) {
        Some(next) => {
            is_number(next.marker)
                || next.content.is_empty()
                || (!set_in && ListMarkers::new(item.marker).goes_on_with(next.marker))
        }
        None => starts_other_block(&after[at..]) && !(set_in && is_heading(line)),
    }
}

// Whether `line` is a heading an empty item's marker line takes, where it reads as text.
fn is_heading(line: &str) -> bool {
    test(&HEADING_LINE, js::trim_start(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_roman_and_alpha_markers() {
        assert_eq!(detect_marker_type("iv"), Some("i"));
        assert_eq!(detect_marker_type("Mr"), None);
        assert_eq!(marker_to_start("c"), 100);
        assert_eq!(marker_to_start("b"), 2);
        assert!(marker_line("I. Introduction").is_some());
    }
}
