// Where inline links, images and references start and end, as marked's `link`, `reflink` and
// `nolink` rules read them. Those rules read far ahead at every `[`, so the brackets and
// parentheses of a source are paired once.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use super::ahead::{LastClose, NextMatch, backticks};
use super::block::collapse_ws;
use super::rules::LINK_TAIL;
use crate::js::{self, Regex, WS, captures, re};
use crate::meter;

static QUOTE_THEN_CLOSE: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    ['"', '\'', ')'].map(|close| {
        re(&format!(
            r"{}[{WS}]*\)",
            fancy_regex::escape(&close.to_string())
        ))
    })
});

// The brackets and backticks of one source, paired as link labels read them.
pub(crate) struct Labels<'s> {
    src: &'s str,
    stops: Vec<Stop>,
}

// A `[`, `]` or backtick that no backslash escapes. The rest are indices of other stops.
#[derive(Default)]
struct Stop {
    at: usize,
    // The bracket at or after it.
    bracket: Option<usize>,
    // Where a label reads on after it. Brackets in a label hold no others.
    next: Option<usize>,
    // The `]` such a label ends at.
    close: Option<usize>,
    // The next backticks right before a `]`, which may stand for themselves there.
    ticks: Option<usize>,
}

// A reference link or image.
pub(crate) struct Reference {
    pub label: Range<usize>,
    // What follows the label in its own brackets.
    pub name: Option<Range<usize>>,
    pub end: usize,
}

impl Reference {
    // Its end where only the text tells what is a reference: a `(` after it makes it none.
    pub(super) fn end_in_text(&self, src: &str) -> Option<usize> {
        if self.name.is_some() || !src[self.end..].starts_with('(') {
            return Some(self.end);
        }
        let label_end = self.label.end + 1;
        (label_end < self.end).then_some(label_end)
    }
}

impl<'s> Labels<'s> {
    pub(crate) fn new(src: &'s str) -> Self {
        let may_stop = |byte: &u8| matches!(byte, b'[' | b']' | b'`');
        let most = src.bytes().filter(may_stop).count();
        meter::charge_brief(most * size_of::<Stop>());
        let mut stops = Vec::with_capacity(most);
        let mut chars = src.char_indices();
        while let Some((at, c)) = chars.next() {
            if c == '\\' {
                chars.next();
            } else if matches!(c, '[' | ']' | '`') {
                stops.push(Stop {
                    at,
                    ..Stop::default()
                });
            }
        }
        let mut labels = Self { src, stops };
        labels.pair();
        labels
    }

    // From the end, so what follows a stop is known.
    fn pair(&mut self) {
        let runs = backtick_runs(self.src);
        for index in (0..self.stops.len()).rev() {
            let at = self.stops[index].at;
            let after = self.stops.get(index + 1);
            let next_bracket = after.and_then(|stop| stop.bracket);
            let mut bracket = Some(index);
            let mut next = None;
            let mut stands_alone = false;
            match self.src.as_bytes()[at] {
                b']' => {}
                b'[' => {
                    next = next_bracket
                        .filter(|close| self.is_close(*close))
                        .map(|close| close + 1);
                }
                _ => {
                    bracket = next_bracket;
                    let closing = runs.partition_point(|run| run.start <= at);
                    let end = runs[closing - 1].end;
                    stands_alone = end - at > 1 && self.src[end..].starts_with(']');
                    next = runs.get(closing).map(|run| self.first_from(run.end));
                }
            }
            let follower = next.and_then(|next| self.stops.get(next));
            let close = if self.is_close(index) {
                Some(index)
            } else {
                follower.and_then(|stop| stop.close)
            };
            let ticks = if stands_alone {
                Some(index)
            } else {
                follower.and_then(|stop| stop.ticks)
            };
            self.stops[index] = Stop {
                at,
                bracket,
                next,
                close,
                ticks,
            };
        }
    }

    fn is_close(&self, stop: usize) -> bool {
        self.src.as_bytes()[self.stops[stop].at] == b']'
    }

    // Index of the first stop at or after `from`.
    fn first_from(&self, from: usize) -> usize {
        self.stops.partition_point(|stop| stop.at < from)
    }

    // Where the label from `start` on may end, in the order marked tries them.
    fn ends(&self, start: usize) -> Vec<usize> {
        let first = self.stops.get(self.first_from(start));
        let mut ends = Vec::new();
        let mut ticks = first.and_then(|stop| stop.ticks);
        while let Some(index) = ticks {
            let stop = &self.stops[index];
            ends.push(stop.at + backticks(&self.src[stop.at..]));
            ticks = stop
                .next
                .and_then(|next| self.stops.get(next))
                .and_then(|stop| stop.ticks);
        }
        ends.reverse();
        let close = first.and_then(|stop| stop.close);
        ends.splice(..0, close.map(|close| self.stops[close].at));
        ends
    }

