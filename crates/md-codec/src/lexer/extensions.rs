// The tokenizer extensions the JS codec registers with marked, in the order
// marked tries them (last registered first):
// - block: fileEmbed, details, callout, blockMath, table, taskList, orderedList;
// - inline: reviewHighlight, wikilink, inlineMath, underline.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::ahead::{Ahead, CodeRuns, NextMatch};
use super::block::{advance, first_line, is_quote_line, opens_table, table_columns};
use super::markers::{ListMarkers, marker_line, starts_item};
use super::rules::{BLOCKQUOTE, LHEADING_STOP, LIST, TABLE};
use super::table_header::HeaderCells;
use super::{Kind, Lexer, MAX_NESTING, Token, shared};
use crate::escape::INLINE_MATH;
use crate::js::{self, DOT, WS, captures, group, re, test};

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
        r"^([{WS}]*)([-+*])[{WS}]+\[([ xX])\][{WS}]+([^\n]*)$"
    ))
});
pub(crate) static TASK_START: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^[{WS}]*[-+*][{WS}]+\[([ xX])\][{WS}]+")));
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
    // Up to here, no line is part of a setext heading.
    no_lheading: usize,
    // Up to here, no column widths line is above a table.
    no_widths_table: usize,
    header: Option<HeaderLine<'a>>,
    // Where the run of quotes last read ends.
    quotes_end: usize,
    // The source with the unquoted lines after it, and where a run of quotes in both ends.
    with_lazy: Option<(String, usize)>,
    text_start: NextMatch,
    // Where text last began, and whether it began as a task.
    task_start: Option<(usize, bool)>,
    line_end: NextMatch,
    blank_line: NextMatch,
    code_pipes: NextMatch,
    // The searches a file embed shares with an inline wikilink.
    wikilinks: Box<Ahead<'a>>,
    // Where the space after a wikilink ends.
    after_link: NextMatch,
}

// How much of `src` the run of quotes it starts with takes, without its last line ends.
fn quotes_len(src: &str) -> Option<usize> {
    let caps = captures(&BLOCKQUOTE, src)?;
    Some(js::rtrim_char(group(&caps, 0)?, '\n').len())
}

// Where the last quoted line of a run of quotes starts.
fn last_quote_line(src: &str) -> usize {
    let mut end = src.len();
    loop {
        let start = src[..end].rfind('\n').map_or(0, |at| at + 1);
        if start == 0 || is_quote_line(&src[start..]) {
            return start;
        }
        end = start - 1;
    }
}

