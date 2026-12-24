// Document nodes to Markdown, as `MarkdownManager.serialize` and the
// extensions' `renderMarkdown` handlers write it.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::iter::repeat_n;
use std::rc::Rc;
use std::sync::LazyLock;

use crate::edge_whitespace;
use crate::escape::{
    OpenBrackets, encode_html_entities, escape_block_starts, escape_inline_text,
    escape_table_starts, link_destination, link_title,
};
use crate::js::{self, Regex, WS, re, test};
use crate::lexer::{HEADING_LINE, ListMarkers, MarkerLine, marker_at, marker_line, starts_item};
use crate::links::{
    definition_labels, joins_reference, reads_as_definitions, reads_as_plain_links,
};
use crate::meter;
use crate::model::{CellAttrs, Document, Mark, Node, NodeKind, OrderedListAttrs, link_source};

static LEADING_WS: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^[{WS}]+")));
static INDENTED_CODE_START: LazyLock<Regex> = LazyLock::new(|| re(r"^(?: {4}| {0,3}\t)"));
static LINE_BREAK: LazyLock<Regex> = LazyLock::new(|| re(r"[ \t]*\n[ \t]*"));
static CELL_LINE_BREAK: LazyLock<Regex> = LazyLock::new(|| re(r"[ \t]*\r?\n[ \t]*"));

// Markdown that starts a block right under a paragraph.
static ENDS_TEXT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^ {0,3}(?:>|<details>|(?:[-+*]|[0-9]{1,9}[.)])[ \t]+[^ \t\n])"));

const INDENT: &str = "  ";
const EMPTY_PARAGRAPH: &str = "&nbsp;";
// Starts the block of comments that closes a note, as in vault-core.
const REVIEW_START: &str = "<!-- cortex-review:start -->";
// Past this many spaces, a table is saved without lining up its columns.
const MAX_TABLE_PADDING: usize = 1_000_000;

// Registration order of the mark extensions; lower ranks open outermost.
fn mark_rank(mark: &Mark) -> usize {
    match mark {
        Mark::Link { .. } => 0,
        Mark::Bold => 1,
        Mark::Code => 2,
        Mark::Italic => 3,
        Mark::Strike => 4,
        Mark::Underline => 5,
        Mark::ReviewHighlight { .. } => 6,
        Mark::PlainLink => 7,
        Mark::Unknown => usize::MAX,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Markdown,
    Html,
}

// Bold and italic reopen as HTML where marks cross.
fn html_reopen(mark_type: &str) -> Option<(&'static str, &'static str)> {
    match mark_type {
        "bold" => Some(("<strong>", "</strong>")),
        "italic" => Some(("<em>", "</em>")),
        _ => None,
    }
}

// Smallest backtick run length not found in `text`.
fn shortest_unused_backtick_run(text: &str) -> usize {
    let mut runs = Vec::new();
    let mut current = 0;
    for c in text.chars().chain(std::iter::once('\0')) {
        if c == '`' {
            current += 1;
        } else if current > 0 {
            runs.push(current);
            current = 0;
        }
    }
    let mut length = 1;
    while runs.contains(&length) {
        length += 1;
    }
    length
}

// One longer than any fence-like run opening a line of `code`, at least three, so no content
// line closes the block. Tildes only for a language with a backtick, which ends a fence of
// backticks.
fn code_block_fence(code: &str, language: &str) -> String {
    let mark = if language.contains('`') { '~' } else { '`' };
    let longest = code
        .split('\n')
        .map(|line| {
            let unindented = line.trim_start_matches(' ');
            let indent = line.len() - unindented.len();
            if indent > 3 {
                0
            } else {
                unindented.len() - unindented.trim_start_matches(mark).len()
            }
        })
        .max()
        .unwrap_or(0);
    mark.to_string().repeat((longest + 1).max(3))
}

fn mark_opening(mark: &Mark, mode: Mode, mark_text: Option<&str>) -> String {
    if mode == Mode::Html {
        return html_reopen(mark.type_name())
            .map_or_else(String::new, |(open, _)| open.to_string());
    }
    match mark {
        Mark::Bold => "**".to_string(),
        Mark::Italic => "*".to_string(),
        Mark::Strike => "~~".to_string(),
        Mark::Underline => "<u>".to_string(),
        Mark::Link { .. } => "[".to_string(),
        Mark::ReviewHighlight { attrs } => format!("<mark data-c=\"{}\">", attrs.comment_id),
        Mark::Code => {
            let (fence, padding) = code_fence(mark_text.unwrap_or(""));
            format!("{fence}{padding}")
        }
        Mark::PlainLink | Mark::Unknown => String::new(),
    }
}

fn mark_closing(mark: &Mark, mode: Mode, mark_text: Option<&str>) -> String {
    if mode == Mode::Html {
        return html_reopen(mark.type_name())
            .map_or_else(String::new, |(_, close)| close.to_string());
    }
    match mark {
        Mark::Bold => "**".to_string(),
        Mark::Italic => "*".to_string(),
        Mark::Strike => "~~".to_string(),
        Mark::Underline => "</u>".to_string(),
        Mark::Link { attrs } => match attrs.title.as_deref().filter(|t| !t.is_empty()) {
            Some(title) => format!("]({} {})", link_destination(&attrs.href), link_title(title)),
            None => format!("]({})", link_destination(&attrs.href)),
        },
        Mark::ReviewHighlight { .. } => "</mark>".to_string(),
        Mark::Code => {
            let (fence, padding) = code_fence(mark_text.unwrap_or(""));
            format!("{padding}{fence}")
        }
        Mark::PlainLink | Mark::Unknown => String::new(),
    }
}

fn code_fence(text: &str) -> (String, &'static str) {
    let fence = "`".repeat(shortest_unused_backtick_run(text));
    let padding = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    (fence, padding)
}

// JS Map keyed by mark type: `set` keeps a key's first position.
#[derive(Clone)]
struct MarkMap<T: Clone>(Vec<(&'static str, T)>);

impl<T: Clone> Default for MarkMap<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Clone> MarkMap<T> {
    fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    fn set(&mut self, key: &'static str, value: T) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key, value)),
        }
    }

    fn delete(&mut self, key: &str) {
        self.0.retain(|(k, _)| *k != key);
    }

    fn keys(&self) -> Vec<&'static str> {
        self.0.iter().map(|(k, _)| *k).collect()
    }

    fn clear(&mut self) {
        self.0.clear();
    }

    fn from_marks(marks: &[Mark]) -> MarkMap<Mark> {
        let mut map = MarkMap(Vec::new());
        for mark in marks {
            map.set(mark.type_name(), mark.clone());
        }
        map
    }
}

fn mode_of(modes: &MarkMap<Mode>, key: &str) -> Mode {
    modes.get(key).copied().unwrap_or(Mode::Markdown)
}

// The parent a node renders under, as `parentNode` in JS.
#[derive(Clone, Copy)]
enum Parent<'a> {
    Doc(&'a [Node]),
    Node(&'a NodeKind),
}

impl<'a> Parent<'a> {
    fn content(self) -> &'a [Node] {
        match self {
            Parent::Doc(content) => content,
            Parent::Node(kind) => kind.content().map_or(&[], Vec::as_slice),
        }
    }

    fn kind(self) -> Option<&'a NodeKind> {
        match self {
            Parent::Doc(_) => None,
            Parent::Node(kind) => Some(kind),
        }
    }
}

