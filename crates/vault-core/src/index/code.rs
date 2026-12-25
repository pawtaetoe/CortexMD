// Which parts of a note's Markdown are code, read as the editor's codec (`md-codec`) does.
// Where Markdown readers differ, text counts as code only when each of them says so, as a
// link in code is shown to guests with its page's name.
use std::collections::HashMap;
use std::ops::Range;

const COMMENT_OPEN: &str = "<!--";
const COMMENT_CLOSE: &str = "-->";
const FENCE_MARKS: [char; 2] = ['`', '~'];
pub(crate) const MIN_FENCE: usize = 3;
// Spaces that make a line indented code, where no block starts.
const CODE_INDENT: usize = 4;
const TASK_BOXES: [&str; 3] = ["[ ] ", "[x] ", "[X] "];
const MAX_NUMBER_DIGITS: usize = 9;
// Nested quotes and lists read, and ways to read one text, before more are ignored.
const MAX_CONTAINERS: usize = 100;
const MAX_READINGS: usize = 8;

// Lines outside fenced code blocks, with their byte offset into `text`.
pub(crate) fn code_free_lines(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut offset = 0;
    let mut blocks = Blocks::default();
    let fenced = holds_fence(text);
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        if !(fenced && blocks.is_code(line)) {
            lines.push((offset, line));
        }
        offset += raw.len();
    }
    lines
}

// Whether `text` can be read to end inside a fenced code block.
pub(crate) fn ends_in_code(text: &str) -> bool {
    if !holds_fence(text) {
        return false;
    }
    let mut blocks = Blocks::default();
    for line in text.lines() {
        blocks.is_code(line);
    }
    let open = |reading: &Reading| matches!(reading.open, Some(Open::Fence(..)));
    blocks.readings.iter().any(open)
}

// Whether `text` holds the marks of a fence anywhere, without which none of it is fenced code.
fn holds_fence(text: &str) -> bool {
    FENCE_MARKS
        .iter()
        .any(|mark| text.contains(&mark.to_string().repeat(MIN_FENCE)))
}

// The ways to read a text, line by line.
struct Blocks {
    readings: Vec<Reading>,
    // Those of the line before, kept for their memory.
    spent: Vec<Reading>,
    after_blank: bool,
    // Whether the last line was code, if it was blank: one more then changes nothing.
    blank_code: Option<bool>,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            readings: vec![Reading::default()],
            spent: Vec::new(),
            after_blank: true,
            blank_code: None,
        }
    }
}

impl Blocks {
    // Whether the next line, `line`, is fenced code or a fence.
    fn is_code(&mut self, line: &str) -> bool {
        let blank = line.bytes().all(|byte| matches!(byte, b' ' | b'\t'));
        if blank && let Some(code) = self.blank_code {
            return code;
        }
        let mut code = true;
        let mut readings = std::mem::take(&mut self.spent);
        let mut kept = 0;
        let mut start = Start::of(Rest::new(line));
        for reading in &mut self.readings {
            let held = reading.held(line);
            if start.rest != held.rest {
                start = Start::of(held.rest);
            }
            // One set in less than its list item is outside it to some readers and goes on in
            // it to others.
            let goes_on = reading.goes_on(&held, start.goes_on && !self.after_blank);
            for depth in [Some(held.depth), goes_on].into_iter().flatten() {
                if kept == readings.len() {
                    readings.push(Reading {
                        containers: Vec::with_capacity(MAX_CONTAINERS),
                        open: None,
                    });
                }
                let next = &mut readings[kept];
                next.open = reading.open.filter(|_| depth == reading.containers.len());
                // The deepest comes last, and can be long.
                if depth == reading.containers.len() {
                    std::mem::swap(&mut next.containers, &mut reading.containers);
                } else {
                    next.containers.clear();
                    next.containers
                        .extend_from_slice(&reading.containers[..depth]);
                }
                code &= next.read_in(&start);
                let (known, rest) = readings.split_at(kept);
                if kept < MAX_READINGS && !known.contains(&rest[0]) {
                    kept += 1;
                }
            }
        }
        readings.truncate(kept);
        self.spent = std::mem::replace(&mut self.readings, readings);
        self.after_blank = line.trim().is_empty();
        self.blank_code = blank.then_some(code);
        code
    }
}

