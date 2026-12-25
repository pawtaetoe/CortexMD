// marked's block loop (`Lexer.blockTokens`) and block tokenizers.

use std::rc::Rc;
use std::sync::LazyLock;

use super::extensions::{BlockStarts, starts_container};
use super::rules::{
    ANY_LINE, BLOCK_CODE, DEF, FENCES, HEADING, HR, HTML, LHEADING, LIST, NEWLINE, PARAGRAPH,
    TABLE, TABLE_DELIMITER, TEXT,
};
use super::table_header::HeaderCells;
use super::{Align, Cell, Kind, Lexer, LinkDef, SharedUses, Token, shared};
use crate::js::{self, Regex, captures, group, re, test};
use crate::meter;

// A table that needs more cells than this to fill its rows stays source, as a page of 100 KB
// can ask for hundreds of millions.
const MAX_FILLER_CELLS: usize = 100_000;

// `src.substring(n)` for a token raw that is a prefix of `src`.
pub(super) fn advance(src: &str, n: usize) -> &str {
    let mut n = n.min(src.len());
    while !src.is_char_boundary(n) {
        n += 1;
    }
    &src[n..]
}

pub(super) fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap_or("")
}

// Index of the first non-space character, as `str.search(/[^ ]/)`.
fn first_non_space(s: &str) -> Option<usize> {
    s.find(|c| c != ' ')
}

fn expand_tabs(line: &str, indent: usize) -> String {
    let mut column = indent;
    let mut expanded = String::with_capacity(line.len());
    for c in line.chars() {
        if c == '\t' {
            let added = 4 - (column % 4);
            expanded.push_str(&" ".repeat(added));
            column += added;
        } else {
            expanded.push(c);
            column += 1;
        }
    }
    expanded
}

// Leading spaces up to `max`, then `rest` must follow.
fn after_indent(line: &str, max: usize) -> Option<&str> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    (spaces <= max).then(|| &line[spaces..])
}

fn is_next_bullet(line: &str, max: usize) -> bool {
    let Some(rest) = after_indent(line, max) else {
        return false;
    };
    let after = if let Some(stripped) = rest.strip_prefix(['*', '+', '-']) {
        stripped
    } else {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 || digits > 9 {
            return false;
        }
        match rest[digits..].strip_prefix(['.', ')']) {
            Some(stripped) => stripped,
            None => return false,
        }
    };
    after.is_empty() || after.starts_with([' ', '\t'])
}

fn is_hr_line(line: &str, max: usize) -> bool {
    let Some(rest) = after_indent(line, max) else {
        return false;
    };
    let Some(marker) = rest.chars().next().filter(|c| matches!(c, '-' | '_' | '*')) else {
        return false;
    };
    let rest = rest.trim_end_matches('\n');
    let mut count = 0;
    for c in rest.chars() {
        if c == marker {
            count += 1;
        } else if c != ' ' {
            return false;
        }
    }
    count >= 3
}

// Whether a quote goes on or starts at `line`.
pub(super) fn is_quote_line(line: &str) -> bool {
    starts_after_indent(line, 3, &[">"])
}

fn starts_after_indent(line: &str, max: usize, prefixes: &[&str]) -> bool {
    after_indent(line, max).is_some_and(|rest| prefixes.iter().any(|p| rest.starts_with(p)))
}

fn is_html_begin(line: &str, max: usize) -> bool {
    let Some(rest) = after_indent(line, max) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix('<') else {
        return false;
    };
    if rest.starts_with("!--") {
        return true;
    }
    let mut chars = rest.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let tail = chars.as_str();
    let line_end = tail
        .find(['\r', '\u{2028}', '\u{2029}'])
        .unwrap_or(tail.len());
    tail[..line_end].contains('>')
}

// How far one block pass over a source is.
pub(super) struct BlockPass<'a> {
    source: &'a str,
    src: &'a str,
    starts: BlockStarts<'a>,
    last_paragraph_clipped: bool,
    // How much the last container took of what comes after the source.
    taken: usize,
}