#[derive(Clone, Copy)]
struct Context<'a> {
    // Lists open around the node.
    level: usize,
    // Labels the note defines, which text in brackets must not name.
    labels: &'a HashSet<String>,
    lists: &'a ListRun,
}

impl<'a> Context<'a> {
    fn nested(self) -> Self {
        Self {
            level: self.level + 1,
            ..self
        }
    }

    // For the blocks inside a node, whose own `lists` they are.
    fn among<'b>(self, lists: &'b ListRun) -> Context<'b>
    where
        'a: 'b,
    {
        Context { lists, ..self }
    }
}

// The ordered list among the blocks being written that was last asked for: its index, and how
// many such lists are right before it.
#[derive(Default)]
struct ListRun(Cell<Option<(usize, usize)>>);

struct Piece<'a> {
    node: Cow<'a, Node>,
    index: usize,
}

fn with_text(node: &Node, text: &str) -> Node {
    let mut copy = node.clone();
    if let NodeKind::Text { text: t, .. } = &mut copy.kind {
        *t = text.to_string();
    }
    copy
}

fn node_text(node: &Node) -> Option<&str> {
    match &node.kind {
        NodeKind::Text { text, .. } => Some(text),
        _ => None,
    }
}

// `expelMarkWhitespace`: moves edge whitespace of marked text out of its marks.
fn expel_mark_whitespace(nodes: &[Node]) -> Vec<Piece<'_>> {
    let mut pieces = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let text = node_text(node).unwrap_or("");
        if node_text(node).is_none() || node.kind.marks().is_empty() || text.is_empty() {
            pieces.push(Piece {
                node: Cow::Borrowed(node),
                index,
            });
            continue;
        }
        let trimmed = js::trim(text);
        if trimmed.is_empty() || trimmed.len() == text.len() {
            pieces.push(Piece {
                node: Cow::Borrowed(node),
                index,
            });
            continue;
        }
        let start = text.len() - js::trim_start(text).len();
        let end = start + trimmed.len();
        for part in [&text[..start], trimmed, &text[end..]] {
            if !part.is_empty() {
                pieces.push(Piece {
                    node: Cow::Owned(with_text(node, part)),
                    index,
                });
            }
        }
    }
    let trim_marks = |order: &mut dyn Iterator<Item = &mut Piece<'_>>| {
        let mut continuing: Vec<Mark> = Vec::new();
        for piece in order {
            let marks: Vec<Mark> = match &piece.node.kind {
                NodeKind::Text { marks, .. } => marks.clone().unwrap_or_default(),
                _ => Vec::new(),
            };
            let blank = node_text(&piece.node).is_none_or(js::is_blank);
            if marks.is_empty() || !blank {
                continuing = marks;
                continue;
            }
            continuing = marks
                .iter()
                .filter(|mark| continuing.contains(mark))
                .cloned()
                .collect();
            if continuing.len() != marks.len()
                && let Some(slot) = piece.node.to_mut().kind.marks_mut()
            {
                *slot = Some(continuing.clone());
            }
        }
    };
    trim_marks(&mut pieces.iter_mut());
    trim_marks(&mut pieces.iter_mut().rev());
    pieces
}

// `collectMarkSpanTexts`, for code alone, the only mark written by its text: for each node,
// that of the code it is part of.
fn code_span_texts(nodes: &[&Node]) -> Vec<Option<Rc<str>>> {
    fn code_text<'a>(node: &&'a Node) -> Option<&'a str> {
        node_text(node).filter(|_| node.kind.marks().contains(&Mark::Code))
    }
    nodes
        .chunk_by(|a, b| code_text(a).is_some() == code_text(b).is_some())
        .flat_map(|run| {
            let text: Option<String> = run.iter().map(code_text).collect();
            repeat_n(text.map(Rc::from), run.len())
        })
        .collect()
}

fn is_empty_paragraph(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Paragraph { content } if content.as_ref().is_none_or(Vec::is_empty))
}

// Width in columns, tabs running to the next stop of 4.
fn column_width(text: &str) -> usize {
    text.chars().fold(0, |width, c| {
        if c == '\t' {
            width + 4 - width % 4
        } else {
            width + 1
        }
    })
}

// The blocks `parent` holds. A toggle's blocks render under the toggle itself.
fn siblings(parent: Parent<'_>) -> &[Node] {
    let body = match parent.kind() {
        Some(NodeKind::Details { .. }) => parent.content().get(1).and_then(|c| c.kind.content()),
        _ => None,
    };
    body.map_or(parent.content(), Vec::as_slice)
}

// Ordered lists right after each other alternate `1.` and `1)`, as one delimiter makes them
// one list. Empty paragraphs between them read back as nothing.
fn list_delimiter(parent: Parent<'_>, index: usize, run: &ListRun) -> char {
    let known = run.0.get().filter(|(at, _)| *at <= index);
    let mut before = 0;
    for at in (0..=index).rev() {
        if let Some((_, count)) = known.filter(|(known, _)| *known == at) {
            before += count;
            break;
        }
        match siblings(parent).get(at.wrapping_sub(1)) {
            Some(node) if is_empty_paragraph(node) => {}
            Some(node) if matches!(node.kind, NodeKind::OrderedList { .. }) => before += 1,
            _ => break,
        }
    }
    run.0.set(Some((index, before)));
    if before % 2 == 0 { '.' } else { ')' }
}