// The quotes and list items a line is in, and the code fence or comment open there.
#[derive(Clone, Default, PartialEq)]
struct Reading {
    // `QUOTE`, or how far a list item's text is set in: numbers alone, as many are copied and
    // compared for each line.
    containers: Vec<usize>,
    open: Option<Open>,
}

const QUOTE: usize = 0;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    // A code fence's mark, its length, and the indent its end stays below.
    Fence(char, usize, usize),
    Comment,
}

// How much of a reading a line is still in: its first `depth` containers, with `rest` left.
struct Held<'a> {
    depth: usize,
    rest: Rest<'a>,
}

impl Reading {
    fn held<'a>(&self, line: &'a str) -> Held<'a> {
        let mut rest = Rest::new(line);
        let depth = self
            .containers
            .iter()
            .take_while(|container| rest.enter(**container))
            .count();
        Held { depth, rest }
    }

    // How deep the line `held` can still be read to be, when that is further; `paragraph` when
    // it may go on with the one before.
    fn goes_on(&self, held: &Held, paragraph: bool) -> Option<usize> {
        let in_item = self.containers.get(held.depth)? != &QUOTE;
        (in_item && (held.rest.spaces > 0 || paragraph)).then_some(self.containers.len())
    }

    // Reads the rest of a line, which `start` is of, in all of the containers; whether it is
    // fenced code, or a fence.
    fn read_in(&mut self, start: &Start) -> bool {
        let rest = start.rest;
        match self.open {
            Some(Open::Fence(mark, len, indent)) => {
                let after = rest.text.trim_start_matches(mark);
                let closes = rest.spaces < indent
                    && rest.text.len() - after.len() >= len
                    && after.trim().is_empty();
                if closes {
                    self.open = None;
                }
                return true;
            }
            Some(Open::Comment) => {
                if rest.text.contains(COMMENT_CLOSE) {
                    self.open = None;
                }
                return false;
            }
            None => {}
        }
        let room = MAX_CONTAINERS - self.containers.len();
        self.open = if start.containers.len() <= room {
            self.containers.extend_from_slice(&start.containers);
            start.open
        } else {
            let mut rest = rest;
            self.containers
                .extend((0..room).filter_map(|_| rest.open_container()));
            rest.open()
        };
        matches!(self.open, Some(Open::Fence(..)))
    }
}

// What starts in `rest` of a line, worked out once for all readings that leave the same.
struct Start<'a> {
    rest: Rest<'a>,
    containers: Vec<usize>,
    open: Option<Open>,
    // Whether it can go on with a paragraph.
    goes_on: bool,
}

impl<'a> Start<'a> {
    fn of(rest: Rest<'a>) -> Self {
        let mut inner = rest;
        let containers = std::iter::from_fn(|| inner.open_container())
            .take(MAX_CONTAINERS)
            .collect();
        Self {
            rest,
            containers,
            open: inner.open(),
            goes_on: rest.text.starts_with('>') || !starts_block(rest.text),
        }
    }
}

// What is left of a line: `spaces` columns of indent, then `text`, which starts at `column`.
#[derive(Clone, Copy, PartialEq)]
struct Rest<'a> {
    text: &'a str,
    spaces: usize,
    column: usize,
    // The indent the end of a fence here stays below: any after a task's box, where the code
    // is often set in under the text.
    end_indent: usize,
}

impl<'a> Rest<'a> {
    fn new(line: &'a str) -> Self {
        let mut rest = Self {
            text: line,
            spaces: 0,
            column: 0,
            end_indent: CODE_INDENT,
        };
        rest.take_indent();
        rest
    }

    fn take_indent(&mut self) {
        let text = self.text.trim_start_matches([' ', '\t']);
        let start = self.column;
        for c in self.text[..self.text.len() - text.len()].chars() {
            self.column += if c == '\t' { 4 - self.column % 4 } else { 1 };
        }
        self.spaces = self.column - start;
        self.text = text;
    }

    // Goes past a marker of `len` bytes and the indent after it.
    fn skip(&mut self, len: usize) {
        self.text = &self.text[len..];
        self.column += len;
        self.take_indent();
    }

