// The tokenizer extensions the JS codec registers with marked, in the order
// marked tries them (last registered first):
// - block: fileEmbed, details, callout, blockMath, table, taskList, orderedList;
// - inline: reviewHighlight, wikilink, inlineMath, underline.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::block::{advance, opens_table, starts_with_table, table_columns};
use super::{Kind, Lexer, MAX_NESTING, Token, shared};
use crate::escape::INLINE_MATH;
use crate::js::{self, DOT, WS, captures, group, re, test};

static EMBED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^!\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\][ \t]*(?:\n|$)"));
static DETAILS_OPEN: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^<details>[ \t]*\n<summary>({DOT}*?)</summary>[ \t]*(?:\n|$)"
    ))
});
static CALLOUT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^> ?\[!([A-Za-z]+)\][ \t]*([^\n]*)(?:\n|$)((?:>[^\n]*(?:\n|$))*)"));
static BLOCK_MATH: LazyLock<Regex> = LazyLock::new(|| re(r"^\$\$([^$]+)\$\$"));
static WIDTHS_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^<!-- column-widths:((?: +(?:[0-9]+|-))+) -->[ \t]*\n"));
static TASK_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^([{WS}]*)([-+*])[{WS}]+\[([ xX])\][{WS}]+({DOT}*)$"
    ))
});
static TASK_START: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^[{WS}]*[-+*][{WS}]+\[([ xX])\][{WS}]+")));
static ORDERED_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^([{WS}]*)([0-9]+|[ivxlcdmIVXLCDM]+|[a-zA-Z]{{1,2}})([.)])[{WS}]+({DOT}*)$"
    ))
});
static THEMATIC_BREAK: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|(?:\*[ \t]*){3,})$"));
static HEADING_START: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^#{{1,6}}(?:[{WS}]|$)")));
// A heading with text on its line.
pub(crate) static HEADING_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^#{{1,6}}[{WS}&&[^\n]]+[^{WS}]")));
pub(crate) static FENCE_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:`{3,}[^`\n]*$|~{3,})"));
static BULLET_START: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^[-+*][{WS}]+")));
static REVIEW_MARK: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^<mark data-c="(c[0-9]+)">([\s\S]*?)</mark>"#));
static UNDERLINE_CODE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)"));

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

// Where each block extension's `start` would match, by line-start needle.
#[derive(Clone, Copy)]
enum Needle {
    Embed,
    Details,
    Callout,
    Math,
    Widths,
}

const NEEDLES: [Needle; 5] = [
    Needle::Embed,
    Needle::Details,
    Needle::Callout,
    Needle::Math,
    Needle::Widths,
];

impl Needle {
    fn matches(self, s: &str) -> bool {
        match self {
            Needle::Embed => s.starts_with("![["),
            Needle::Details => s.starts_with("<details>"),
            Needle::Callout => s.starts_with(">[!") || s.starts_with("> [!"),
            Needle::Math => s.starts_with("$$"),
            Needle::Widths => s.starts_with("<!-- column-widths:"),
        }
    }

    // A substring every match contains, for a fast scan.
    fn probe(self) -> &'static str {
        match self {
            Needle::Embed => "![[",
            Needle::Details => "<details>",
            Needle::Callout => "[!",
            Needle::Math => "$$",
            Needle::Widths => "<!-- column-widths:",
        }
    }

    // Offset from the probe back to where the match would start.
    fn back_offsets(self) -> &'static [usize] {
        match self {
            Needle::Callout => &[1, 2],
            _ => &[0],
        }
    }
}

// Line-start scans over one source, remembered as the block loop moves forward.
pub(super) struct BlockStarts<'a> {
    base: &'a str,
    cache: [Option<(usize, Option<usize>)>; 5],
    uneven_table: Option<UnevenTable>,
}

// The next uneven table for every position in `searched`, which ends at it or at the block's end.
struct UnevenTable {
    searched: Range<usize>,
    at: Option<usize>,
}

impl<'a> BlockStarts<'a> {
    pub(super) fn new(base: &'a str) -> Self {
        Self {
            base,
            cache: [None; 5],
            uneven_table: None,
        }
    }

    // First line after `after`, in the same run of text, over a delimiter row of another width.
    // The paragraph rule ends the text there as for a table; a cut lets it go on.
    fn next_uneven_table(&mut self, after: usize) -> Option<usize> {
        if let Some(known) = &self.uneven_table
            && known.searched.contains(&after)
        {
            return known.at;
        }
        let mut start = after;
        let mut lines = self.base[after..].split('\n').peekable();
        let mut at = None;
        while let Some(line) = lines.next() {
            let Some(next) = lines.peek() else { break };
            if start > after && js::is_blank(line) {
                break;
            }
            if start > after && table_columns(next).is_some() && !opens_table(line, next) {
                at = Some(start);
                break;
            }
            start += line.len() + 1;
        }
        self.uneven_table = Some(UnevenTable {
            searched: after..start.max(after + 1),
            at,
        });
        at
    }