// Escapes the lines of the paragraph at `index` in `parent` that would start a lettered list
// or go on with the one before it, where `may_start` lets them. Text such as initials, which
// reads back as text, stays as it is.
fn escape_letters(
    markdown: &str,
    parent: Parent<'_>,
    index: usize,
    lists: &ListRun,
    may_start: impl Fn(usize) -> bool,
) -> String {
    let mut lines: Vec<&str> = markdown.split('\n').collect();
    if lines.iter().all(|line| marker_line(line).is_none()) {
        return markdown.to_string();
    }
    let blocks = siblings(parent);
    let is_filled = |node: &Node| !is_empty_paragraph(node);
    let after = blocks[index + 1..].iter().position(is_filled);
    let after = after.and_then(|skipped| first_marker(parent, index + 1 + skipped, lists));
    if let Some(after) = &after {
        lines.extend(["", after]);
    }
    let before = blocks[..index].iter().rposition(is_filled);
    with_marker_lines(markdown, |at, item, line| {
        let goes_on = || before.is_some_and(|before| goes_on_with(parent, before, lists, item));
        // One without text always, as the text below a blank line may read apart from it.
        let stands_empty =
            || item.content.is_empty() && lines.get(at + 1).is_none_or(|next| js::is_blank(next));
        let starts = may_start(at)
            && ((at == 0 && goes_on())
                || stands_empty()
                || starts_item(&lines[at..]) == Some(true));
        starts.then(|| {
            let marker_end = line.len() - js::trim_start(line).len() + item.marker.len();
            let (marker, rest) = line.split_at(marker_end);
            format!("{marker}\\{rest}")
        })
    })
}