impl<'a> BlockPass<'a> {
    pub(super) fn new(source: &'a str, last_paragraph_clipped: bool) -> Self {
        Self {
            source,
            src: source,
            starts: BlockStarts::new(source),
            last_paragraph_clipped,
            taken: 0,
        }
    }

    // How many bytes of the source are still to be read.
    pub(super) fn left(&self) -> usize {
        self.src.len()
    }

    fn add_container(&mut self, token: Token, tokens: &mut Vec<Token>) {
        self.taken = token.raw.len().saturating_sub(self.src.len());
        self.src = advance(self.src, token.raw.len());
        tokens.push(token);
    }
}

// `src` and the unquoted lines after it as a code block, which keeps as written what is too
// much to show.
fn source_block(src: &str, lazy: &str) -> Token {
    let raw = if lazy.is_empty() {
        src.to_string()
    } else {
        format!("{src}\n{lazy}")
    };
    let mut token = Token::new(Kind::Code, raw);
    token.text = js::trim_end(&token.raw).to_string();
    token.source = true;
    token
}

// The lines of `text` up to the first unquoted one after a quoted one.
fn quoted_part(text: &str) -> &str {
    let mut quoted = false;
    let mut end = 0;
    for line in text.split('\n') {
        let is_quoted = is_quote_line(line);
        if quoted && !is_quoted {
            return &text[..end - 1];
        }
        quoted |= is_quoted;
        end += line.len() + 1;
    }
    text
}