    // End of the label of a definition from `start` on, which holds no brackets nor is blank.
    fn definition_end(&self, start: usize) -> Option<usize> {
        let bracket = self.stops.get(self.first_from(start))?.bracket?;
        let end = self.stops[bracket].at;
        (self.is_close(bracket) && !js::is_blank(&self.src[start..end])).then_some(end)
    }

    // marked's `reflink` rule, or else its `nolink` rule, at `at`.
    pub(crate) fn reference(&self, at: usize) -> Option<Reference> {
        let start = label_start(self.src, at)?;
        let named = self.ends(start).into_iter().find_map(|end| {
            let name = end + 2;
            let close = self.src[end..]
                .starts_with("][")
                .then(|| self.definition_end(name))??;
            Some(Reference {
                label: start..end,
                name: Some(name..close),
                end: close + 1,
            })
        });
        named.or_else(|| {
            let end = self.definition_end(start)?;
            let has_empty_name = self.src[end + 1..].starts_with("[]");
            Some(Reference {
                label: start..end,
                name: None,
                end: end + 1 + if has_empty_name { 2 } else { 0 },
            })
        })
    }

    // How often each label without brackets stands in brackets.
    pub(super) fn counts(&self) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for stop in &self.stops {
            let start = stop.at + 1;
            if self.src[stop.at..].starts_with('[')
                && let Some(end) = self.definition_end(start)
            {
                *counts.entry(bare_label(&self.src[start..end])).or_default() += 1;
            }
        }
        counts
    }

    // The definition `reference` names.
    pub(crate) fn key(&self, reference: &Reference) -> String {
        let name = reference.name.as_ref().unwrap_or(&reference.label);
        collapse_ws(&self.src[name.clone()]).to_lowercase()
    }
}

// `label` without space or the quote markers between its lines.
pub(super) fn bare_label(label: &str) -> String {
    let is_kept = |c: &char| !js::is_ws(*c) && *c != '>';
    label
        .chars()
        .filter(is_kept)
        .collect::<String>()
        .to_lowercase()
}

// Where the label of the link or image at `at` starts.
fn label_start(src: &str, at: usize) -> Option<usize> {
    let rest = &src[at..];
    let label = rest.strip_prefix('!').unwrap_or(rest).strip_prefix('[')?;
    Some(src.len() - label.len())
}

pub(super) fn backtick_runs(src: &str) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut at = 0;
    while let Some(offset) = src[at..].find('`') {
        let start = at + offset;
        at = start + backticks(&src[start..]);
        runs.push(start..at);
    }
    meter::charge_brief(2 * runs.len() * size_of::<Range<usize>>());
    runs
}

// How the parentheses of a source nest, for link addresses, which end at the first `)` that
// closes none of their own.
struct Parens {
    // Those open before each byte, below zero where more are closed.
    depths: Vec<i32>,
    // The first `)` from each byte that closes nothing opened after it, in the same word.
    closers: Vec<Option<usize>>,
}

impl Parens {
    fn new(src: &str) -> Self {
        let bytes = src.as_bytes();
        meter::charge_brief(bytes.len() * size_of::<(i32, u8, Option<usize>)>());
        // Escaped ones count as text.
        let mut depths = Vec::with_capacity(bytes.len() + 1);
        let mut kinds = Vec::with_capacity(bytes.len());
        let mut depth = 0;
        let mut escaped = false;
        for byte in bytes {
            depths.push(depth);
            let kind = if escaped { b'\\' } else { *byte };
            escaped = kind == b'\\' && !escaped;
            depth += i32::from(kind == b'(') - i32::from(kind == b')');
            kinds.push(if *byte <= b' ' { b' ' } else { kind });
        }
        depths.push(depth);
        let mut closers = vec![None; bytes.len() + 1];
        for (at, kind) in kinds.iter().enumerate().rev() {
            closers[at] = match kind {
                b' ' => None,
                b')' => Some(at),
                b'(' => closers[at + 1].and_then(|own: usize| closers[own + 1]),
                _ => closers[at + 1],
            };
        }
        Self { depths, closers }
    }
}

// The parts of an inline link or image, as marked's `link` rule captures them.
pub(super) struct LinkMatch {
    pub label: Range<usize>,
    pub tail: LinkTail,
}

pub(super) struct LinkTail {
    pub href: Range<usize>,
    // With its quotes.
    pub title: Option<Range<usize>>,
    pub end: usize,
}

// Remembered searches for the links of one source.
pub(super) struct Links<'s> {
    src: &'s str,
    pub labels: Labels<'s>,
    parens: Parens,
    close: NextMatch,
    word_end: NextMatch,
    last_close: LastClose,
    title_ends: [NextMatch; 3],
    title_closes: [NextMatch; 3],
}

impl<'s> Links<'s> {
    pub(super) fn new(src: &'s str) -> Self {
        Self {
            src,
            labels: Labels::new(src),
            parens: Parens::new(src),
            close: NextMatch::default(),
            word_end: NextMatch::default(),
            last_close: LastClose::default(),
            title_ends: Default::default(),
            title_closes: Default::default(),
        }
    }