// `markdown` with each marker line, by number, as `rewrite` gives it.
fn with_marker_lines(
    markdown: &str,
    rewrite: impl Fn(usize, &MarkerLine<'_>, &str) -> Option<String>,
) -> String {
    let lines = markdown.split('\n').enumerate().map(|(at, line)| {
        marker_line(line)
            .and_then(|item| rewrite(at, &item, line))
            .map_or(Cow::Borrowed(line), Cow::Owned)
    });
    lines.collect::<Vec<_>>().join("\n")
}

// The marker the block at `index` in `parent` starts with, as a line of its own.
fn first_marker(parent: Parent<'_>, index: usize, lists: &ListRun) -> Option<String> {
    match &siblings(parent)[index].kind {
        NodeKind::OrderedList { attrs, .. } => {
            let attrs = attrs.as_ref()?;
            let marker = marker_at(attrs.marker.as_deref(), attrs.start.unwrap_or(1));
            Some(format!(
                "{marker}{} x",
                list_delimiter(parent, index, lists)
            ))
        }
        NodeKind::Paragraph { content } => match &content.as_ref()?.first()?.kind {
            NodeKind::Text { text, marks } if marks.as_ref().is_none_or(Vec::is_empty) => {
                let line = marker_line(text.split('\n').next()?)?;
                Some(format!("{}{} x", line.marker, line.delimiter))
            }
            _ => None,
        },
        _ => None,
    }
}

// Whether `line` after the block at `index` in `parent` goes on with it, as a lettered list.
fn goes_on_with(parent: Parent<'_>, index: usize, lists: &ListRun, line: &MarkerLine<'_>) -> bool {
    let NodeKind::OrderedList {
        attrs: Some(attrs),
        content: Some(items),
    } = &siblings(parent)[index].kind
    else {
        return false;
    };
    let (Some(kind), Some(last)) = (attrs.marker.as_deref(), items.len().checked_sub(1)) else {
        return false;
    };
    line.delimiter
        .starts_with(list_delimiter(parent, index, lists))
        && ListMarkers::up_to(kind, attrs.start.unwrap_or(1), last).goes_on_with(line.marker)
}

// JS `Math.round` printed as JS prints whole numbers.
fn round_width(width: f64) -> String {
    let rounded = (width + 0.5).floor();
    if rounded.abs() < 1e21 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

pub(crate) fn serialize(doc: Document) -> String {
    let mut open = doc.content;
    open.iter_mut().for_each(edge_whitespace::trim_node);
    let writer = Writer {
        open,
        ..Writer::default()
    };
    // Never `None` for blocks all written at once.
    writer.finish().unwrap_or_default()
}

// Writes a document a few of its blocks at a time.
#[derive(Default)]
pub(crate) struct Writer {
    // What is written so far.
    markdown: Option<String>,
    // The blocks that one still to come may have written otherwise.
    open: Vec<Node>,
    // Whether a block written defines a label.
    defines: bool,
}

impl Writer {
    // Adds `blocks`, and writes all up to the last two that stand apart.
    pub(crate) fn add(&mut self, mut blocks: Vec<Node>) {
        blocks.iter_mut().for_each(edge_whitespace::trim_node);
        // Those before are all looked at already.
        let from = self.open.len().saturating_sub(1);
        self.open.append(&mut blocks);
        let mut pairs = self.open[from..].windows(2);
        if let Some(last) = pairs.rposition(|pair| stand_apart(&pair[0], &pair[1])) {
            let rest = self.open.split_off(from + last + 1);
            self.write_open();
            self.open = rest;
        }
    }

    // The bytes written, and how many blocks are not yet.
    pub(crate) fn progress(&self) -> (usize, usize) {
        let written = self.markdown.as_ref().map_or(0, String::len);
        (written, self.open.len())
    }

    fn write_open(&mut self) {
        let mut blocks = std::mem::take(&mut self.open);
        edge_whitespace::trim_neighbours(&mut blocks);
        let labels = definition_labels(&blocks);
        self.defines |= !labels.is_empty();
        let context = Context {
            level: 0,
            labels: &labels,
            lists: &ListRun::default(),
        };
        let written = render_nodes(&blocks, Parent::Doc(&blocks), "\n\n", context);
        match &mut self.markdown {
            Some(markdown) => {
                markdown.push_str("\n\n");
                markdown.push_str(&written);
            }
            none => *none = Some(written),
        }
    }

    // The document written. `None` for one in parts that defines a label, as all text in
    // brackets must keep clear of it.
    pub(crate) fn finish(mut self) -> Option<String> {
        let in_parts = self.markdown.is_some();
        self.write_open();
        if in_parts && self.defines {
            return None;
        }
        let markdown = self.markdown.unwrap_or_default();
        if markdown.split(EMPTY_PARAGRAPH).all(js::is_blank) {
            return Some(String::new());
        }
        let trimmed = markdown.trim_end_matches('\n');
        // A rule opening the note as `---` would start frontmatter.
        Some(match trimmed.strip_prefix("---") {
            Some(rest) if rest.is_empty() || rest.starts_with('\n') => format!("***{rest}\n"),
            _ => format!("{trimmed}\n"),
        })
    }
}

// Whether two blocks of a note are written the same without each other, whatever else is around
// them.
fn stand_apart(before: &Node, after: &Node) -> bool {
    use NodeKind::{BulletList, OrderedList, TaskList};
    // A lettered list goes on in text and lists that start with its next letter.
    let is_lettered = |attrs: &Option<OrderedListAttrs>| {
        attrs.as_ref().is_some_and(|attrs| attrs.marker.is_some())
    };
    let joined = match (&before.kind, &after.kind) {
        (OrderedList { attrs, .. }, after) => {
            is_lettered(attrs) || matches!(after, OrderedList { .. })
        }
        (BulletList { .. }, TaskList { .. }) | (TaskList { .. }, BulletList { .. }) => true,
        _ => false,
    };
    let alone = Parent::Doc(std::slice::from_ref(after));
    is_whole(before)
        && is_whole(after)
        && !joined
        && first_marker(alone, 0, &ListRun::default()).is_none()
}

// Whether `node` is a block with something in it. Empty paragraphs are written by what is
// around them, and inline nodes join.
fn is_whole(node: &Node) -> bool {
    use NodeKind::*;
    match &node.kind {
        Paragraph { .. } => !is_empty_paragraph(node),
        Heading { .. }
        | Blockquote { .. }
        | Callout { .. }
        | Details { .. }
        | BulletList { .. }
        | OrderedList { .. }
        | TaskList { .. }
        | CodeBlock { .. }
        | BlockMath { .. }
        | HorizontalRule {}
        | FileEmbed { .. }
        | Table { .. } => true,
        _ => false,
    }
}

fn is_code_parent(parent: Parent<'_>) -> bool {
    matches!(parent.kind(), Some(NodeKind::CodeBlock { .. }))
}

fn encode_text(
    text: &str,
    marks: &[Mark],
    parent: Parent<'_>,
    next: Option<&Node>,
    brackets: &mut OpenBrackets<'_>,
) -> String {
    if is_code_parent(parent) || marks.iter().any(|mark| matches!(mark, Mark::Code)) {
        return text.to_string();
    }
    let in_link = marks.iter().any(|mark| matches!(mark, Mark::Link { .. }));
    // A heading underlined with `---` may span lines; `#` headings hold one.
    let one_line = match parent.kind() {
        Some(NodeKind::Heading { .. }) => LINE_BREAK.replace_all(text, " "),
        _ => Cow::Borrowed(text),
    };
    // A mark's closing delimiter would stand between.
    let before_wikilink =
        marks.is_empty() && next.is_some_and(|node| matches!(node.kind, NodeKind::Wikilink { .. }));
    escape_inline_text(
        &encode_html_entities(&one_line),
        in_link,
        before_wikilink,
        brackets,
    )
}

// Whether a link kept as text is written as it stands: it still reads as one, or, on the first
// lines of a paragraph, as a definition.
fn is_plain_source(node: &Node, leads_paragraph: bool, next: Option<&Node>) -> bool {
    let NodeKind::Text { text, .. } = &node.kind else {
        return false;
    };
    if !node.kind.marks().contains(&Mark::PlainLink) {
        return false;
    }
    let ends_line = |next: &Node| {
        node_text(next)
            .map(|text| text.trim_start_matches(' '))
            .is_some_and(|text| text.is_empty() || text.starts_with('\n'))
    };
    let leads_lines = leads_paragraph && next.is_none_or(ends_line);
    reads_as_plain_links(text) || (leads_lines && reads_as_definitions(text))
}

// `renderNodesWithMarkBoundaries`.
fn render_nodes(
    nodes: &[Node],
    parent: Parent<'_>,
    separator: &str,
    context: Context<'_>,
) -> String {
    let lists = ListRun::default();
    let context = context.among(&lists);
    let pieces = expel_mark_whitespace(nodes);
    meter::charge(pieces.len() * (size_of::<Piece<'_>>() + size_of::<Node>()));
    let piece_nodes: Vec<&Node> = pieces.iter().map(|p| p.node.as_ref()).collect();
    let spans = code_span_texts(&piece_nodes);
    let mut active: MarkMap<Mark> = MarkMap::default();
    let mut reopen_html: Vec<&'static str> = Vec::new();
    let mut modes: MarkMap<Mode> = MarkMap::default();
    let mut brackets = OpenBrackets::new(context.labels);
    let mut result: Vec<(usize, String)> = Vec::new();
    let mut put = |index: usize, text: String, append: bool| match result.last_mut() {
        Some((last, existing)) if *last == index => {
            if append {
                existing.push_str(&text);
            } else {
                *existing = text;
            }
        }
        _ => result.push((index, text)),
    };
    let span = |i: Option<usize>| spans.get(i?)?.as_deref();

    // Whether a paragraph starts with piece `at`, but for its indent.
    let leads_paragraph = |at: usize| {
        matches!(parent.kind(), Some(NodeKind::Paragraph { .. }))
            && at <= 1
            && pieces[..at].iter().all(|piece| {
                node_text(&piece.node).is_some_and(|text| text.chars().all(|c| c == ' '))
            })
    };

    for (i, piece) in pieces.iter().enumerate() {
        let node = piece.node.as_ref();
        let next = pieces.get(i + 1).map(|p| p.node.as_ref());
        let next_marks: Option<&[Mark]> = next.map(|n| n.kind.marks());
        // Each kept link ends with its own node, so none crosses the marks that open next.
        let next_has = |mark: &Mark| {
            *mark != Mark::PlainLink && next_marks.is_some_and(|marks| marks.contains(mark))
        };

        let NodeKind::Text { text, .. } = &node.kind else {
            let node_types: Vec<&str> = node.kind.marks().iter().map(Mark::type_name).collect();
            let mut reopen: Vec<(&'static str, Mark, Mode)> = Vec::new();
            for (key, mark) in &active.0 {
                if node_types.contains(key) && next_has(mark) {
                    reopen.push((key, mark.clone(), mode_of(&modes, key)));
                }
            }
            let mut before = String::new();
            for key in active.keys().into_iter().rev() {
                if let Some(mark) = active.get(key) {
                    before =
                        mark_closing(mark, mode_of(&modes, key), span(i.checked_sub(1))) + &before;
                }
            }
            active.clear();
            modes.clear();
            let content = render_node(node, parent, piece.index, context);
            let mut after = String::new();
            if !matches!(node.kind, NodeKind::HardBreak { .. }) {
                for (key, mark, mode) in reopen {
                    modes.set(key, mode);
                    after.push_str(&mark_opening(&mark, mode, span(Some(i + 1))));
                    active.set(key, mark);
                }
            }
            put(piece.index, format!("{before}{content}{after}"), false);
            continue;
        };

        let marks = node.kind.marks();
        let previous = i.checked_sub(1).map(|at| pieces[at].node.as_ref());
        let mut content = if is_plain_source(node, leads_paragraph(i), next) {
            text.clone()
        } else {
            encode_text(text, marks, parent, next, &mut brackets)
        };
        if let Some(NodeKind::Text {
            text: link,
            marks: Some(link_marks),
        }) = previous.map(|node| &node.kind)
            && marks.is_empty()
            && link_marks.contains(&Mark::PlainLink)
            && joins_reference(link, &content, leads_paragraph(i - 1))
        {
            content.insert(0, '\\');
        }
        let current = MarkMap::<Mark>::from_marks(marks);

        // Marks to open: ending here first, then continuing, inner first within each.
        let mut to_open: Vec<(&'static str, Mark)> = current
            .0
            .iter()
            .filter(|(key, mark)| active.get(key) != Some(mark))
            .map(|(key, mark)| (*key, mark.clone()))
            .collect();
        if to_open.len() > 1 {
            let inner_first = |a: &(&str, Mark), b: &(&str, Mark)| {
                mark_rank(&b.1)
                    .cmp(&mark_rank(&a.1))
                    .then_with(|| a.0.cmp(b.0))
            };
            let (mut continuing, mut ending): (Vec<_>, Vec<_>) =
                to_open.into_iter().partition(|(_, m)| next_has(m));
            ending.sort_by(inner_first);
            continuing.sort_by(inner_first);
            ending.extend(continuing);
            to_open = ending;
        }
        let to_close: Vec<&'static str> = current
            .0
            .iter()
            .filter(|(_, mark)| !next_has(mark))
            .map(|(key, _)| *key)
            .collect();
        let active_closing: Vec<&'static str> = to_close
            .iter()
            .copied()
            .filter(|key| active.has(key))
            .collect();
        let crossed = !active_closing.is_empty() && !to_open.is_empty();

        if !crossed {
            for key in to_close.iter().rev() {
                if !active.has(key) {
                    continue;
                }
                if let Some(mark) = current.get(key) {
                    content.push_str(&mark_closing(mark, mode_of(&modes, key), span(Some(i))));
                }
                active.delete(key);
                modes.delete(key);
            }
        }

        let leading = if to_open.is_empty() {
            String::new()
        } else {
            js::find_at(&LEADING_WS, &content, 0)
                .and_then(|c| c.get(0).map(|m| m.as_str().to_string()))
                .unwrap_or_default()
        };
        content = content[leading.len()..].to_string();
        for (key, mark) in &to_open {
            let mode = if reopen_html.contains(key) {
                Mode::Html
            } else {
                Mode::Markdown
            };
            content = mark_opening(mark, mode, span(Some(i))) + &content;
            modes.set(key, mode);
            reopen_html.retain(|k| k != key);
        }
        if !crossed {
            for (key, mark) in to_open.iter().rev() {
                active.set(key, mark.clone());
            }
        }

        let close_at_end: Vec<&'static str> = if crossed {
            let next_types: Vec<&str> = next_marks
                .unwrap_or(&[])
                .iter()
                .map(Mark::type_name)
                .collect();
            for (key, _) in &to_open {
                if next_types.contains(key)
                    && html_reopen(key).is_some()
                    && !reopen_html.contains(key)
                {
                    reopen_html.push(key);
                }
            }
            let order = active.keys();
            let position = |key: &str| order.iter().position(|k| *k == key);
            let mut lifo = active_closing.clone();
            lifo.sort_by_key(|key| std::cmp::Reverse(position(key)));
            to_open.iter().map(|(key, _)| *key).chain(lifo).collect()
        } else {
            let marks_differ = next_marks.is_some_and(|next| {
                let next_map = MarkMap::<Mark>::from_marks(next);
                current.0.len() != next_map.0.len()
                    || current
                        .0
                        .iter()
                        .any(|(key, mark)| next_map.get(key) != Some(mark))
            });
            let next_has_none = next_marks.is_some_and(<[Mark]>::is_empty);
            if next.is_none() || next_has_none || marks_differ {
                active
                    .0
                    .iter()
                    .rev()
                    .filter(|(_, mark)| !next_has(mark))
                    .map(|(key, _)| *key)
                    .collect()
            } else {
                Vec::new()
            }
        };
        for key in close_at_end {
            if let Some(mark) = active.get(key).or_else(|| current.get(key)) {
                content.push_str(&mark_closing(mark, mode_of(&modes, key), span(Some(i))));
            }
            active.delete(key);
            modes.delete(key);
        }
        put(piece.index, format!("{leading}{content}"), true);
    }

    let mut rendered: Vec<String> = result.into_iter().map(|(_, text)| text).collect();
    if separator.is_empty() {
        let mut previous: Option<usize> = None;
        for i in 0..rendered.len() {
            if rendered[i].is_empty() {
                continue;
            }
            if let Some(p) = previous
                && rendered[i].starts_with('[')
                && let Some(before) = rendered[p].strip_suffix('!')
            {
                let slashes = before.len() - before.trim_end_matches('\\').len();
                if slashes % 2 == 0 {
                    rendered[p] = format!("{before}\\!");
                }
            }
            previous = Some(i);
        }
    }
    let markdown = rendered.join(separator);
    meter::charge(2 * markdown.len());
    if matches!(parent.kind(), Some(NodeKind::Paragraph { .. }))
        && test(&INDENTED_CODE_START, &markdown)
    {
        let first = pieces
            .iter()
            .find(|p| node_text(&p.node).is_none_or(|t| !js::is_blank(t)));
        if first.is_some_and(|p| !p.node.kind.marks().is_empty()) {
            let code = markdown.chars().next().map_or(0, u32::from);
            return format!("&#{code};{}", &markdown[1..]);
        }
    }
    markdown
}

// `renderNodeToMarkdown`: one node under `parent` at `index`.
fn render_node(node: &Node, parent: Parent<'_>, index: usize, context: Context<'_>) -> String {
    let kind = &node.kind;
    let me = Parent::Node(kind);
    let children = |content: &[Node], separator: &str, child_context: Context<'_>| {
        render_nodes(content, me, separator, child_context)
    };
    let previous = index.checked_sub(1).and_then(|i| parent.content().get(i));
    match kind {
        NodeKind::Text { text, marks } => encode_text(
            text,
            marks.as_deref().unwrap_or(&[]),
            parent,
            None,
            &mut OpenBrackets::new(context.labels),
        ),
        NodeKind::Paragraph {
            content: Some(content),
        } if content
            .first()
            .is_some_and(|node| matches!(node.kind, NodeKind::HardBreak { .. })) =>
        {
            // A break leading a paragraph reads back as nothing.
            let rest = content
                .iter()
                .skip_while(|node| matches!(node.kind, NodeKind::HardBreak { .. }))
                .cloned()
                .collect();
            let trimmed = Node::from(NodeKind::Paragraph {
                content: Some(rest),
            });
            render_node(&trimmed, parent, index, context)
        }
        NodeKind::Paragraph { content } => match content.as_deref() {
            None | Some([]) => {
                if previous.is_some_and(is_empty_paragraph) {
                    EMPTY_PARAGRAPH.to_string()
                } else {
                    String::new()
                }
            }
            Some(content) => {
                let markdown = escape_block_starts(&children(content, "", context));
                // An item escapes its own text, by how its list reads it.
                let in_item = matches!(
                    parent.kind(),
                    Some(NodeKind::ListItem { .. } | NodeKind::TaskItem { .. })
                );
                if in_item && index == 0 {
                    markdown
                } else {
                    // Only in an item does a list end a paragraph.
                    let markdown = escape_letters(&markdown, parent, index, context.lists, |at| {
                        at == 0 || in_item
                    });
                    escape_table_starts(&markdown, false)
                }
            }
        },
        NodeKind::Heading { attrs, content } => match content {
            None => String::new(),
            Some(content) => {
                let level_marks = "#".repeat(if attrs.level == 0 {
                    1
                } else {
                    usize::from(attrs.level)
                });
                let mut markdown = format!("{level_marks} {}", children(content, "", context));
                // The parser would drop a last `#` run as the heading's closing sequence.
                let body = markdown.trim_end_matches('#');
                if body.len() < markdown.len() && body.ends_with(js::is_ws) {
                    markdown.insert(body.len(), '\\');
                }
                markdown
            }
        },
        NodeKind::Blockquote { content } => match content {
            None => String::new(),
            Some(content) => render_quote(content, me, context),
        },
        NodeKind::Callout { attrs, content } => {
            let title = js::trim(&attrs.title);
            let header = if title.is_empty() {
                format!("> [!{}]", attrs.kind)
            } else {
                format!("> [!{}] {title}", attrs.kind)
            };
            let blocks = content.as_deref().unwrap_or(&[]);
            if blocks.iter().all(is_empty_paragraph) {
                header
            } else {
                format!("{header}\n{}", render_quote(blocks, me, context))
            }
        }
        NodeKind::Details { content, .. } => {
            let parts = content.as_deref().unwrap_or(&[]);
            let title = parts
                .first()
                .and_then(|s| s.kind.content())
                .map_or(&[][..], Vec::as_slice);
            let blocks = parts
                .get(1)
                .and_then(|c| c.kind.content())
                .map_or(&[][..], Vec::as_slice);
            let body = if blocks.iter().all(is_empty_paragraph) {
                String::new()
            } else {
                format!("{}\n\n", children(blocks, "\n\n", context))
            };
            format!(
                "<details>\n<summary>{}</summary>\n\n{body}</details>",
                children(title, "", context)
            )
        }
        NodeKind::BulletList { content } | NodeKind::TaskList { content } => {
            content.as_ref().map_or_else(String::new, |content| {
                children(content, "\n", context.nested())
            })
        }
        NodeKind::OrderedList { attrs, content } => {
            let start = attrs.as_ref().and_then(|a| a.start).unwrap_or(1);
            let marker = attrs.as_ref().and_then(|a| a.marker.as_deref());
            let delimiter = list_delimiter(parent, index, context.lists);
            let items = content.as_deref().unwrap_or(&[]).iter().enumerate();
            items
                .map(|(at, item)| {
                    let number = marker_at(marker, start + at as i64);
                    let prefix = format!("{number}{delimiter} ");
                    render_list_item(item, &prefix, true, context.nested())
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        NodeKind::ListItem { .. } => render_list_item(node, "- ", false, context),
        NodeKind::TaskItem { attrs, content } => {
            let Some(content) = content else {
                return String::new();
            };
            let prefix = if attrs.checked { "- [x] " } else { "- [ ] " };
            render_nested(content, me, prefix, context, false, true)
        }
        NodeKind::CodeBlock { attrs, content } => {
            let language = attrs.language.as_deref().unwrap_or("");
            let code = content
                .as_ref()
                .map_or_else(String::new, |content| children(content, "", context));
            if attrs.source {
                return match parent {
                    Parent::Doc(_) => without_review_start(code),
                    Parent::Node(_) => code,
                };
            }
            let fence = code_block_fence(&code, language);
            format!("{fence}{language}\n{code}\n{fence}")
        }
        NodeKind::BlockMath { attrs } => format!("$$\n{}\n$$", attrs.latex),
        NodeKind::HorizontalRule {} => "---".to_string(),
        NodeKind::FileEmbed { attrs } => {
            format!("![[{}]]", link_source(&attrs.src, attrs.name.as_deref()))
        }
        NodeKind::Table { content } => {
            render_table(content.as_deref().unwrap_or(&[]), me, index, context)
        }
        NodeKind::HardBreak { .. } => hard_break(parent, previous).to_string(),
        NodeKind::InlineMath { attrs, .. } => format!("${}$", attrs.latex),
        NodeKind::Wikilink { attrs, .. } => {
            format!("[[{}]]", link_source(&attrs.target, attrs.alias.as_deref()))
        }
        NodeKind::DetailsSummary { .. }
        | NodeKind::DetailsContent { .. }
        | NodeKind::TableRow { .. }
        | NodeKind::TableHeader { .. }
        | NodeKind::TableCell { .. }
        | NodeKind::Unknown => String::new(),
    }
}

// One item of a bullet or ordered list behind `prefix`.
fn render_list_item(item: &Node, prefix: &str, ordered: bool, context: Context<'_>) -> String {
    let NodeKind::ListItem {
        content: Some(content),
    } = &item.kind
    else {
        return String::new();
    };
    // A bullet item's lazy lines can end it (after a line holding `#`), so its
    // first block is indented. Ordered items keep lazy lines in the item.
    let me = Parent::Node(&item.kind);
    let output = render_nested(content, me, prefix, context, ordered, !ordered);
    // An empty first paragraph is written as `&nbsp;` when nested or followed by
    // another block: a lone `- ` line reads back as text and drops the item.
    // A heading goes on the marker line instead, where it reads back the same.
    let leading_empty = content.first().is_some_and(is_empty_paragraph);
    let heading = output
        .split_once('\n')
        .map(|(_, blocks)| js::trim_start(blocks))
        .filter(|blocks| {
            leading_empty
                && content
                    .get(1)
                    .is_some_and(|block| matches!(block.kind, NodeKind::Heading { .. }))
                && test(&HEADING_LINE, blocks)
        });
    if let Some(blocks) = heading {
        format!("{prefix}{blocks}")
    } else if leading_empty && (context.level > 1 || output != prefix) {
        format!("{prefix}{EMPTY_PARAGRAPH}{}", &output[prefix.len()..])
    } else if output == "- " {
        // A lone `- ` line reads back as text; a bare `-` stays an empty item.
        "-".to_string()
    } else {
        output
    }
}

// Trailing spaces at a line start make a blank line, and after a space they
// merge with it; a backslash break keeps both. Table cells turn `  \n` into `<br>`.
fn hard_break(parent: Parent<'_>, previous: Option<&Node>) -> &'static str {
    let after_space_or_line_start = previous.is_some_and(|node| match &node.kind {
        NodeKind::HardBreak { .. } => true,
        NodeKind::Text { text, .. } => text.ends_with([' ', '\t', '\n']),
        _ => false,
    });
    if after_space_or_line_start && !matches!(parent.kind(), Some(NodeKind::Table { .. })) {
        "\\\n"
    } else {
        "  \n"
    }
}

// Blockquote body: `> ` on each line, a bare `>` on blank ones.
fn render_quote(content: &[Node], me: Parent<'_>, context: Context<'_>) -> String {
    let lists = ListRun::default();
    let context = context.among(&lists);
    let quote = content
        .iter()
        .enumerate()
        .map(|(index, child)| {
            render_node(child, me, index, context)
                .split('\n')
                .map(|line| {
                    if js::is_blank(line) {
                        ">".to_string()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n>\n");
    meter::charge(2 * quote.len());
    quote
}

// Whether `block` needs a blank line before it in a list item: right under `previous`, a
// divider makes it a heading, and other blocks join it.
fn needs_blank_line(previous: &NodeKind, block: &NodeKind) -> bool {
    use NodeKind::{
        BlockMath, Blockquote, BulletList, Callout, FileEmbed, HorizontalRule, OrderedList,
        Paragraph, Table,
    };
    if is_source(previous) {
        return true;
    }
    if is_source(block) {
        let ends_text = matches!(previous, Paragraph { .. })
            && block
                .content()
                .and_then(|content| content.first())
                .and_then(node_text)
                .is_some_and(|text| test(&ENDS_TEXT, text));
        return !ends_text && !is_whole_block(previous);
    }
    match block {
        Paragraph { .. } => true,
        HorizontalRule {} => {
            matches!(
                previous,
                Paragraph { .. } | FileEmbed { .. } | BlockMath { .. }
            )
        }
        Blockquote { .. } | Callout { .. } => matches!(
            previous,
            Blockquote { .. } | Callout { .. } | OrderedList { .. }
        ),
        FileEmbed { .. } | Table { .. } => matches!(
            previous,
            Blockquote { .. } | Table { .. } | BulletList { .. } | OrderedList { .. }
        ),
        BlockMath { .. } => {
            matches!(
                previous,
                Blockquote { .. } | Table { .. } | BulletList { .. }
            )
        }
        // - Only a list from `1.` ends a quote's or a table's text.
        // - A lettered list right under a bullet item's text is part of it.
        // - A blank line and another delimiter keep two ordered lists apart.
        OrderedList { attrs, .. } => {
            let start = attrs.as_ref().and_then(|attrs| attrs.start).unwrap_or(1);
            let lettered = attrs.as_ref().is_some_and(|attrs| attrs.marker.is_some());
            match previous {
                Blockquote { .. } | Table { .. } => start != 1 || lettered,
                BulletList { content } => lettered && !ends_with_whole_block(content.as_deref()),
                OrderedList { .. } => true,
                _ => false,
            }
        }
        _ => false,
    }
}

// Whether the last of `items` ends with a block no line can continue.
fn ends_with_whole_block(items: Option<&[Node]>) -> bool {
    let blocks = items
        .and_then(<[Node]>::last)
        .and_then(|item| item.kind.content());
    blocks
        .and_then(|blocks| blocks.last())
        .is_some_and(|last| is_whole_block(&last.kind))
}

fn is_whole_block(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Heading { .. } | NodeKind::HorizontalRule {} => true,
        NodeKind::CodeBlock { .. } => !is_source(kind),
        _ => false,
    }
}

// `code` with a space before a comment block's marker that starts a line, which would make the
// text after it the page's comments.
fn without_review_start(code: String) -> String {
    if !code.contains(REVIEW_START) {
        return code;
    }
    format!("\n{code}")
        .replace(&format!("\n{REVIEW_START}"), &format!("\n {REVIEW_START}"))
        .split_off(1)
}

// Whether this is Markdown shown as code, as it is too much to show.
fn is_source(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::CodeBlock { attrs, .. } if attrs.source)
}

// `renderNestedMarkdownContent`: prefix on the first block, the rest indented.
fn render_nested(
    content: &[Node],
    me: Parent<'_>,
    prefix: &str,
    context: Context<'_>,
    align_to_prefix: bool,
    indent_main: bool,
) -> String {
    let indent = if align_to_prefix && column_width(INDENT) < column_width(prefix) {
        " ".repeat(column_width(prefix))
    } else {
        INDENT.to_string()
    };
    let main = content.first().map_or_else(String::new, |first| {
        let main = render_nodes(std::slice::from_ref(first), me, "", context);
        if !matches!(first.kind, NodeKind::Paragraph { .. }) {
            return main;
        }
        let in_task = matches!(me.kind(), Some(NodeKind::TaskItem { .. }));
        let main = escape_table_starts(&main, align_to_prefix || in_task);
        // - The marker line's text starts a list in a bullet item only.
        // - A lettered list that is all of a bullet item reads as text.
        let on_marker_line = !align_to_prefix && !in_task;
        let lines: Vec<&str> = main.split('\n').collect();
        if on_marker_line && content.len() == 1 && starts_item(&lines) == Some(true) {
            return main;
        }
        escape_letters(&main, me, 0, &ListRun::default(), |at| {
            at > 0 || on_marker_line
        })
    });
    let main = if indent_main {
        main.split('\n')
            .enumerate()
            .map(|(i, line)| {
                if i == 0 {
                    line.to_string()
                } else {
                    format!("{INDENT}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        // Such a line, not set in, would end the item.
        with_marker_lines(&main, |at, _, line| {
            (at > 0).then(|| format!("{indent}{line}"))
        })
    };
    let mut output = format!("{prefix}{main}");
    let mut previous = 0;
    let lists = ListRun::default();
    let context = context.among(&lists);
    for (index, child) in content.iter().enumerate().skip(1) {
        let rendered = render_node(child, me, index, context);
        // Reads back as nothing, and its indent would drift: an empty quote, or an empty
        // paragraph in an ordered item. Between bullet items the paragraph is kept.
        let empty_quote = rendered.chars().all(|c| c == '>' || js::is_ws(c));
        if (align_to_prefix && is_empty_paragraph(child))
            || (empty_quote && !is_empty_paragraph(child))
        {
            continue;
        }
        let indented = rendered
            .split('\n')
            .map(|line| format!("{indent}{line}"))
            .collect::<Vec<_>>()
            .join("\n");
        meter::charge(2 * indented.len());
        // A task's own text is one line to the reader, so a divider under it stays one.
        let under_task_text = previous == 0
            && matches!(me.kind(), Some(NodeKind::TaskItem { .. }))
            && matches!(child.kind, NodeKind::HorizontalRule {});
        let gap = if !under_task_text && needs_blank_line(&content[previous].kind, &child.kind) {
            "\n\n"
        } else {
            "\n"
        };
        previous = index;
        output.push_str(gap);
        output.push_str(&indented);
    }
    output
}

fn align_name(attrs: Option<&CellAttrs>) -> Option<&str> {
    attrs
        .and_then(|a| a.align.as_deref())
        .filter(|a| matches!(*a, "left" | "right" | "center"))
}

struct TableCellText<'a> {
    text: String,
    header: bool,
    align: Option<&'a str>,
}

// `renderTableToMarkdown`, then the width comment of `CanonicalTable`.
fn render_table(rows_in: &[Node], me: Parent<'_>, index: usize, context: Context<'_>) -> String {
    let mut rows: Vec<Vec<TableCellText<'_>>> = Vec::new();
    for row in rows_in {
        let mut cells = Vec::new();
        for cell in row.kind.content().map_or(&[][..], Vec::as_slice) {
            let raw = match cell.kind.content() {
                Some(blocks) if blocks.len() > 1 => blocks
                    .iter()
                    .map(|child| match child.kind.content() {
                        Some(inner) => render_nodes(inner, me, "", context),
                        None => render_node(child, me, index, context),
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                Some(blocks) => render_nodes(blocks, me, "", context),
                None => String::new(),
            };
            let joined = CELL_LINE_BREAK.replace_all(&raw, "<br>");
            let collapsed = collapse_whitespace(&joined);
            let (header, attrs) = match &cell.kind {
                NodeKind::TableHeader { attrs, .. } => (true, attrs.as_ref()),
                NodeKind::TableCell { attrs, .. } => (false, attrs.as_ref()),
                _ => (false, None),
            };
            cells.push(TableCellText {
                text: escape_cell_pipes(&collapsed),
                header,
                align: align_name(attrs),
            });
        }
        rows.push(cells);
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return String::new();
    }
    let mut widths = vec![0usize; columns];
    for row in &rows {
        for (i, width) in widths.iter_mut().enumerate() {
            let len = row.get(i).map_or(0, |c| js::utf16_len(&c.text));
            *width = (*width).max(len).max(3);
        }
    }
    // One long cell would pad each row to its length.
    let written: usize = rows
        .iter()
        .flatten()
        .map(|cell| js::utf16_len(&cell.text))
        .sum();
    if widths.iter().sum::<usize>() * rows.len() - written > MAX_TABLE_PADDING {
        widths.fill(0);
    }
    let pad = |text: &str, width: usize| {
        format!(
            "{text}{}",
            " ".repeat(width.saturating_sub(js::utf16_len(text)))
        )
    };
    let has_header = rows[0].iter().any(|c| c.header);
    let mut aligns: Vec<Option<&str>> = vec![None; columns];
    for row in &rows {
        for (i, align) in aligns.iter_mut().enumerate() {
            if align.is_none() {
                *align = row.get(i).and_then(|c| c.align);
            }
        }
    }
    let line = |texts: Vec<String>| format!("| {} |", texts.join(" | "));
    let mut out = Vec::new();
    out.push(line(
        (0..columns)
            .map(|i| {
                pad(
                    if has_header {
                        rows[0].get(i).map_or("", |c| c.text.as_str())
                    } else {
                        ""
                    },
                    widths[i],
                )
            })
            .collect(),
    ));
    out.push(line(
        widths
            .iter()
            .zip(&aligns)
            .map(|(width, align)| {
                let dashes = "-".repeat((*width).max(3));
                match *align {
                    Some("left") => format!(":{dashes}"),
                    Some("right") => format!("{dashes}:"),
                    Some("center") => format!(":{dashes}:"),
                    _ => dashes,
                }
            })
            .collect(),
    ));
    for row in rows.iter().skip(usize::from(has_header)) {
        out.push(line(
            (0..columns)
                .map(|i| pad(row.get(i).map_or("", |c| c.text.as_str()), widths[i]))
                .collect(),
        ));
    }
    let markdown = out.join("\n");

    let column_widths = first_row_widths(rows_in);
    if !column_widths
        .iter()
        .any(|w| w.is_some_and(|w| w != 0.0 && !w.is_nan()))
    {
        return markdown;
    }
    let values: Vec<String> = column_widths
        .iter()
        .map(|w| match w {
            Some(w) if *w != 0.0 && !w.is_nan() => round_width(*w),
            _ => "-".to_string(),
        })
        .collect();
    format!("<!-- column-widths: {} -->\n{markdown}", values.join(" "))
}

// `columnWidths`: one entry per spanned column of the first row.
fn first_row_widths(rows: &[Node]) -> Vec<Option<f64>> {
    let mut widths = Vec::new();
    let cells = rows
        .first()
        .and_then(|row| row.kind.content())
        .map_or(&[][..], Vec::as_slice);
    for cell in cells {
        let attrs = match &cell.kind {
            NodeKind::TableHeader { attrs, .. } | NodeKind::TableCell { attrs, .. } => {
                attrs.as_ref()
            }
            _ => None,
        };
        let span = attrs.and_then(|a| a.colspan).unwrap_or(1);
        for i in 0..span as usize {
            widths.push(
                attrs
                    .and_then(|a| a.colwidth.as_ref())
                    .and_then(|w| w.get(i).copied().flatten()),
            );
        }
    }
    widths
}

// U+001F and whitespace runs become one space, trimmed.
fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for c in text.chars() {
        if c == '\u{1F}' || js::is_ws(c) {
            in_ws = true;
        } else {
            if in_ws && !out.is_empty() {
                out.push(' ');
            }
            in_ws = false;
            out.push(c);
        }
    }
    out
}

// `|` escaped unless already escaped.
fn escape_cell_pipes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.push(c);
            if let Some(next) = chars
                .peek()
                .copied()
                .filter(|n| !matches!(n, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
            {
                out.push(next);
                chars.next();
            }
        } else if c == '|' {
            out.push_str("\\|");
        } else {
            out.push(c);
        }
    }
    out
}