static LIST_ITEMS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
    let item = |bull: &str| re(&format!(r"^( {{0,3}}{bull})((?:[\t ][^\n]*)?(?:\n|$))"));
    [
        item(r"\*"),
        item(r"\+"),
        item(r"\-"),
        item(r"[0-9]{1,9}\."),
        item(r"[0-9]{1,9}\)"),
    ]
});
static SETEXT_IN_QUOTE: LazyLock<Regex> = LazyLock::new(|| re(r"\n {0,3}((?:=+|-+) *)(?=\n|$)"));
static QUOTE_MARKER: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^ {0,3}>[ \t]?"));
static INDENT_CODE_COMPENSATION: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^([{}]+)(?:```)", js::WS)));

fn is_task_text(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('[') else {
        return false;
    };
    let Some(rest) = rest
        .strip_prefix([' ', 'x', 'X'])
        .and_then(|r| r.strip_prefix(']'))
    else {
        return false;
    };
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    spaces > 0 && rest[spaces..].chars().next().is_some_and(|c| !js::is_ws(c))
}

fn strip_task_box(text: &str) -> String {
    let Some(rest) = text.strip_prefix('[') else {
        return text.to_string();
    };
    let Some(rest) = rest
        .strip_prefix([' ', 'x', 'X'])
        .and_then(|r| r.strip_prefix(']'))
    else {
        return text.to_string();
    };
    let trimmed = rest.trim_start_matches(' ');
    if trimmed.len() == rest.len() {
        text.to_string()
    } else {
        trimmed.to_string()
    }
}

fn task_checkbox(raw: &str) -> Option<&str> {
    raw.match_indices('[').find_map(|(at, _)| {
        let candidate = raw.get(at..at + 3)?;
        let mut chars = candidate.chars().skip(1);
        (matches!(chars.next(), Some(' ' | 'x' | 'X')) && chars.next() == Some(']'))
            .then_some(candidate)
    })
}

fn ends_with_blank_line(raw: &str) -> bool {
    let trimmed = raw.trim_end_matches([' ', '\t']);
    let Some(before) = trimmed.strip_suffix('\n') else {
        return false;
    };
    before.trim_end_matches([' ', '\t']).ends_with('\n')
}

// `^ {1,4}| {0,3}\t` removed at each line start.
fn remove_code_indent(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            if spaces > 0 {
                &line[spaces.min(4)..]
            } else if let Some(rest) = line.strip_prefix('\t') {
                rest
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn remove_escapes(text: &str) -> String {
    super::rules::ANY_PUNCTUATION
        .replace_all(text, "$1")
        .into_owned()
}

fn indent_code_compensation(raw: &str, text: &str) -> String {
    let Some(caps) = captures(&INDENT_CODE_COMPENSATION, raw) else {
        return text.to_string();
    };
    let indent = js::utf16_len(group(&caps, 1).unwrap_or(""));
    text.split('\n')
        .map(|node| {
            let leading = node.len() - js::trim_start(node).len();
            if leading == 0 {
                return node;
            }
            if js::utf16_len(&node[..leading]) >= indent {
                &node[js::byte_at_utf16(node, indent)..]
            } else {
                node
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// marked's `splitCells`.
pub(super) fn split_cells(row: &str, count: Option<usize>) -> Vec<String> {
    let mut spaced = String::with_capacity(row.len() + 8);
    let mut backslashes = 0;
    for c in row.chars() {
        if c == '|' {
            if backslashes % 2 == 1 {
                spaced.push('|');
            } else {
                spaced.push_str(" |");
            }
        } else {
            spaced.push(c);
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
    }
    let mut cells: Vec<String> = spaced.split(" |").map(str::to_string).collect();
    if cells.first().is_some_and(|c| js::is_blank(c)) {
        cells.remove(0);
    }
    if cells.last().is_some_and(|c| js::is_blank(c)) {
        cells.pop();
    }
    if let Some(count) = count {
        cells.resize(count, String::new());
    }
    cells
        .into_iter()
        .map(|cell| js::trim(&cell).replace("\\|", "|"))
        .collect()
}

// Whether `header` over `delimiter` starts a table, which takes as many cells in both.
pub(crate) fn opens_table(header: &str, delimiter: &str) -> bool {
    table_columns(delimiter).is_some_and(|columns| HeaderCells::new(header).has(0, columns))
}

// How many columns a table's delimiter row has; `None` for any other line.
pub(super) fn table_columns(line: &str) -> Option<usize> {
    if !line.contains(['|', ':']) || !test(&TABLE_DELIMITER, line) {
        return None;
    }
    Some(
        line.split(['|', ':', ' '])
            .filter(|run| !run.is_empty())
            .count(),
    )
}

// `^ *-+: *$` right, `^ *:-+: *$` center, `^ *:-+ *$` left.
fn align_of(cell: &str) -> Option<Align> {
    let inner = cell.trim_matches(' ');
    let dashes = |s: &str| !s.is_empty() && s.chars().all(|c| c == '-');
    match (inner.strip_prefix(':'), inner.strip_suffix(':')) {
        (Some(rest), _) if rest.strip_suffix(':').is_some_and(dashes) => Some(Align::Center),
        (Some(rest), _) if dashes(rest) => Some(Align::Left),
        (None, Some(rest)) if dashes(rest) => Some(Align::Right),
        _ => None,
    }
}

impl Lexer {
    pub(crate) fn block_tokens(
        &mut self,
        source: &str,
        tokens: &mut Vec<Token>,
        last_paragraph_clipped: bool,
    ) {
        self.block_tokens_before(source, tokens, last_paragraph_clipped, "");
    }

    // `block_tokens` of a quote's text, with the unquoted lines after it that a quote or list
    // ending the text may take in. Returns how much of `\n{lazy}` one did.
    fn block_tokens_before(
        &mut self,
        source: &str,
        tokens: &mut Vec<Token>,
        last_paragraph_clipped: bool,
        lazy: &str,
    ) -> usize {
        // A copy of the text of what it is in, and what that holds of it.
        meter::charge(2 * source.len());
        let mut pass = BlockPass::new(source, last_paragraph_clipped);
        self.depth += 1;
        let only_first = std::mem::take(&mut self.only_first);
        while !(only_first && !tokens.is_empty()) && self.next_block(&mut pass, tokens, lazy) {}
        self.depth -= 1;
        self.top = true;
        pass.taken
    }

    // Reads the block `pass` is at, which may go on with the last of `tokens`. False at the end.
    pub(super) fn next_block(
        &mut self,
        pass: &mut BlockPass<'_>,
        tokens: &mut Vec<Token>,
        lazy: &str,
    ) -> bool {
        let src = pass.src;
        if src.is_empty() {
            return false;
        }
        let containers = !self.too_deep();
        // Containers recurse here, so the big leaf frames stay off the stack.
        if containers
            && self.use_extensions
            && let Some(token) = self.block_extension(src, &mut pass.starts, lazy)
        {
            pass.add_container(*token, tokens);
            return true;
        }
        if self.leading_leaf_block(&mut pass.src, tokens) {
            return true;
        }
        if containers && let Some(token) = self.container_block(src, &mut pass.starts, lazy) {
            pass.add_container(*token, tokens);
            return true;
        }
        if !containers && self.use_extensions && starts_container(src, &mut pass.starts) {
            pass.add_container(source_block(src, lazy), tokens);
            return true;
        }
        // marked throws where none is found; every non-empty source matches `text` or `space`.
        self.trailing_leaf_block(pass, tokens)
    }

    #[inline(never)]
    fn container_block(
        &mut self,
        src: &str,
        starts: &mut BlockStarts,
        lazy: &str,
    ) -> Option<Box<Token>> {
        match starts.quote(src, lazy) {
            Some(whole) => Some(self.blockquote(whole)),
            None => self.list(src, lazy),
        }
    }

    // Space, indented code, fences, heading and hr, in marked's order.
    #[inline(never)]
    fn leading_leaf_block(&mut self, src: &mut &str, tokens: &mut Vec<Token>) -> bool {
        if let Some(token) = Self::space(src) {
            *src = advance(src, token.raw.len());
            match tokens.last_mut() {
                Some(last) if token.raw.len() == 1 => last.raw.push('\n'),
                _ => tokens.push(token),
            }
            return true;
        }

        if let Some(token) = Self::code(src) {
            *src = advance(src, token.raw.len());
            match tokens.last_mut() {
                Some(last) if matches!(last.kind, Kind::Paragraph | Kind::Text) => {
                    self.continue_text(last, &token.raw, &token.text);
                }
                // Links in it are read as links elsewhere, which a fence would end.
                _ if !Self::wikilinks(&token.raw).is_empty() => {
                    tokens.push(source_block(&token.raw, ""));
                }
                _ => tokens.push(token),
            }
            return true;
        }

        let Some(token) = Self::fences(src)
            .or_else(|| self.heading(src))
            .or_else(|| Self::hr(src))
        else {
            return false;
        };
        *src = advance(src, token.raw.len());
        tokens.push(token);
        true
    }

    // Adds lines to the paragraph or text `last`, whose inline tokens the last queue entry fills.
    fn continue_text(&mut self, last: &mut Token, raw: &str, text: &str) {
        if !last.raw.ends_with('\n') {
            last.raw.push('\n');
        }
        last.raw.push_str(raw);
        last.text.push('\n');
        last.text.push_str(text);
        if let Some((queued, tokens)) = self.queue.last_mut() {
            if Rc::ptr_eq(tokens, &last.tokens) {
                queued.push('\n');
                queued.push_str(text);
            } else {
                queued.clone_from(&last.text);
            }
        }
    }

    // Html, def, table, setext heading, paragraph and text, in marked's order.
    #[inline(never)]
    fn trailing_leaf_block(&mut self, pass: &mut BlockPass<'_>, tokens: &mut Vec<Token>) -> bool {
        let BlockPass {
            source,
            src,
            starts,
            last_paragraph_clipped,
            ..
        } = pass;
        if let Some(token) = Self::html(src) {
            *src = advance(src, token.raw.len());
            tokens.push(token);
            return true;
        }
        if let Some((mut token, tag)) = Self::def(src) {
            *src = advance(src, token.raw.len());
            match tokens.last_mut() {
                Some(last) if matches!(last.kind, Kind::Paragraph | Kind::Text) => {
                    self.continue_text(last, &token.raw, &token.raw);
                }
                // A one-word footnote, which `[^1]` does not link to.
                _ if tag.starts_with('^') => tokens.push(token),
                _ => {
                    let link = self.links.entry(tag).or_insert_with(|| LinkDef {
                        href: token.href.clone(),
                        title: token.title.clone(),
                        uses: SharedUses::default(),
                    });
                    // Another address under the same label is never referred to.
                    if link.href == token.href && link.title == token.title {
                        token.uses = Some(link.uses.clone());
                    }
                    tokens.push(token);
                }
            }
            return true;
        }
        if let Some(token) = starts
            .opens_table(src)
            .then(|| self.builtin_table(src))
            .flatten()
            .or_else(|| starts.try_lheading(src, || self.lheading(src)))
        {
            *src = advance(src, token.raw.len());
            tokens.push(token);
            return true;
        }

        // Top-level paragraph, cut where an extension could start.
        let mut cut = *src;
        if self.use_extensions
            && let Some(first) = src.chars().next()
            && let Some(index) = starts.first(
                source.len() - src.len() + first.len_utf8(),
                first.len_utf16() == 2,
            )
        {
            cut = &src[..first.len_utf8() + index];
        }
        if self.top
            && let Some(token) = self.paragraph(cut)
        {
            match tokens.last_mut() {
                Some(last) if *last_paragraph_clipped && last.kind == Kind::Paragraph => {
                    self.queue.pop();
                    self.continue_text(last, &token.raw, &token.text);
                }
                _ => tokens.push(token.clone()),
            }
            *last_paragraph_clipped = cut.len() != src.len();
            *src = advance(src, token.raw.len());
            return true;
        }

        let Some(token) = self.text(src) else {
            return false;
        };
        *src = advance(src, token.raw.len());
        match tokens.last_mut() {
            Some(last) if last.kind == Kind::Text => {
                self.queue.pop();
                self.continue_text(last, &token.raw, &token.text);
            }
            _ => tokens.push(token),
        }
        true
    }

    fn space(src: &str) -> Option<Token> {
        let caps = captures(&NEWLINE, src)?;
        let raw = group(&caps, 0)?;
        (!raw.is_empty()).then(|| Token::new(Kind::Space, raw))
    }

    fn code(src: &str) -> Option<Token> {
        let caps = captures(&BLOCK_CODE, src)?;
        let raw = group(&caps, 0)?;
        let text = remove_code_indent(raw);
        let mut token = Token::new(Kind::Code, raw);
        token.text = js::rtrim_char(&text, '\n').to_string();
        Some(token)
    }

    fn fences(src: &str) -> Option<Token> {
        let caps = captures(&FENCES, src)?;
        let raw = group(&caps, 0)?;
        let mut token = Token::new(Kind::Code, raw);
        token.text = indent_code_compensation(raw, group(&caps, 3).unwrap_or(""));
        let lang = group(&caps, 2).unwrap_or("");
        token.lang = (!lang.is_empty()).then(|| remove_escapes(js::trim(lang)));
        Some(token)
    }

    fn heading(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&HEADING, src)?;
        let mut text = js::trim(group(&caps, 2).unwrap_or("")).to_string();
        if text.ends_with('#') {
            let trimmed = js::rtrim_char(&text, '#');
            if trimmed.is_empty() || trimmed.ends_with(' ') {
                text = js::trim(trimmed).to_string();
            }
        }
        let mut token = Token::new(Kind::Heading, group(&caps, 0)?);
        token.depth = group(&caps, 1)?.len();
        token.tokens = self.queue_inline(&text);
        token.text = text;
        Some(token)
    }

    fn hr(src: &str) -> Option<Token> {
        let caps = captures(&HR, src)?;
        Some(Token::new(Kind::Hr, js::rtrim_char(group(&caps, 0)?, '\n')))
    }

    // As marked, but a line is read once however many quotes it goes on in, and `raw` is the
    // quote's own source: marked puts markers and text there twice for such lines.
    fn blockquote(&mut self, whole: &str) -> Box<Token> {
        let mut tokens = Vec::new();
        let mut start = 0;
        let mut end = 0;
        while start < whole.len() {
            let part = quoted_part(&whole[start..]);
            end = start + part.len();
            let lazy = whole.get(end + 1..).unwrap_or("");
            let text = SETEXT_IN_QUOTE.replace_all(part, "\n    $1");
            let text = QUOTE_MARKER.replace_all(&text, "");

            let top = self.top;
            self.top = true;
            end += self.block_tokens_before(&text, &mut tokens, true, lazy);
            self.top = top;

            start = end + 1;
            match tokens.last() {
                None => break,
                Some(last) if matches!(last.kind, Kind::Code | Kind::Blockquote) => break,
                // A list only our extension reads ends the quote.
                Some(last) if last.kind == Kind::List => {
                    if !test(&LIST, &last.raw) {
                        break;
                    }
                    start = end;
                }
                _ => {}
            }
        }
        let mut token = Token::new(Kind::Blockquote, &whole[..end]);
        token.tokens = shared(tokens);
        Box::new(token)
    }

    pub(super) fn list(&mut self, src: &str, lazy: &str) -> Option<Box<Token>> {
        let mut list = Self::split_list(src)?;
        if !lazy.is_empty() && list.raw.len() == src.len() {
            return self.list(&format!("{src}\n{lazy}"), "");
        }
        self.fill_list(&mut list);
        Some(list)
    }

    // A list whose items are not lexed yet.
    #[inline(never)]
    fn split_list(src: &str) -> Option<Box<Token>> {
        let caps = captures(&LIST, src)?;
        let bull = js::trim(group(&caps, 1)?).to_string();
        let ordered = bull.chars().count() > 1;
        let mut list = Token::new(Kind::List, "");
        list.ordered = ordered;
        list.start = if ordered {
            bull[..bull.len() - 1].parse().ok()
        } else {
            None
        };

        let item_regex = &LIST_ITEMS[match bull.as_str() {
            "*" => 0,
            "+" => 1,
            "-" => 2,
            _ if bull.ends_with('.') => 3,
            _ => 4,
        }];
        let mut src = src;
        let mut ends_blank = false;
        while !src.is_empty() {
            let mut end_early = false;
            let Some(caps) = captures(item_regex, src) else {
                break;
            };
            if test(&HR, src) {
                break;
            }
            let mut raw = group(&caps, 0)?.to_string();
            let marker = group(&caps, 1)?;
            src = advance(src, raw.len());

            let mut line = expand_tabs(first_line(group(&caps, 2).unwrap_or("")), marker.len());
            let mut next_line = first_line(src).to_string();
            let mut blank_line = js::is_blank(&line);
            let mut item_contents = String::new();
            let indent;
            if blank_line {
                indent = marker.len() + 1;
            } else {
                let first = first_non_space(&line).unwrap_or(0);
                let first = if first > 4 { 1 } else { first };
                item_contents = line[first..].to_string();
                indent = first + marker.len();
            }

            if blank_line && next_line.chars().all(|c| c == ' ' || c == '\t') {
                raw.push_str(&next_line);
                raw.push('\n');
                src = advance(src, next_line.len() + 1);
                end_early = true;
            }

            if !end_early {
                let max = 3.min(indent.saturating_sub(1));
                while !src.is_empty() {
                    let raw_line = first_line(src).to_string();
                    next_line = raw_line.clone();
                    let without_tabs = next_line.replace('\t', "    ");

                    if starts_after_indent(&next_line, max, &["```", "~~~"])
                        || starts_after_indent(&next_line, max, &["#"])
                        || is_html_begin(&next_line, max)
                        || starts_after_indent(&next_line, max, &[">"])
                        || is_next_bullet(&next_line, max)
                        || is_hr_line(&next_line, max)
                    {
                        break;
                    }

                    if first_non_space(&without_tabs).is_some_and(|i| i >= indent)
                        || js::is_blank(&next_line)
                    {
                        item_contents.push('\n');
                        item_contents
                            .push_str(&without_tabs[js::byte_at_utf16(&without_tabs, indent)..]);
                    } else {
                        if blank_line {
                            break;
                        }
                        let line_without_tabs = line.replace('\t', "    ");
                        if first_non_space(&line_without_tabs).is_some_and(|i| i >= 4)
                            || starts_after_indent(&line, max, &["```", "~~~"])
                            || starts_after_indent(&line, max, &["#"])
                            || is_hr_line(&line, max)
                        {
                            break;
                        }
                        item_contents.push('\n');
                        item_contents.push_str(&next_line);
                    }

                    blank_line = js::is_blank(&next_line);
                    raw.push_str(&raw_line);
                    raw.push('\n');
                    src = advance(src, raw_line.len() + 1);
                    line = without_tabs[js::byte_at_utf16(&without_tabs, indent)..].to_string();
                }
            }

            if !list.loose {
                if ends_blank {
                    list.loose = true;
                } else if ends_with_blank_line(&raw) {
                    ends_blank = true;
                }
            }

            let mut item = Token::new(Kind::ListItem, raw.clone());
            item.task = is_task_text(&item_contents);
            item.text = item_contents;
            list.items.push(item);
            list.raw.push_str(&raw);
        }

        let last = list.items.last_mut()?;
        last.raw = js::trim_end(&last.raw).to_string();
        last.text = js::trim_end(&last.text).to_string();
        list.raw = js::trim_end(&list.raw).to_string();
        Some(Box::new(list))
    }

    fn fill_list(&mut self, list: &mut Token) {
        list.depth = self.depth;
        let rebuilt = self.rereads && list.is_mixed();
        for index in 0..list.items.len() {
            if rebuilt && list.items[index].is_task_item() {
                continue;
            }
            self.top = false;
            let item_text = std::mem::take(&mut list.items[index].text);
            let mut item_tokens = Vec::new();
            self.block_tokens(&item_text, &mut item_tokens, false);
            list.items[index].text = item_text;
            self.finish_item(list, index, item_tokens);
        }

        if list.loose {
            for item in &mut list.items {
                item.loose = true;
                // The list all tokens without any share may be in use, by a reread of one of them.
                if item.tokens.borrow().is_empty() {
                    continue;
                }
                for token in item.tokens.borrow_mut().iter_mut() {
                    if token.kind == Kind::Text {
                        token.kind = Kind::Paragraph;
                    }
                }
            }
        }
    }

    #[inline(never)]
    fn finish_item(&mut self, list: &mut Token, index: usize, mut item_tokens: Vec<Token>) {
        let loose = list.loose;
        let item = &mut list.items[index];
        if item.task {
            item.text = strip_task_box(&item.text);
            if let Some(first) = item_tokens.first_mut()
                && matches!(first.kind, Kind::Text | Kind::Paragraph)
            {
                first.raw = strip_task_box(&first.raw);
                first.text = strip_task_box(&first.text);
                if let Some(entry) = self
                    .queue
                    .iter_mut()
                    .rev()
                    .find(|(src, _)| is_task_text(src))
                {
                    entry.0 = strip_task_box(&entry.0);
                }
            }
            if let Some(checkbox_raw) = task_checkbox(&item.raw) {
                let mut checkbox = Token::new(Kind::Checkbox, format!("{checkbox_raw} "));
                checkbox.checked = Some(checkbox_raw != "[ ]");
                item.checked = checkbox.checked;
                if loose {
                    match item_tokens.first_mut() {
                        Some(first) if matches!(first.kind, Kind::Paragraph | Kind::Text) => {
                            first.raw = format!("{}{}", checkbox.raw, first.raw);
                            first.text = format!("{}{}", checkbox.raw, first.text);
                            first.lead_with(checkbox);
                        }
                        _ => {
                            let mut paragraph = Token::new(Kind::Paragraph, checkbox.raw.clone());
                            paragraph.text = checkbox.raw.clone();
                            paragraph.tokens = shared(vec![checkbox]);
                            item_tokens.insert(0, paragraph);
                        }
                    }
                } else {
                    item_tokens.insert(0, checkbox);
                }
            }
        }
        let parted = !loose
            && item_tokens
                .iter()
                .any(|t| t.kind == Kind::Space && test(&ANY_LINE, &t.raw));
        item.tokens = shared(item_tokens);
        list.loose = loose || parted;
    }

    fn html(src: &str) -> Option<Token> {
        let caps = captures(&HTML, src)?;
        let raw = group(&caps, 0)?;
        let mut token = Token::new(Kind::Html, raw);
        token.block = true;
        token.text = raw.to_string();
        Some(token)
    }

    fn def(src: &str) -> Option<(Token, String)> {
        let caps = captures(&DEF, src)?;
        let label = group(&caps, 1)?;
        let tag = collapse_ws(&label.to_lowercase());
        let mut token = Token::new(Kind::Def, group(&caps, 0)?);
        token.href = group(&caps, 2)
            .map(|href| {
                let unwrapped = href
                    .strip_prefix('<')
                    .and_then(|h| h.strip_suffix('>'))
                    .filter(|h| !h.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
                    .unwrap_or(href);
                remove_escapes(unwrapped)
            })
            .unwrap_or_default();
        token.title = group(&caps, 3).map(|title| {
            let inner = &title[1..title.len() - 1];
            remove_escapes(inner)
        });
        Some((token, tag))
    }

    pub(super) fn builtin_table(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&TABLE, src)?;
        let delimiter = group(&caps, 2)?;
        if !delimiter.contains([':', '|']) {
            return None;
        }
        let mut headers = split_cells(group(&caps, 1)?, None);
        let stripped = delimiter.strip_prefix('|').unwrap_or(delimiter);
        let stripped = match stripped.trim_end_matches(' ').strip_suffix('|') {
            Some(rest) => rest,
            None => stripped,
        };
        let aligns: Vec<&str> = stripped.split('|').collect();
        let rows: Vec<String> = match group(&caps, 3) {
            Some(rows) if !js::is_blank(rows) => {
                // `.replace(/\n[ \t]*$/, '')`.
                let body = rows
                    .trim_end_matches([' ', '\t'])
                    .strip_suffix('\n')
                    .unwrap_or(rows);
                body.split('\n').map(str::to_string).collect()
            }
            _ => Vec::new(),
        };
        if headers.len() != aligns.len() {
            return None;
        }

        let mut token = Token::new(Kind::Table, group(&caps, 0)?);
        token.align = aligns.iter().map(|a| align_of(a)).collect();
        // GFM drops cells past the header's; they get columns of their own, so none is lost.
        let mut columns = headers.len();
        let mut written = 0;
        for row in &rows {
            let cells = split_cells(row, None);
            let last = cells.iter().rposition(|cell| !cell.is_empty());
            columns = columns.max(last.map_or(0, |last| last + 1));
            written += cells.len();
        }
        if (columns * rows.len()).saturating_sub(written) > MAX_FILLER_CELLS {
            return Some(source_block(group(&caps, 0)?, ""));
        }
        headers.resize(columns, String::new());
        token.align.resize(columns, None);
        for header in &headers {
            token.header.push(Cell {
                tokens: self.queue_inline(header),
            });
        }
        for row in rows {
            let cells = split_cells(&row, Some(headers.len()));
            token.rows.push(
                cells
                    .iter()
                    .map(|cell| Cell {
                        tokens: self.queue_inline(cell),
                    })
                    .collect(),
            );
        }
        Some(token)
    }

    fn lheading(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&LHEADING, src)?;
        let text = js::trim(group(&caps, 1)?).to_string();
        let mut token = Token::new(Kind::Heading, group(&caps, 0)?);
        token.depth = if group(&caps, 2)?.starts_with('=') {
            1
        } else {
            2
        };
        token.tokens = self.queue_inline(&text);
        token.text = text;
        Some(token)
    }

    fn paragraph(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&PARAGRAPH, src)?;
        let body = group(&caps, 1)?;
        let text = body.strip_suffix('\n').unwrap_or(body).to_string();
        let mut token = Token::new(Kind::Paragraph, group(&caps, 0)?);
        token.tokens = self.queue_inline(&text);
        token.text = text;
        Some(token)
    }

    fn text(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&TEXT, src)?;
        let raw = group(&caps, 0)?;
        let mut token = Token::new(Kind::Text, raw);
        token.text = raw.to_string();
        token.tokens = self.queue_inline(raw);
        Some(token)
    }
}

// `str.replace(/\s+/g, ' ')`.
pub(super) fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for c in text.chars() {
        if js::is_ws(c) {
            if !in_ws {
                out.push(' ');
            }
            in_ws = true;
        } else {
            out.push(c);
            in_ws = false;
        }
    }
    out
}