// A line, with its cells when a delimiter row of `columns` follows it.
struct HeaderLine<'a> {
    range: Range<usize>,
    cells: Option<HeaderCells<'a>>,
    columns: usize,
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
            no_lheading: 0,
            no_widths_table: 0,
            header: None,
            quotes_end: 0,
            with_lazy: None,
            text_start: NextMatch::default(),
            task_start: None,
            line_end: NextMatch::default(),
            blank_line: NextMatch::default(),
            code_pipes: NextMatch::default(),
            wikilinks: Ahead::boxed(base),
            after_link: NextMatch::default(),
        }
    }

    // Byte offset of `src`, a suffix of the source.
    fn offset_of(&self, src: &str) -> usize {
        self.base.len() - src.len()
    }

    // The run of quotes `src` starts with, and goes on to in `lazy`. It is read once: every
    // quote in it starts at a line the rule starts over at, so reaches the same end.
    pub(super) fn quote(&mut self, src: &str, lazy: &str) -> Option<&str> {
        let at = self.offset_of(src);
        if !is_quote_line(first_line(src)) {
            return None;
        }
        if at >= self.quotes_end {
            self.quotes_end = at + quotes_len(src)?;
        }
        if lazy.is_empty() || self.quotes_end < self.base.len() {
            return Some(&self.base[at..self.quotes_end]);
        }
        let (both, end) = self.with_lazy.get_or_insert_with(|| {
            let last = last_quote_line(src);
            // From its first quoted line on, `lazy` is all in the run it was cut from.
            let unquoted = lazy
                .split_inclusive('\n')
                .take_while(|line| !is_quote_line(line))
                .map(str::len)
                .sum();
            let read = format!("{}\n{}", &src[last..], &lazy[..unquoted]);
            let end = match quotes_len(&read) {
                Some(length) if length < js::rtrim_char(&read, '\n').len() => at + last + length,
                _ => self.base.len() + 1 + lazy.len(),
            };
            (format!("{}\n{lazy}", self.base), end)
        });
        Some(&both[at..*end])
    }

    // Whether `src` starts with a table.
    pub(super) fn opens_table(&mut self, src: &str) -> bool {
        let at = self.offset_of(src);
        let known = self.header.take();
        let header = known
            .filter(|header| header.range.contains(&at))
            .unwrap_or_else(|| self.header_line(at));
        let header = self.header.insert(header);
        header
            .cells
            .as_ref()
            .is_some_and(|cells| cells.has(at - header.range.start, header.columns))
    }

    fn header_line(&self, start: usize) -> HeaderLine<'a> {
        let mut lines = self.base[start..].split('\n');
        let line = lines.next().unwrap_or_default();
        let columns = lines.next().and_then(table_columns);
        HeaderLine {
            range: start..start + line.len() + 1,
            cells: columns.map(|_| HeaderCells::new(line)),
            columns: columns.unwrap_or_default(),
        }
    }

    // What `read` makes of `src` as a setext heading. When that is none, no later
    // line of the text it went over starts one either.
    pub(super) fn try_lheading(
        &mut self,
        src: &str,
        read: impl FnOnce() -> Option<Token>,
    ) -> Option<Token> {
        let at = self.offset_of(src);
        // Such a heading's lines end in `\n`, not in another line terminator.
        let line_end = self.line_end.next_by(self.base, at, |base, at| {
            base[at..].find(is_line_terminator).map(|end| at + end)
        })?;
        if at < self.no_lheading || !self.base[line_end..].starts_with('\n') {
            return None;
        }
        let token = read();
        if token.is_none() {
            // A first line of other whitespace is read over too.
            let mut line = if js::is_blank(&self.base[at..line_end]) {
                line_end + 1
            } else {
                at
            };
            while line < self.base.len() && !test(&LHEADING_STOP, &self.base[line..]) {
                let length = self.base[line..].find('\n');
                line = length.map_or(self.base.len(), |length| line + length + 1);
            }
            self.no_lheading = line;
        }
        token
    }

    // Whether the first line of `src` that is not blank is a task item's.
    fn starts_task(&mut self, src: &str) -> bool {
        let at = self.offset_of(src);
        let text = self.text_start.end_of(self.base, at, js::is_ws);
        if !self.base[text..].starts_with(['-', '+', '*']) {
            return false;
        }
        let line = self.base[at..text]
            .rfind('\n')
            .map_or(at, |end| at + end + 1);
        test(&TASK_ITEM, first_line(&self.base[line..]))
    }

    // Whether escaping the pipes in code spans changes `src` before its next blank line.
    fn has_code_pipes(&mut self, src: &str) -> bool {
        let at = self.offset_of(src);
        let changes = |line: &str| {
            line.contains('|') && line.contains('`') && escape_table_cell_pipes(line) != line
        };
        let after = |at: usize, index: Option<usize>| index.map(|index| at + index);
        let blank = self
            .blank_line
            .next_by(self.base, at, |base, at| after(at, base[at..].find("\n\n")));
        let changed = self.code_pipes.next_by(self.base, at, |base, at| {
            let mut start = at;
            base[at..].split('\n').skip(1).find_map(|line| {
                start += base[start..].find('\n')? + 1;
                changes(line).then_some(start)
            })
        });
        let end = blank.unwrap_or(self.base.len());
        changes(first_line(src)) || changed.is_some_and(|changed| changed < end)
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
            let Some(next) = lines.peek() else {
                start = self.base.len();
                break;
            };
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
        if !lone_surrogate && self.opens_task(at) {
            offer(0);
        }
        best
    }

    // Whether `TASK_START` matches at `at`, read once for all the space before a marker.
    fn opens_task(&mut self, at: usize) -> bool {
        let text = self.text_start.end_of(self.base, at, js::is_ws);
        match self.task_start {
            Some((known, opens)) if known == text => opens,
            _ => {
                let opens = test(&TASK_START, &self.base[text..]);
                self.task_start = Some((text, opens));
                opens
            }
        }
    }
}