    // First position after `after` (a char boundary) that follows a line terminator and matches.
    fn find_after(&mut self, slot: usize, needle: Needle, after: usize) -> Option<usize> {
        if let Some((searched, found)) = self.cache[slot]
            && searched <= after
            && found.is_none_or(|f| f > after)
        {
            return found;
        }
        let mut scan = after;
        let mut found = None;
        while let Some(offset) = self.base[scan..].find(needle.probe()) {
            let probe_at = scan + offset;
            for back in needle.back_offsets() {
                let Some(at) = probe_at.checked_sub(*back) else {
                    continue;
                };
                if at <= after || !self.base.is_char_boundary(at) {
                    continue;
                }
                let before = self.base[..at].chars().next_back();
                if before.is_some_and(is_line_terminator) && needle.matches(&self.base[at..]) {
                    found = Some(found.map_or(at, |f: usize| f.min(at)));
                }
            }
            if found.is_some() {
                break;
            }
            scan = probe_at + 1;
            while !self.base.is_char_boundary(scan) {
                scan += 1;
            }
        }
        self.cache[slot] = Some((after, found));
        found
    }

    // Smallest index in `base[at..]` where an extension may start, as marked's `startBlock`.
    // `lone_surrogate` marks JS seeing half an astral character before `at`.
    pub(super) fn first(&mut self, at: usize, lone_surrogate: bool) -> Option<usize> {
        let tmp = &self.base[at..];
        let mut best: Option<usize> = None;
        let mut offer = |index: usize| best = Some(best.map_or(index, |b| b.min(index)));
        for (slot, needle) in NEEDLES.into_iter().enumerate() {
            if !lone_surrogate && needle.matches(tmp) {
                offer(0);
                continue;
            }
            if let Some(found) = self.find_after(slot, needle, at) {
                offer(found - at);
            }
        }
        if let Some(found) = self.next_uneven_table(at) {
            offer(found - at);
        }
        if !lone_surrogate && test(&TASK_START, tmp) {
            offer(0);
        }
        best
    }
}

// Escapes pipes inside code spans on a table row (upstream `escapeTableCellPipes`).
pub(super) fn escape_table_cell_pipes(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut result = String::with_capacity(line.len() + 4);
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            result.push(chars[i]);
            result.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] != '`' {
            result.push(chars[i]);
            i += 1;
            continue;
        }
        let mut run = 0;
        while i + run < chars.len() && chars[i + run] == '`' {
            run += 1;
        }
        let mut j = i + run;
        let mut found = false;
        while j < chars.len() {
            if chars[j] != '`' {
                j += 1;
                continue;
            }
            let mut close = 0;
            while j + close < chars.len() && chars[j + close] == '`' {
                close += 1;
            }
            if close == run {
                let span: String = chars[i + run..j].iter().collect();
                let fence: String = chars[i..i + run].iter().collect();
                result.push_str(&fence);
                let mut k = span.chars().peekable();
                while let Some(c) = k.next() {
                    if c == '\\' && k.peek() == Some(&'|') {
                        result.push_str("\\|");
                        k.next();
                    } else if c == '|' {
                        result.push_str("\\|");
                    } else {
                        result.push(c);
                    }
                }
                result.push_str(&fence);
                i = j + run;
                found = true;
                break;
            }
            j += close;
        }
        if !found {
            for c in &chars[i..i + run] {
                result.push(*c);
            }
            i += run;
        }
    }
    result
}

fn preprocess_table_pipes(src: &str) -> String {
    src.split('\n')
        .map(|line| {
            if !line.contains('|') || !line.contains('`') {
                line.to_string()
            } else {
                escape_table_cell_pipes(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_column_widths(values: &str) -> Vec<Option<f64>> {
    js::trim(values)
        .split(' ')
        .filter(|value| !value.is_empty())
        .map(|value| {
            if value == "-" {
                None
            } else {
                value.parse().ok()
            }
        })
        .collect()
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|byte| *byte == b' ').count()
}

// Leading whitespace in UTF-16 units, as `line.match(/^(\s*)/)[1].length`.
fn indent_units(line: &str) -> usize {
    let spaces = leading_spaces(line);
    if !line[spaces..].starts_with(js::is_ws) {
        return spaces;
    }
    js::utf16_len(&line[..line.len() - js::trim_start(line).len()])
}

// `/^[ \t]*/` turned into the columns left after removing `size`.
fn dedent_line(line: &str, size: usize) -> String {
    let rest = line.trim_start_matches([' ', '\t']);
    let mut columns: usize = 0;
    for c in line[..line.len() - rest.len()].chars() {
        columns += if c == '\t' { 4 - (columns % 4) } else { 1 };
    }
    format!("{}{}", " ".repeat(columns.saturating_sub(size)), rest)
}

// Lines of `src`, split as needed.
struct Lines<'a> {
    rest: Option<&'a str>,
    lines: Vec<&'a str>,
}

impl<'a> Lines<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            rest: Some(src),
            lines: Vec::new(),
        }
    }

    fn get(&mut self, index: usize) -> Option<&'a str> {
        while self.lines.len() <= index {
            let rest = self.rest?;
            match rest.find('\n') {
                Some(end) => {
                    self.lines.push(&rest[..end]);
                    self.rest = Some(&rest[end + 1..]);
                }
                None => {
                    self.lines.push(rest);
                    self.rest = None;
                }
            }
        }
        Some(self.lines[index])
    }
}