    // Goes into `container` if this line is still in it.
    fn enter(&mut self, container: usize) -> bool {
        match container {
            QUOTE => self.enter_quote(),
            _ if self.text.is_empty() => true,
            width => {
                let inside = self.spaces >= width;
                if inside {
                    self.spaces -= width;
                }
                inside
            }
        }
    }

    fn enter_quote(&mut self) -> bool {
        let quoted = self.spaces < CODE_INDENT && self.text.starts_with('>');
        if quoted {
            self.skip(1);
            self.spaces = self.spaces.saturating_sub(1);
        }
        quoted
    }

    // The fence or comment that opens here.
    fn open(&self) -> Option<Open> {
        if self.spaces >= CODE_INDENT {
            return None;
        }
        match opened_fence(self.text) {
            Some((mark, len)) => Some(Open::Fence(mark, len, self.end_indent)),
            None => self
                .text
                .strip_prefix(COMMENT_OPEN)
                .filter(|comment| !comment.contains(COMMENT_CLOSE))
                .map(|_| Open::Comment),
        }
    }

    // Goes into a quote or list item that starts here.
    fn open_container(&mut self) -> Option<usize> {
        if self.enter_quote() {
            return Some(QUOTE);
        }
        let marker = list_marker(self.text).filter(|_| self.spaces < CODE_INDENT)?;
        let before = self.spaces + marker;
        self.skip(marker);
        // Text set in further is indented code in the item.
        let gap = match self.spaces {
            gap @ 1..=CODE_INDENT if !self.text.is_empty() => gap,
            _ => 1,
        };
        self.spaces = self.spaces.saturating_sub(gap);
        let task = TASK_BOXES.iter().find(|task| self.text.starts_with(**task));
        if let Some(task) = task {
            self.skip(task.len());
            self.end_indent = usize::MAX;
        }
        Some(before + gap)
    }
}

// The length of the bullet or number `text` starts with, as `-` or `12.`; none in a rule.
fn list_marker(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let len = match digits {
        0 => text.starts_with(['-', '*', '+']).then_some(1),
        1..=MAX_NUMBER_DIGITS => text[digits..].starts_with(['.', ')']).then_some(digits + 1),
        _ => None,
    }?;
    let after = &text[len..];
    ((after.is_empty() || after.starts_with([' ', '\t'])) && !is_rule(text)).then_some(len)
}

// Whether `text` is a rule or a heading's underline, as `---`, `* * *` or `===`.
fn is_rule(text: &str) -> bool {
    let mut marks = text.chars().filter(|c| !c.is_whitespace());
    let Some(mark) = marks.next().filter(|mark| "-_*=".contains(*mark)) else {
        return false;
    };
    let mut count = 1;
    marks.all(|c| {
        count += 1;
        c == mark
    }) && count >= 3
}

// Whether `text`, without its indent, starts a block rather than going on with a paragraph, as
// a list marker with nothing after it does.
fn starts_block(text: &str) -> bool {
    text.starts_with(['#', '>'])
        || text.starts_with(COMMENT_OPEN)
        || opened_fence(text).is_some()
        || list_marker(text).is_some_and(|len| !text[len..].trim().is_empty())
        || is_rule(text)
}

// Where the code fence `line` opens or ends, had a text it alone, starts.
pub(crate) fn fence_start(line: &str) -> Option<usize> {
    let mut rest = Rest::new(line);
    for _ in 0..MAX_CONTAINERS {
        if rest.open_container().is_none() {
            break;
        }
    }
    opened_fence(rest.text).map(|_| line.len() - rest.text.len())
}

// The mark and length of the code fence `text` opens. A backtick after a run of them makes it
// inline code.
fn opened_fence(text: &str) -> Option<(char, usize)> {
    let mark = text
        .chars()
        .next()
        .filter(|mark| FENCE_MARKS.contains(mark))?;
    let info = text.trim_start_matches(mark);
    let len = text.len() - info.len();
    (len >= MIN_FENCE && !(mark == '`' && info.contains('`'))).then_some((mark, len))
}

// Byte ranges of the code spans of `text`, one line or paragraph, in order: from a run of
// backticks to the next as long. An escaped backtick opens none, nor does one in a wikilink.
pub(crate) fn inline_code_ranges(text: &str) -> Vec<Range<usize>> {
    code_ranges(text, true)
}