// Escapes pipes inside code spans on a table row (upstream `escapeTableCellPipes`).
pub(super) fn escape_table_cell_pipes(line: &str) -> String {
    let code_runs = CodeRuns::new(line);
    let mut result = String::with_capacity(line.len() + 4);
    let mut rest = line;
    while let Some(index) = rest.find(['\\', '`']) {
        let at = line.len() - rest.len() + index;
        result.push_str(&rest[..index]);
        rest = &rest[index..];
        let end = if rest.starts_with('\\') {
            // With what it escapes.
            rest.char_indices()
                .nth(2)
                .map_or(rest.len(), |(end, _)| end)
        } else if let Some(content) = code_runs.content(line, at) {
            let fence = &line[at..content.start];
            let content = &line[content];
            // `\|` stays one escape.
            let escaped = content.replace("\\|", "|").replace('|', "\\|");
            result.push_str(&format!("{fence}{escaped}{fence}"));
            rest = &rest[content.len() + 2 * fence.len()..];
            continue;
        } else {
            rest.len() - rest.trim_start_matches('`').len()
        };
        result.push_str(&rest[..end]);
        rest = &rest[end..];
    }
    result.push_str(rest);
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
pub(super) fn indent_units(line: &str) -> usize {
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
    content_lines: Vec<String>,
    raw: String,
}

// Whether `lines[0]` starts a block that ends an ordered item's paragraph.
fn starts_block(lines: &[String]) -> bool {
    starts_item(lines) == Some(true) || starts_other_block(lines)
}

// `starts_block` for any block but an ordered list.
pub(super) fn starts_other_block<S: AsRef<str>>(lines: &[S]) -> bool {
    let Some(line) = lines.first().map(|line| js::trim_start(line.as_ref())) else {
        return false;
    };
    let next = lines.get(1).map(AsRef::as_ref);
    test(&BULLET_START, line)
        || test(&HEADING_START, line)
        || (test(&THEMATIC_BREAK, line) && !line.starts_with('-'))
        || line.starts_with('>')
        || line.starts_with("```")
        || line.starts_with("~~~")
        || line.starts_with("$$")
        || line.starts_with("![[") && Lexer::file_embed(line, &mut BlockStarts::new(line)).is_some()
        || starts_table(line, next)
        || next.is_some_and(|next| {
            starts_toggle(line, js::trim_start(next))
                || (line.starts_with("<!--") && test(&WIDTHS_LINE, &format!("{line}\n")))
        })
}

// Whether `src` starts with a block past the nesting cap opens none of.
pub(super) fn starts_container(src: &str, starts: &mut BlockStarts) -> bool {
    let lines: Vec<&str> = src.splitn(65, '\n').take(64).collect();
    let blocks = [
        &BLOCKQUOTE,
        &LIST,
        &TASK_START,
        &DETAILS_OPEN,
        &BLOCK_MATH,
        &WIDTHS_LINE,
    ];
    starts_item(&lines) != Some(false)
        || Lexer::file_embed(src, starts).is_some()
        || blocks.iter().any(|block| test(block, src))
}

fn starts_table(line: &str, next: Option<&str>) -> bool {
    line.contains('|') && next.is_some_and(|next| opens_table(line, next))
}

pub(super) fn starts_toggle(line: &str, next: &str) -> bool {
    line.starts_with("<details>") && test(&DETAILS_OPEN, &format!("{line}\n{next}"))
}

// A code fence or heading on an item's marker line, which starts the item with that block.
fn opens_item_with_block(content: &str) -> bool {
    test(&FENCE_LINE, content) || test(&HEADING_LINE, content)
}

pub(super) fn interrupts_lazy_continuation(line: &str) -> bool {
    test(&HEADING_START, line)
        || test(&BULLET_START, line)
        || line.starts_with("```")
        || line.starts_with("~~~")
        || line.starts_with("$$")
        || test(&THEMATIC_BREAK, line)
}

// The ordered list `lines` start with, how many lines it takes, and whether the lines ran
// out before it was clear how one of them reads.
struct OrderedLines {
    markers: ListMarkers,
    items: Vec<OrderedItem>,
    consumed: usize,
    ran_out: bool,
}

// - A marker line indented past its item's own marker is that item's content.
// - A lettered list goes on with its next letter only.
// - Another delimiter after a blank line starts another list, which is how the writer keeps
//   two lists apart.
fn collect_ordered_items(lines: &[&str]) -> Option<OrderedLines> {
    let first = marker_line(lines.first()?)?;
    let mut ran_out = false;
    let mut starts = |at: usize| {
        let starts = starts_item(&lines[at..]);
        ran_out |= starts.is_none();
        starts.unwrap_or(false)
    };
    let mut markers = ListMarkers::new(first.marker);
    let mut items = Vec::new();
    let mut current = 0;
    if !starts(0) {
        return Some(OrderedLines {
            markers,
            items,
            consumed: 0,
            ran_out,
        });
    }
    while let Some(line) = lines.get(current).copied()
        && let Some(item) = marker_line(line)
    {
        let after_blank = current > 0 && js::is_blank(lines[current - 1]);
        if after_blank && item.delimiter != first.delimiter {
            break;
        }
        if current > 0 && !markers.advance(item.marker) {
            break;
        }
        let opens_with_block = opens_item_with_block(item.content);
        let content_indent = if opens_with_block {
            js::utf16_len(line) - js::utf16_len(item.content)
        } else {
            // Marker, delimiter and one space.
            item.indent + js::utf16_len(item.marker) + 2
        };
        let mut content_lines = vec![item.content.to_string()];
        let mut next = current + 1;
        let mut saw_blank = false;
        while let Some(&next_line) = lines.get(next) {
            if js::is_blank(next_line) {
                content_lines.push(String::new());
                saw_blank = true;
            } else {
                let leading = indent_units(next_line);
                if leading <= item.indent
                    && let Some(next_item) = marker_line(next_line)
                    && (markers.goes_on_with(next_item.marker) || starts(next))
                {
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
            content_lines,
            raw: lines[current..next].join("\n"),
        });
        current = next;
    }
    Some(OrderedLines {
        markers,
        items,
        consumed: current,
        ran_out,
    })
}

// `line` without its first `size` units of leading whitespace, or all it has.
fn strip_indent(line: &str, size: usize) -> &str {
    if leading_spaces(line) >= size {
        return &line[size..];
    }
    &line[js::byte_at_utf16(line, indent_units(line).min(size))..]
}

impl Lexer {
    // `lazy` as in `block_tokens_before`. Boxed, as are other containers, so that nesting takes
    // little stack.
    pub(super) fn block_extension(
        &mut self,
        src: &str,
        starts: &mut BlockStarts,
        lazy: &str,
    ) -> Option<Box<Token>> {
        self.details(src)
            .or_else(|| self.callout(src))
            .or_else(|| self.leaf_extension(src, starts))
            .or_else(|| self.task_list(src, starts))
            .or_else(|| self.ordered_list(src, lazy))
    }

    #[inline(never)]
    fn leaf_extension(&mut self, src: &str, starts: &mut BlockStarts) -> Option<Box<Token>> {
        Self::file_embed(src, starts)
            .or_else(|| Self::block_math(src))
            .or_else(|| self.attempt(|lexer| lexer.canonical_table(src, starts)))
            .map(Box::new)
    }

    pub(super) fn inline_extension(&mut self, src: &str, ahead: &mut Ahead) -> Option<Box<Token>> {
        let at = ahead.offset_of(src);
        if src.starts_with("<mark ")
            && ahead.has_mark_close(at)
            && let Some(caps) = captures(&REVIEW_MARK, src)
        {
            let mut token = Token::new(Kind::ReviewHighlight, group(&caps, 0)?);
            token.comment_id = group(&caps, 1)?.to_string();
            token.tokens = shared(self.inline_tokens(group(&caps, 2).unwrap_or("")));
            return Some(Box::new(token));
        }
        if let Some(token) = Self::wikilink(src, ahead) {
            return Some(Box::new(token));
        }
        if src.starts_with('$')
            && let Some(caps) = captures(&INLINE_MATH, src)
        {
            let mut token = Token::new(Kind::InlineMath, group(&caps, 0)?);
            token.latex = group(&caps, 1)?.to_string();
            return Some(Box::new(token));
        }
        self.underline(src, ahead)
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

    // The links in `text` that no backslash escapes, each with where it starts.
    pub(crate) fn wikilinks(text: &str) -> Vec<(usize, Token)> {
        let mut ahead = Ahead::boxed(text);
        let mut links = Vec::new();
        let mut from = 0;
        while let Some(found) = text[from..].find("[[") {
            let open = from + found;
            let before = &text[..open];
            let escaped = (open - before.trim_end_matches('\\').len()) % 2 == 1;
            let link = (!escaped)
                .then(|| Self::wikilink(&text[open..], &mut ahead))
                .flatten()
                .filter(|link| !link.target.is_empty());
            from = open + link.as_ref().map_or(1, |link| link.raw.len());
            links.extend(link.map(|link| (open, link)));
        }
        links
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

    fn underline(&mut self, src: &str, ahead: &mut Ahead) -> Option<Box<Token>> {
        if !src
            .get(..3)
            .is_some_and(|open| open.eq_ignore_ascii_case("<u>"))
        {
            return None;
        }
        let base = ahead.offset_of(src);
        let end = Self::underline_end(ahead, base + 3)? - base;
        let text = &src[3..end];
        if text.is_empty() {
            return None;
        }
        let mut token = Token::new(Kind::Underline, &src[..end + 4]);
        token.text = text.to_string();
        token.tokens = shared(self.inline_tokens(text));
        Some(Box::new(token))
    }

    // The first `</u>` from `from` on, outside escapes and code spans. Where one search that
    // found none looked, no other needs to go on.
    fn underline_end(ahead: &mut Ahead, from: usize) -> Option<usize> {
        let src = ahead.src;
        let mut looked = Vec::new();
        let mut pos = from;
        while let Some(index) = src[pos..].find(['\\', '`', '<']) {
            let next = pos + index;
            if ahead.no_underline_end.contains(&next) {
                break;
            }
            looked.push(next);
            let tail = &src[next..];
            if let Some(after) = tail.strip_prefix('\\') {
                pos = next + 1 + after.chars().next().map_or(0, char::len_utf8);
            } else if tail.starts_with('`') {
                let run = tail.len() - tail.trim_start_matches('`').len();
                let code = ahead.code_span(next);
                pos = code.map_or(next, |code| code.end) + run;
            } else if tail
                .get(..4)
                .is_some_and(|close| close.eq_ignore_ascii_case("</u>"))
            {
                return Some(next);
            } else {
                pos = next + 1;
            }
        }
        ahead.no_underline_end.extend(looked);
        None
    }

    // A wikilink after `!`, alone on its line.
    pub(super) fn file_embed(src: &str, starts: &mut BlockStarts) -> Option<Token> {
        let link = Self::wikilink(src.strip_prefix('!')?, &mut starts.wikilinks)?;
        let is_space = |c| matches!(c, ' ' | '\t');
        let linked = starts.offset_of(src) + 1 + link.raw.len();
        let end = starts.after_link.end_of(starts.base, linked, is_space);
        if !matches!(starts.base[end..].chars().next(), None | Some('\n')) {
            return None;
        }
        let end = starts.base.len().min(end + 1);
        let mut token = Token::new(Kind::FileEmbed, &starts.base[starts.offset_of(src)..end]);
        token.src = link.target;
        token.name = link.alias;
        Some(token)
    }

    fn details(&mut self, src: &str) -> Option<Box<Token>> {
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
        Some(Box::new(token))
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

    fn callout(&mut self, src: &str) -> Option<Box<Token>> {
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
        Some(Box::new(token))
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

    fn canonical_table(&mut self, src: &str, starts: &mut BlockStarts) -> Option<Token> {
        let Some(line) = captures(&WIDTHS_LINE, src) else {
            return self.upstream_table(src, starts);
        };
        let at = starts.offset_of(src);
        if at < starts.no_widths_table {
            return None;
        }
        // Of several such lines the first counts.
        let mut rest = &src[group(&line, 0)?.len()..];
        while let Some(line) = captures(&WIDTHS_LINE, rest) {
            rest = &rest[group(&line, 0)?.len()..];
        }
        if !starts.opens_table(rest) {
            starts.no_widths_table = starts.offset_of(rest);
            return None;
        }
        let body = match rest.find("\n\n") {
            Some(end) => &rest[..end + 1],
            None => rest,
        };
        let Some(mut table) = self
            .first_table(body)
            .filter(|table| rest.starts_with(&table.raw))
        else {
            starts.no_widths_table = starts.offset_of(rest);
            return None;
        };
        table.raw = src[..src.len() - rest.len() + table.raw.len()].to_string();
        table.widths = Some(parse_column_widths(group(&line, 1)?));
        Some(table)
    }

    // The table `src` starts with. What is in another container it starts with is not read, as
    // that would double the time at each level.
    fn first_table(&mut self, src: &str) -> Option<Token> {
        let depth = std::mem::replace(&mut self.depth, MAX_NESTING - 1);
        self.only_first = true;
        let tokens = self.helper_block_tokens(src);
        self.depth = depth;
        tokens
            .into_iter()
            .next()
            .filter(|token| token.kind == Kind::Table)
    }

    fn upstream_table(&mut self, src: &str, starts: &mut BlockStarts) -> Option<Token> {
        if !starts.opens_table(src) || !starts.has_code_pipes(src) {
            return None;
        }
        // The table alone, as what is lexed past its rows would count as the table's. It is found
        // in all of `src`, as whether a line ends a table can hang on the line end after it.
        let caps = captures(&TABLE, src)?;
        let table = group(&caps, 0)?;
        let text = table.find("\n\n").map_or(table, |end| &table[..end]);
        let escaped = preprocess_table_pipes(text);
        if escaped == text {
            return None;
        }
        let mut table = self.first_table(&escaped)?;
        // Escaped pipes add no lines, so its rows are those of `text`.
        table.raw = text.to_string();
        Some(table)
    }

    fn task_list(&mut self, src: &str, starts: &mut BlockStarts) -> Option<Box<Token>> {
        if !starts.starts_task(src) {
            return None;
        }
        let result = self.parse_indented_blocks(src)?;
        let mut token = Token::new(Kind::TaskList, result.raw);
        token.items = result.items;
        Some(Box::new(token))
    }

    fn nested_task_tokens(&mut self, content: &str) -> Vec<Token> {
        self.depth += 1;
        let nested = if self.too_deep() {
            None
        } else {
            self.parse_indented_blocks(content)
        };
        self.depth -= 1;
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

            // Blank lines belong to the item when a nested line comes after them.
            let mut end = i;
            while let Some(next) = lines.get(end) {
                end += 1;
                if js::is_blank(next) {
                    continue;
                }
                if indent_units(next) <= indent_level {
                    break;
                }
                for line in &lines.lines[i..end] {
                    nested_lines.push(line);
                    total_raw.push_str(line);
                    total_raw.push('\n');
                }
                i = end;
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
                    nested_tokens = Some(self.nested_task_tokens(&nested));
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
        // Less the line end added to a last line without one.
        total_raw.truncate(src.len());
        Some(Indented {
            items,
            raw: total_raw,
        })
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
                || starts_item(&lines[index..]) == Some(true)
                || starts_table(line, lines.get(index + 1).map(String::as_str))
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
        // What is in a container after `text` does not matter.
        probe.depth = MAX_NESTING;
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
        let source = format!("{line}\n");
        extension_lexer
            .block_extension(&source, &mut BlockStarts::new(&source), "")
            .is_none()
    }

    fn ordered_list(&mut self, src: &str, lazy: &str) -> Option<Box<Token>> {
        // First, as the rest reads the whole line.
        if !src.starts_with(|c: char| js::is_ws(c) || c.is_ascii_alphanumeric()) {
            return None;
        }
        let mut window = 64;
        let (list, raw) = loop {
            let lines: Vec<&str> = src.splitn(window + 1, '\n').take(window).collect();
            let list = collect_ordered_items(&lines)?;
            if (list.ran_out || list.consumed == lines.len()) && lines.len() == window {
                window *= 2;
                continue;
            }
            let raw = lines[..list.consumed].join("\n");
            break (list, raw);
        };
        if list.items.is_empty() {
            return None;
        }
        // marked reads a list that unquoted lines go on in.
        if !lazy.is_empty() && raw.len() == src.len() && test(&LIST, src) {
            return self.list(&format!("{src}\n{lazy}"), "");
        }
        let mut token = Token::new(Kind::List, raw);
        token.depth = self.depth;
        token.ordered = true;
        token.start = Some(list.markers.start());
        token.type_marker = list.markers.kind().map(str::to_string);
        token.items = list
            .items
            .iter()
            .map(|item| self.ordered_item(item))
            .collect();
        Some(Box::new(token))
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
        let tokens = self.container_tokens(body);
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
    if spaced && marker_line(&last_line).is_some_and(|line| line.content.is_empty()) {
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
}