    // marked's `link` rule, at `at`.
    pub(super) fn link(&mut self, at: usize) -> Option<LinkMatch> {
        let start = label_start(self.src, at)?;
        let ends = self.labels.ends(start);
        let (label_end, tail) = ends.into_iter().find_map(|end| {
            let is_link = self.src[end..].starts_with("](");
            let tail = is_link.then(|| self.link_tail(end + 2))??;
            Some((end, tail))
        })?;
        Some(LinkMatch {
            label: start..label_end,
            tail: self.whole_address(label_end + 2, tail)?,
        })
    }

    // The address, title and end of a link whose `(` ends at `at`.
    fn link_tail(&mut self, at: usize) -> Option<LinkTail> {
        let src = self.src;
        self.close.next(src, at, &[')'])?;
        let start = src.len() - js::trim_start(&src[at..]).len();
        if let Some(end) = bracketed_address(src, start)
            && let Some(tail) = self.after_address(start..end)
        {
            return Some(tail);
        }
        // Up to a space, or else to the last `)` before it.
        let word_end = self.word_end.end_of(src, start, |c| c > ' ');
        if let Some(tail) = self.after_address(start..word_end) {
            return Some(tail);
        }
        if let Some(end) = self.last_close.between(src, start, word_end) {
            return Some(LinkTail {
                href: start..end,
                title: None,
                end: end + 1,
            });
        }
        // Only a title, after a space read as a leading one above.
        let gap = start.checked_sub(1).filter(|gap| *gap >= at)?;
        matches!(src.as_bytes()[gap], b' ' | b'\t' | b'\n').then(|| self.after_address(gap..gap))?
    }

    // `tail` of the link whose `(` ends at `at`, up to where its address ends as marked checks
    // it afterwards, or None when it is none.
    fn whole_address(&mut self, at: usize, tail: LinkTail) -> Option<LinkTail> {
        let Range { start, end } = tail.href;
        let href = js::trim(&self.src[start..end]);
        if href.starts_with('<') {
            let before = href.strip_suffix('>')?;
            let slashes = before.len() - before.trim_end_matches('\\').len();
            return slashes.is_multiple_of(2).then_some(tail);
        }
        if let Some(own) = self.parens.closers[start].filter(|own| *own < end) {
            // marked counts from the label's end, so leading spaces shorten the link.
            return Some(LinkTail {
                href: start..own,
                title: None,
                end: at + (own - start) + 1,
            });
        }
        let next_close = self.close.next(self.src, start, &[')']);
        let has_close = next_close.is_some_and(|close| close < end);
        let is_balanced = self.parens.depths[start] == self.parens.depths[end];
        (is_balanced || !has_close).then_some(tail)
    }

    // The link with the address `href`, or None when what follows it ends no link.
    fn after_address(&mut self, href: Range<usize>) -> Option<LinkTail> {
        let rest = &self.src[href.end..];
        let after_spaces = js::trim_start(rest);
        let next = self.src.len() - after_spaces.len();
        let quote = after_spaces.chars().next()?;
        if quote != ')' {
            let slot = ['"', '\'', '('].iter().position(|open| *open == quote)?;
            if next == href.end || !self.title_ends(next + 1, slot) {
                return None;
            }
        }
        let caps = captures(&LINK_TAIL, rest)?;
        let range = |index| {
            let part = caps.get(index)?;
            Some(href.end + part.start()..href.end + part.end())
        };
        Some(LinkTail {
            title: range(1),
            end: range(0)?.end,
            href,
        })
    }

    // Whether a title from `from` ends in its quote and then the link's `)`.
    fn title_ends(&mut self, from: usize, slot: usize) -> bool {
        let close = ['"', '\'', ')'][slot];
        // An escaped quote may close it as well, but none past the first plain one.
        let last = self.title_ends[slot].next_by(self.src, from, |src, from| {
            let is_plain = |at: &usize| !src[..*at].ends_with('\\');
            src[from..]
                .match_indices(close)
                .map(|(index, _)| from + index)
                .find(is_plain)
        });
        let closing = self.title_closes[slot].next_by(self.src, from, |src, from| {
            let found = js::find_at(&QUOTE_THEN_CLOSE[slot], src, from)?;
            found.get(0).map(|found| found.start())
        });
        closing.is_some_and(|closing| last.is_none_or(|last| closing <= last))
    }
}

// End of the `<...>` address at `start`, on one line and not empty.
fn bracketed_address(src: &str, start: usize) -> Option<usize> {
    let mut rest = src[start..].strip_prefix('<')?.char_indices();
    while let Some((index, c)) = rest.next() {
        match c {
            '\\' => {
                let escaped = rest.next()?.1;
                if matches!(escaped, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                    return None;
                }
            }
            '>' if index > 0 => return Some(start + 1 + index + 1),
            '>' | '<' | '\n' => return None,
            _ => {}
        }
    }
    None
}