// As `inline_code_ranges`, by readers that know no wikilinks.
pub(crate) fn plain_code_ranges(text: &str) -> Vec<Range<usize>> {
    code_ranges(text, false)
}

fn code_ranges(text: &str, wikilinks: bool) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    if !text.contains('`') {
        return spans;
    }
    let mut runs = Runs::of(text);
    let mut links = Wikilinks::new(text);
    let mut at = 0;
    while let Some(found) = text[at..].find(['`', '\\', '[']) {
        at += found;
        let rest = &text[at..];
        if let Some(escaped) = rest.strip_prefix('\\') {
            at += 1 + usize::from(escaped.starts_with(|c: char| c.is_ascii_punctuation()));
        } else if rest.starts_with('`') {
            let len = rest.len() - rest.trim_start_matches('`').len();
            match runs.next(len, at + len) {
                Some(close) => {
                    spans.push(at..close + len);
                    at = close + len;
                }
                None => at += len,
            }
        } else {
            let close = links.close(at).filter(|_| wikilinks);
            at = close.map_or(at + 1, |close| close + 2);
        }
    }
    spans
}

// The wikilinks of `text`, looked up from left to right.
pub(crate) struct Wikilinks<'a> {
    text: &'a str,
    // The last `]` or line end found, and the last `|`, so repeated brackets don't scan the line
    // again.
    stop: usize,
    bar: usize,
}

impl<'a> Wikilinks<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            stop: 0,
            bar: 0,
        }
    }

    // Where the `]]` of a link that starts at `open` is: `[[target]]` or `[[target|alias]]`,
    // with no part empty and no `]` in one.
    pub(crate) fn close(&mut self, open: usize) -> Option<usize> {
        if !self.text[open..].starts_with("[[") {
            return None;
        }
        let inner = open + 2;
        if self.stop < inner {
            self.stop = self.text[inner..]
                .find([']', '\n'])
                .map_or(self.text.len(), |found| inner + found);
        }
        if !self.text[self.stop..].starts_with("]]") {
            return None;
        }
        if self.bar < inner {
            self.bar = self.text[inner..]
                .find('|')
                .map_or(self.text.len(), |found| inner + found);
        }
        let named = match self.bar < self.stop {
            true => self.bar > inner && self.bar + 1 < self.stop,
            false => self.stop > inner,
        };
        named.then_some(self.stop)
    }
}

// Where each run of backticks starts, by its length, looked up from left to right.
struct Runs(HashMap<usize, std::iter::Peekable<std::vec::IntoIter<usize>>>);

impl Runs {
    fn of(text: &str) -> Self {
        let mut starts: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut at = 0;
        while let Some(found) = text[at..].find('`') {
            let start = at + found;
            let len = text[start..]
                .bytes()
                .take_while(|byte| *byte == b'`')
                .count();
            starts.entry(len).or_default().push(start);
            at = start + len;
        }
        let queues = starts
            .into_iter()
            .map(|(len, starts)| (len, starts.into_iter().peekable()));
        Self(queues.collect())
    }

    // The first run of `len` at or after `from`, which only grows.
    fn next(&mut self, len: usize, from: usize) -> Option<usize> {
        let starts = self.0.get_mut(&len)?;
        while starts.next_if(|start| *start < from).is_some() {}
        starts.peek().copied()
    }
}

// The paragraphs `lines`, as `code_free_lines` gives them, make up in `text`, in order. A
// heading or rule is one of its own.
pub(crate) fn paragraphs(text: &str, lines: &[(usize, &str)]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    // The quotes around the last one, and whether a line can go on from it.
    let (mut around, mut open) = (0, false);
    for (offset, line) in lines {
        let mut rest = Rest::new(line);
        let mut quotes = 0;
        while rest.enter_quote() {
            quotes += 1;
        }
        let goes_on = open && quotes <= around && !starts_block(rest.text);
        let end = offset + line.len();
        match found.last_mut() {
            // Code between two lines keeps them apart.
            Some(last) if goes_on && text[last.end..*offset].trim().is_empty() => last.end = end,
            _ => {
                found.push(*offset..end);
                around = quotes;
            }
        }
        open = !(rest.text.is_empty() || rest.text.starts_with('#') || is_rule(rest.text));
    }
    found
}
