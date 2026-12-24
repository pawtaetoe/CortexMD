// JavaScript string semantics the JS codec relies on.
// - `\s` and `trim()` use ECMAScript's whitespace set, not Rust's.
// - Lengths and slices count UTF-16 code units.

use std::ops::Deref;

use fancy_regex::{RegexBuilder, RegexInput};

use crate::meter;

// ECMAScript WhiteSpace and LineTerminator, as a regex class body.
pub(crate) const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

// JS `.` without the `s` flag, as a regex class.
pub(crate) const DOT: &str = r"[^\n\r\x{2028}\x{2029}]";

pub(crate) fn is_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

pub(crate) fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_ws)
}

pub(crate) fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_ws)
}

pub(crate) fn is_blank(s: &str) -> bool {
    trim(s).is_empty()
}

// A built-in pattern, compiled.
pub(crate) struct Regex {
    regex: fancy_regex::Regex,
    backtrack_limit: usize,
}

impl Deref for Regex {
    type Target = fancy_regex::Regex;

    fn deref(&self) -> &Self::Target {
        &self.regex
    }
}

impl Regex {
    // Panics on an invalid pattern.
    fn new(pattern: &str, backtrack_limit: usize) -> Self {
        let built = RegexBuilder::new(pattern)
            .backtrack_limit(backtrack_limit)
            .build();
        match built {
            Ok(regex) => Self {
                regex,
                backtrack_limit,
            },
            Err(error) => panic!("invalid built-in pattern {pattern}: {error}"),
        }
    }

    pub(crate) fn copy(&self) -> Self {
        Self::new(self.regex.as_str(), self.backtrack_limit)
    }
}

pub(crate) fn re(pattern: &str) -> Regex {
    Regex::new(pattern, 1_000_000)
}

// As `re`, without the backtrack limit, for patterns linear in their match.
pub(crate) fn re_unlimited(pattern: &str) -> Regex {
    Regex::new(pattern, usize::MAX)
}

pub(crate) type Captures<'t> = fancy_regex::Captures<'t, str>;

// Regex failures only come from the backtrack limit, which counts as no match.
pub(crate) fn find_at<'t>(regex: &Regex, text: &'t str, pos: usize) -> Option<Captures<'t>> {
    let found = meter::search(regex, text.len() - pos, |regex| {
        regex.captures_from_pos(text, pos).ok().flatten()
    });
    if let Some(whole) = found.as_ref().and_then(|caps| caps.get(0)) {
        meter::found(regex, whole.as_str().len());
    }
    found
}

// As `find_at`, for a pattern whose matches all start with one of `starts`.
// Tries only those positions, each with its own backtrack limit.
// One unanchored search counts every position and gives up past about 1M.
pub(crate) fn find_at_starts<'t>(
    regex: &Regex,
    text: &'t str,
    pos: usize,
    starts: &[char],
) -> Option<Captures<'t>> {
    meter::search(regex, text.len() - pos, |regex| {
        let mut at = pos;
        while let Some(offset) = text[at..].find(starts) {
            at += offset;
            let input = RegexInput::new(text).from_pos(at).anchored(true);
            if let Ok(Some(caps)) = regex.captures_input(input) {
                return Some(caps);
            }
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
        None
    })
}

pub(crate) fn captures<'t>(regex: &Regex, text: &'t str) -> Option<Captures<'t>> {
    find_at(regex, text, 0)
}

pub(crate) fn test(regex: &Regex, text: &str) -> bool {
    meter::search(regex, text.len(), |regex| {
        regex.is_match(text).unwrap_or(false)
    })
}

pub(crate) fn group<'t>(caps: &Captures<'t>, index: usize) -> Option<&'t str> {
    caps.get(index).map(|m| m.as_str())
}

pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

// Byte offset of UTF-16 position `units`, rounded up to a char boundary.
pub(crate) fn byte_at_utf16(s: &str, units: usize) -> usize {
    let mut count = 0;
    for (index, c) in s.char_indices() {
        if count >= units {
            return index;
        }
        count += c.len_utf16();
    }
    s.len()
}

// JS `str.replace(/c*$/, '')` for one character.
pub(crate) fn rtrim_char(s: &str, c: char) -> &str {
    s.trim_end_matches(c)
}