struct Indented {
    items: Vec<Token>,
    raw: String,
}

// Ordered list item: its marker, and its lines less the marker's width.
struct OrderedItem {
    number: i64,
    kind: Option<String>,
    content_lines: Vec<String>,
    raw: String,
}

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

pub(crate) fn to_roman(mut value: i64) -> String {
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
    if marker.is_empty() || marker.chars().all(|c| c.is_ascii_digit()) {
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

fn marker_to_start(marker: &str) -> i64 {
    if marker.chars().all(|c| c.is_ascii_digit()) {
        return marker.parse().unwrap_or(i64::MAX);
    }
    match detect_marker_type(marker) {
        Some("i" | "I") => from_roman(marker),
        Some(_) => {
            let bytes = marker.to_ascii_lowercase().into_bytes();
            let start = match bytes.as_slice() {
                [one] => i64::from(one - b'a') + 1,
                [first, second] => {
                    (i64::from(first - b'a') + 1) * 26 + i64::from(second - b'a') + 1
                }
                _ => 0,
            };
            if start > 0 { start } else { 1 }
        }
        None => 1,
    }
}

// `matchOrderedListItemLine`: (indent, marker, delimiter, content).
fn match_ordered_line(line: &str) -> Option<(String, String, String, String)> {
    let caps = captures(&ORDERED_ITEM, line)?;
    let marker = group(&caps, 2)?;
    if !marker.chars().all(|c| c.is_ascii_digit()) && detect_marker_type(marker).is_none() {
        return None;
    }
    Some((
        group(&caps, 1)?.to_string(),
        marker.to_string(),
        group(&caps, 3)?.to_string(),
        group(&caps, 4)?.to_string(),
    ))
}

// Whether `lines[0]` starts a block that ends an ordered item's paragraph.
fn starts_block(lines: &[String]) -> bool {
    let Some(line) = lines.first().map(|line| js::trim_start(line)) else {
        return false;
    };
    let next = lines.get(1);
    test(&BULLET_START, line)
        || match_ordered_line(line).is_some()
        || test(&HEADING_START, line)
        || (test(&THEMATIC_BREAK, line) && !line.starts_with('-'))
        || line.starts_with('>')
        || line.starts_with("```")
        || line.starts_with("~~~")
        || line.starts_with("$$")
        || test(&EMBED, line)
        || starts_table(line, next)
        || next.is_some_and(|next| {
            starts_toggle(line, js::trim_start(next))
                || (line.starts_with("<!--") && test(&WIDTHS_LINE, &format!("{line}\n")))
        })
}

fn starts_table(line: &str, next: Option<&String>) -> bool {
    line.contains('|') && next.is_some_and(|next| opens_table(line, next))
}

fn starts_toggle(line: &str, next: &str) -> bool {
    line.starts_with("<details>") && test(&DETAILS_OPEN, &format!("{line}\n{next}"))
}

// A code fence or heading on an item's marker line, which starts the item with that block.
fn opens_item_with_block(content: &str) -> bool {
    test(&FENCE_LINE, content) || test(&HEADING_LINE, content)
}

fn interrupts_lazy_continuation(line: &str) -> bool {
    test(&HEADING_START, line)
        || test(&BULLET_START, line)
        || line.starts_with("```")
        || line.starts_with("~~~")
        || line.starts_with("$$")
        || test(&THEMATIC_BREAK, line)
}

// The items of the ordered list `lines` start with, and how many lines they take. A marker
// line indented past its item's own marker is that item's content. Another delimiter after a
// blank line starts another list, which is how the writer keeps two lists apart.
fn collect_ordered_items(lines: &[&str]) -> (Vec<OrderedItem>, usize) {
    let mut items = Vec::new();
    let mut list_delimiter = None;
    let mut current = 0;
    while current < lines.len() {
        let line = lines[current];
        let Some((indent, marker, delimiter, content)) = match_ordered_line(line) else {
            break;
        };
        let after_blank = current > 0 && js::is_blank(lines[current - 1]);
        if *list_delimiter.get_or_insert_with(|| delimiter.clone()) != delimiter && after_blank {
            break;
        }
        let indent_level = js::utf16_len(&indent);
        let opens_with_block = opens_item_with_block(&content);
        let content_indent = if opens_with_block {
            js::utf16_len(line) - js::utf16_len(&content)
        } else {
            // Marker, delimiter and one space.
            indent_level + js::utf16_len(&marker) + 2
        };
        let is_number = marker.chars().all(|c| c.is_ascii_digit());
        let kind = if is_number {
            None
        } else {
            detect_marker_type(&marker).map(str::to_string)
        };
        let mut content_lines = vec![content];
        let mut next = current + 1;
        let mut saw_blank = false;
        while let Some(&next_line) = lines.get(next) {
            if js::is_blank(next_line) {
                content_lines.push(String::new());
                saw_blank = true;
            } else {
                let leading = indent_units(next_line);
                if leading <= indent_level && match_ordered_line(next_line).is_some() {
                    break;
                }
                if leading == 0
                    && (saw_blank
                        || opens_with_block
                        || interrupts_lazy_continuation(next_line)
                        || lines
                            .get(next + 1)
                            .is_some_and(|after| starts_toggle(next_line, after)))
                {
                    break;
                }
                content_lines.push(strip_indent(next_line, content_indent).to_string());
            }
            next += 1;
        }
        items.push(OrderedItem {
            number: marker_to_start(&marker),
            kind,
            content_lines,
            raw: lines[current..next].join("\n"),
        });
        current = next;
    }
    (items, current)
}

// `line` without its first `size` units of leading whitespace, or all it has.
fn strip_indent(line: &str, size: usize) -> &str {
    if leading_spaces(line) >= size {
        return &line[size..];
    }
    &line[js::byte_at_utf16(line, indent_units(line).min(size))..]
}

// The next match of a search at or after a position in one inline source.
// Positions only grow while a line is lexed, so a remembered match at or past the
// position, or a remembered miss, still holds and each line is scanned about once.
#[derive(Default)]
pub(super) struct NextMatch {
    from: usize,
    found: Option<Option<usize>>,
}

impl NextMatch {
    fn next_by(
        &mut self,
        src: &str,
        from: usize,
        search: impl Fn(&str, usize) -> Option<usize>,
    ) -> Option<usize> {
        if let Some(found) = self.found
            && self.from <= from
            && found.is_none_or(|index| index >= from)
        {
            return found;
        }
        let found = search(src, from);
        self.from = from;
        self.found = Some(found);
        found
    }

    fn next(&mut self, src: &str, from: usize, chars: &[char]) -> Option<usize> {
        self.next_by(src, from, |src, from| {
            src.get(from..)?.find(chars).map(|index| from + index)
        })
    }
}

// Remembered searches over one `inline_tokens` source, so long lines stay linear.
pub(super) struct Ahead<'s> {
    src: &'s str,
    extension_starts: [NextMatch; 4],
    target_stop: NextMatch,
    alias_stop: NextMatch,
}

impl<'s> Ahead<'s> {
    pub(super) fn new(src: &'s str) -> Self {
        Self {
            src,
            extension_starts: Default::default(),
            target_stop: NextMatch::default(),
            alias_stop: NextMatch::default(),
        }
    }

    // Byte offset of `rest`, a suffix of the source.
    pub(super) fn offset_of(&self, rest: &str) -> usize {
        self.src.len() - rest.len()
    }
}

impl Lexer {
    pub(super) fn block_extension(&mut self, src: &str) -> Option<Token> {
        Self::file_embed(src)
            .or_else(|| self.details(src))
            .or_else(|| self.callout(src))
            .or_else(|| Self::block_math(src))
            .or_else(|| self.attempt(|lexer| lexer.canonical_table(src)))
            .or_else(|| self.task_list(src))
            .or_else(|| self.ordered_list(src))
    }

    pub(super) fn inline_extension(&mut self, src: &str, ahead: &mut Ahead) -> Option<Token> {
        if let Some(caps) = captures(&REVIEW_MARK, src) {
            let mut token = Token::new(Kind::ReviewHighlight, group(&caps, 0)?);
            token.comment_id = group(&caps, 1)?.to_string();
            token.tokens = shared(self.inline_tokens(group(&caps, 2).unwrap_or("")));
            return Some(token);
        }
        if let Some(token) = Self::wikilink(src, ahead) {
            return Some(token);
        }
        if let Some(caps) = captures(&INLINE_MATH, src) {
            let mut token = Token::new(Kind::InlineMath, group(&caps, 0)?);
            token.latex = group(&caps, 1)?.to_string();
            return Some(token);
        }
        self.underline(src)
    }

    // `^\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]`, finding each stop through `ahead`.
    // The target and alias always run to their first stop, so no backtracking is needed.
    pub(super) fn wikilink(src: &str, ahead: &mut Ahead) -> Option<Token> {
        if !src.starts_with("[[") {
            return None;
        }
        let base = ahead.offset_of(src);
        let target_end = ahead
            .target_stop
            .next(ahead.src, base + 2, &[']', '|', '\n'])?
            - base;
        if target_end == 2 {
            return None;
        }
        let mut close = target_end;
        let mut alias = None;
        if src[target_end..].starts_with('|') {
            close = ahead
                .alias_stop
                .next(ahead.src, base + target_end + 1, &[']', '\n'])?
                - base;
            if close == target_end + 1 {
                return None;
            }
            alias = Some(js::trim(&src[target_end + 1..close]).to_string());
        }
        if !src[close..].starts_with("]]") {
            return None;
        }
        let mut token = Token::new(Kind::Wikilink, &src[..close + 2]);
        token.target = js::trim(&src[2..target_end]).to_string();
        token.alias = alias;
        Some(token)
    }

    // Smallest index in `src` at or after `from` where an inline extension may start, as
    // marked's `startInline`. Each needle is remembered on its own, so a near one does
    // not force rescans for the far ones.
    pub(super) fn inline_start(ahead: &mut Ahead, from: usize) -> Option<usize> {
        let src = ahead.src;
        let [mark, wikilink, math, underline] = &mut ahead.extension_starts;
        let after = |from: usize, index: Option<usize>| index.map(|index| from + index);
        let underline_at = |tmp: &str| {
            tmp.as_bytes()
                .windows(3)
                .position(|w| w.eq_ignore_ascii_case(b"<u>"))
        };
        [
            mark.next_by(src, from, |s, at| after(at, s[at..].find("<mark data-c="))),
            wikilink.next_by(src, from, |s, at| after(at, s[at..].find("[["))),
            math.next_by(src, from, |s, at| after(at, s[at..].find('$'))),
            underline.next_by(src, from, |s, at| after(at, underline_at(&s[at..]))),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn underline(&mut self, src: &str) -> Option<Token> {
        if !src
            .get(..3)
            .is_some_and(|open| open.eq_ignore_ascii_case("<u>"))
        {
            return None;
        }
        let mut pos = 3;
        while pos < src.len() {
            let rest = &src[pos..];
            let next = rest.find(['\\', '`', '<']).map(|i| pos + i)?;
            let tail = &src[next..];
            if let Some(after) = tail.strip_prefix('\\') {
                let escaped = after.chars().next().map_or(0, char::len_utf8);
                if escaped == 0 {
                    pos = next + 1;
                    continue;
                }
                pos = next + 1 + escaped;
            } else if tail.starts_with('`') {
                let run = tail.len() - tail.trim_start_matches('`').len();
                pos = next + run;
                if let Some(caps) = captures(&UNDERLINE_CODE, tail) {
                    pos = next + group(&caps, 0)?.len();
                }
            } else if tail
                .get(..4)
                .is_some_and(|close| close.eq_ignore_ascii_case("</u>"))
            {
                let text = &src[3..next];
                if text.is_empty() {
                    return None;
                }
                let mut token = Token::new(Kind::Underline, &src[..next + 4]);
                token.text = text.to_string();
                token.tokens = shared(self.inline_tokens(text));
                return Some(token);
            } else {
                pos = next + 1;
            }
        }
        None
    }

    fn file_embed(src: &str) -> Option<Token> {
        let caps = captures(&EMBED, src)?;
        let mut token = Token::new(Kind::FileEmbed, group(&caps, 0)?);
        token.src = js::trim(group(&caps, 1)?).to_string();
        token.name = group(&caps, 2).map(|name| js::trim(name).to_string());
        Some(token)
    }

    fn details(&mut self, src: &str) -> Option<Token> {
        let open = captures(&DETAILS_OPEN, src)?;
        let open_raw = group(&open, 0)?;
        let after = &src[open_raw.len()..];
        let lines: Vec<&str> = after.split('\n').collect();
        let mut depth = 1;
        let mut open_fence: Option<(char, usize)> = None;
        let mut close = None;
        for (index, line) in lines.iter().enumerate() {
            match (open_fence, fence_run(line)) {
                (None, Some(run)) => open_fence = Some(run),
                (Some((mark, length)), Some((run_mark, run_length)))
                    if run_mark == mark
                        && run_length >= length
                        && line[run_length..].trim_end_matches([' ', '\t']).is_empty() =>
                {
                    open_fence = None;
                    continue;
                }
                _ => {}
            }
            if open_fence.is_some() {
                continue;
            }
            let trimmed = line.trim_end_matches([' ', '\t']);
            if trimmed == "<details>" {
                depth += 1;
            }
            if trimmed == "</details>" {
                depth -= 1;
            }
            if depth == 0 {
                close = Some(index);
                break;
            }
        }
        let index = close?;
        let body = lines[..index].join("\n");
        let close_end = lines[..=index].join("\n").len();
        let length = close_end + usize::from(index < lines.len() - 1);
        let mut token = Token::new(Kind::Details, &src[..open_raw.len() + length]);
        token.summary = self.queue_inline(group(&open, 1).unwrap_or(""));
        token.tokens = shared(self.container_tokens(&body));
        Some(token)
    }

    // A container body lexed as blocks, bare text read as paragraphs (`blockTokens.js`).
    fn container_tokens(&mut self, body: &str) -> Vec<Token> {
        let mut tokens = self.helper_block_tokens(body);
        for token in &mut tokens {
            if token.kind == Kind::Text {
                token.kind = Kind::Paragraph;
            }
        }
        tokens
    }

    fn callout(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&CALLOUT, src)?;
        let body = group(&caps, 3)
            .unwrap_or("")
            .split('\n')
            .map(|line| {
                let rest = line.strip_prefix('>').unwrap_or(line);
                if line.starts_with('>') {
                    rest.strip_prefix(' ').unwrap_or(rest)
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut token = Token::new(Kind::Callout, group(&caps, 0)?);
        token.callout_kind = group(&caps, 1)?.to_uppercase();
        token.text = js::trim(group(&caps, 2).unwrap_or("")).to_string();
        token.tokens = shared(self.container_tokens(&body));
        Some(token)
    }

    fn block_math(src: &str) -> Option<Token> {
        let caps = captures(&BLOCK_MATH, src)?;
        let mut token = Token::new(Kind::BlockMath, group(&caps, 0)?);
        token.latex = js::trim(group(&caps, 1)?).to_string();
        Some(token)
    }

    // `read`, dropping the text it queued when it finds nothing: a paragraph that goes on takes
    // the last one queued for its own.
    fn attempt(&mut self, read: impl FnOnce(&mut Self) -> Option<Token>) -> Option<Token> {
        let queued = self.queue.len();
        let token = read(self);
        if token.is_none() {
            self.queue.truncate(queued);
        }
        token
    }

    fn canonical_table(&mut self, src: &str) -> Option<Token> {
        let Some(line) = captures(&WIDTHS_LINE, src) else {
            return self.upstream_table(src);
        };
        let line_raw = group(&line, 0)?;
        let rest = &src[line_raw.len()..];
        let body = match rest.find("\n\n") {
            Some(end) => &rest[..end + 1],
            None => rest,
        };
        let mut table = self.helper_block_tokens(body).into_iter().next()?;
        if table.kind != Kind::Table || !rest.starts_with(&table.raw) {
            return None;
        }
        table.raw = format!("{line_raw}{}", table.raw);
        table.widths = Some(parse_column_widths(group(&line, 1)?));
        Some(table)
    }

    fn upstream_table(&mut self, src: &str) -> Option<Token> {
        if !starts_with_table(src) {
            return None;
        }
        let candidate = &src[..src.find("\n\n").unwrap_or(src.len())];
        let preprocessed = preprocess_table_pipes(candidate);
        if preprocessed == candidate {
            return None;
        }
        let mut table = self.helper_block_tokens(&preprocessed).into_iter().next()?;
        if table.kind != Kind::Table || table.raw.is_empty() {
            return None;
        }
        let line_count = table.raw.split('\n').count();
        table.raw = src
            .split('\n')
            .take(line_count)
            .collect::<Vec<_>>()
            .join("\n");
        Some(table)
    }

    fn task_list(&mut self, src: &str) -> Option<Token> {
        let result = self.parse_indented_blocks(src)?;
        let mut token = Token::new(Kind::TaskList, result.raw);
        token.items = result.items;
        Some(token)
    }

    fn parse_task_list_content(&mut self, content: &str) -> Vec<Token> {
        self.depth += 1;
        let tokens = self.nested_task_tokens(content);
        self.depth -= 1;
        tokens
    }

    fn nested_task_tokens(&mut self, content: &str) -> Vec<Token> {
        let nested = if self.too_deep() {
            None
        } else {
            self.parse_indented_blocks(content)
        };
        let Some(nested) = nested else {
            return self.item_tokens(content);
        };
        let remainder = advance(content, nested.raw.len());
        let mut token = Token::new(Kind::TaskList, nested.raw.clone());
        token.items = nested.items;
        let mut out = vec![token];
        if !js::is_blank(remainder) {
            out.extend(self.item_tokens(remainder));
        }
        out
    }

    // Core `parseIndentedBlocks` with the task list's item pattern.
    fn parse_indented_blocks(&mut self, src: &str) -> Option<Indented> {
        let mut lines = Lines::new(src);
        let mut items = Vec::new();
        let mut total_raw = String::new();
        let mut i = 0;
        while let Some(current) = lines.get(i) {
            let Some(caps) = captures(&TASK_ITEM, current) else {
                if !items.is_empty() {
                    break;
                }
                if js::is_blank(current) {
                    i += 1;
                    total_raw.push_str(current);
                    total_raw.push('\n');
                    continue;
                }
                return None;
            };
            let indent_level = js::utf16_len(group(&caps, 1).unwrap_or(""));
            let checked = group(&caps, 3).is_some_and(|c| c.eq_ignore_ascii_case("x"));
            let mut main_content = group(&caps, 4).unwrap_or("").to_string();
            total_raw.push_str(current);
            total_raw.push('\n');
            let mut nested_lines: Vec<&str> = Vec::new();
            i += 1;
            // A code fence on the marker line opens a block under an empty first line.
            let fence = test(&FENCE_LINE, &main_content).then(|| std::mem::take(&mut main_content));

            while let Some(next) = lines.get(i) {
                if js::is_blank(next) {
                    let mut look = i + 1;
                    let mut next_non_empty = None;
                    while let Some(candidate) = lines.get(look) {
                        if !js::is_blank(candidate) {
                            next_non_empty = Some(candidate);
                            break;
                        }
                        look += 1;
                    }
                    let Some(candidate) = next_non_empty else {
                        break;
                    };
                    if indent_units(candidate) > indent_level {
                        nested_lines.push(next);
                        total_raw.push_str(next);
                        total_raw.push('\n');
                        i += 1;
                        continue;
                    }
                    break;
                }
                if indent_units(next) > indent_level {
                    nested_lines.push(next);
                    total_raw.push_str(next);
                    total_raw.push('\n');
                    i += 1;
                } else {
                    break;
                }
            }

            let mut nested_tokens = None;
            if fence.is_some() || !nested_lines.is_empty() {
                let mut dedented: Vec<String> = nested_lines
                    .iter()
                    .map(|line| dedent_line(line, indent_level + 2))
                    .collect();
                if let Some(fence) = fence {
                    align_fenced_lines(&fence, &mut dedented);
                    dedented.insert(0, fence);
                }
                let (main, nested) = self.parse_continuation(&main_content, &dedented);
                main_content = main;
                if !js::is_blank(&nested) {
                    nested_tokens = Some(self.parse_task_list_content(&nested));
                }
            }

            let mut token = Token::new(Kind::TaskItem, "");
            token.checked = Some(checked);
            token.tokens = self.queue_inline(&main_content);
            token.text = main_content;
            token.nested_tokens = nested_tokens;
            items.push(token);
        }
        if items.is_empty() {
            return None;
        }
        let raw = total_raw[..js::byte_at_utf16(&total_raw, js::utf16_len(src))].to_string();
        Some(Indented { items, raw })
    }

    // Leading nested lines that continue the item's paragraph join its main text.
    fn parse_continuation(&mut self, main: &str, lines: &[String]) -> (String, String) {
        let mut count = 0;
        for (index, line) in lines.iter().enumerate() {
            // The probe below knows no line above, so it takes any delimiter row for a table's.
            let above = index.checked_sub(1).map_or(main, |above| &lines[above]);
            let in_uneven_table = !line.trim_start().starts_with("- ")
                && table_columns(line).is_some()
                && !opens_table(above, line);
            if js::is_blank(line)
                || starts_table(line, lines.get(index + 1))
                || !(in_uneven_table || self.is_paragraph_continuation(line))
            {
                break;
            }
            count += 1;
        }
        let mut joined = vec![main.to_string()];
        joined.extend(
            lines[..count]
                .iter()
                .map(|line| js::trim_start(line).to_string()),
        );
        (joined.join("\n"), lines[count..].join("\n"))
    }

    fn is_paragraph_continuation(&self, line: &str) -> bool {
        let source = format!("text\n{line}\n");
        let mut probe = Lexer::with_extensions(false);
        let mut tokens = Vec::new();
        probe.block_tokens(&source, &mut tokens, false);
        if !tokens
            .first()
            .is_some_and(|t| t.kind == Kind::Paragraph && t.raw == source)
        {
            return false;
        }
        if BlockStarts::new(line).first(0, false).is_some() {
            return false;
        }
        let mut extension_lexer = Lexer::new();
        extension_lexer.top = self.top;
        extension_lexer
            .block_extension(&format!("{line}\n"))
            .is_none()
    }

    fn ordered_list(&mut self, src: &str) -> Option<Token> {
        let first = src.split('\n').next().unwrap_or("");
        match_ordered_line(first)?;
        let mut window = 64;
        let (items, consumed, lines) = loop {
            let lines: Vec<&str> = src.splitn(window + 1, '\n').take(window).collect();
            let (items, consumed) = collect_ordered_items(&lines);
            if consumed == lines.len() && lines.len() == window {
                window *= 2;
                continue;
            }
            break (items, consumed, lines);
        };
        let first_item = items.first()?;
        let mut token = Token::new(Kind::List, lines[..consumed].join("\n"));
        token.ordered = true;
        token.start = Some(first_item.number.max(1));
        token.type_marker = first_item.kind.clone();
        token.items = items.iter().map(|item| self.ordered_item(item)).collect();
        Some(token)
    }

    fn ordered_item(&mut self, item: &OrderedItem) -> Token {
        let (paragraph_lines, block_lines) = split_item_content(&item.content_lines);
        let paragraph_lines: Vec<&str> = paragraph_lines
            .iter()
            .map(|line| js::trim_start(line))
            .collect();
        let main_text = js::trim(&paragraph_lines.join("\n")).to_string();
        let mut tokens = Vec::new();
        if !main_text.is_empty() {
            let mut paragraph = Token::new(Kind::Paragraph, main_text.clone());
            paragraph.tokens = self.queue_inline(&main_text);
            tokens.push(paragraph);
        }
        let blocks = item_blocks(block_lines);
        if !blocks.is_empty() {
            tokens.extend(self.item_tokens(&blocks));
        }
        let mut token = Token::new(Kind::ListItem, item.raw.clone());
        token.tokens = shared(tokens);
        token
    }

    // A list item's blocks. Off the top level, a list of any number ends a paragraph.
    fn item_tokens(&mut self, body: &str) -> Vec<Token> {
        let was_top = self.top;
        self.top = false;
        // Past the nesting cap items stay text, whose indent would drift on each save.
        let tokens = if self.depth >= MAX_NESTING {
            let lines: Vec<&str> = body.split('\n').map(js::trim_start).collect();
            self.container_tokens(&lines.join("\n"))
        } else {
            self.container_tokens(body)
        };
        self.top = was_top;
        tokens
    }
}

// An ordered item's first paragraph, and the lines of the blocks after it.
fn split_item_content(lines: &[String]) -> (&[String], &[String]) {
    let opens_with_block = lines
        .first()
        .is_some_and(|line| opens_item_with_block(line));
    let end = if opens_with_block {
        0
    } else {
        (0..lines.len())
            .find(|&at| js::is_blank(&lines[at]) || (at > 0 && starts_block(&lines[at..])))
            .unwrap_or(lines.len())
    };
    lines.split_at(end)
}

// `lines` as Markdown, trimmed. A first block set in further moves back with all its lines.
fn item_blocks(lines: &[String]) -> String {
    let first = lines.iter().position(|line| !js::is_blank(line));
    let lines = &lines[first.unwrap_or(lines.len())..];
    let shift = if starts_block(lines) {
        indent_units(&lines[0])
    } else {
        0
    };
    let shifted: Vec<&str> = lines.iter().map(|line| strip_indent(line, shift)).collect();
    let shifted = shifted.join("\n");
    let blocks = js::trim(&shifted);
    // An empty last item (`a. `) is text without its space.
    let last_line = format!("{} ", blocks.rsplit('\n').next().unwrap_or(blocks));
    let spaced = js::trim_start(&shifted)[blocks.len()..].starts_with([' ', '\t']);
    if spaced && match_ordered_line(&last_line).is_some_and(|(.., content)| content.is_empty()) {
        return format!("{blocks} ");
    }
    blocks.to_string()
}

// Moves the lines after `fence` back by its closing line's indent: code on a task's marker
// line is often set in under the text, not under the bullet.
fn align_fenced_lines(fence: &str, lines: &mut [String]) {
    let Some((mark, length)) = fence_run(fence) else {
        return;
    };
    let close = lines.iter().position(|line| {
        let line = js::trim(line);
        fence_run(line).is_some_and(|(m, run)| m == mark && run >= length && run == line.len())
    });
    let Some(close) = close else {
        return;
    };
    let shift = indent_units(&lines[close]);
    for line in lines {
        *line = strip_indent(line, shift).to_string();
    }
}

// The backtick or tilde run of three or more opening `line`, as `(mark, length)`.
fn fence_run(line: &str) -> Option<(char, usize)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.len() - line.trim_start_matches(mark).len();
    (length >= 3).then_some((mark, length))
}

#[cfg(test)]
mod tests {
    use super::super::block::split_cells;
    use super::*;

    #[test]
    fn escapes_pipes_inside_code_spans_only() {
        assert_eq!(preprocess_table_pipes("| `a|b` | c |"), "| `a\\|b` | c |");
        assert_eq!(split_cells("| `a\\|b` | c |", None), vec!["`a|b`", "c"]);
    }

    #[test]
    fn reads_roman_and_alpha_markers() {
        assert_eq!(detect_marker_type("iv"), Some("i"));
        assert_eq!(detect_marker_type("Mr"), None);
        assert_eq!(marker_to_start("c"), 100);
        assert_eq!(marker_to_start("b"), 2);
        assert!(match_ordered_line("I. Introduction").is_some());
    }
}
