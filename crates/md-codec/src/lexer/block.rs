// marked's block loop (`Lexer.blockTokens`) and block tokenizers.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::extensions::{BlockStarts, escape_table_cell_pipes};
use super::rules::{
    ANY_LINE, BLOCK_CODE, BLOCKQUOTE, DEF, FENCES, HEADING, HR, HTML, LHEADING, LIST, NEWLINE,
    PARAGRAPH, TABLE, TABLE_DELIMITER, TEXT,
};
use super::{Align, Cell, Kind, Lexer, LinkDef, SharedUses, Token, shared};
use crate::js::{self, captures, group, re, test};

// `src.substring(n)` for a token raw that is a prefix of `src`.
pub(super) fn advance(src: &str, n: usize) -> &str {
    let mut n = n.min(src.len());
    while !src.is_char_boundary(n) {
        n += 1;
    }
    &src[n..]
}

// `s.substring(0, s.length - n)`, kept on a char boundary.
fn cut_end(s: &str, n: usize) -> &str {
    let mut end = s.len().saturating_sub(n);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn first_line(s: &str) -> &str {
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
    table_columns(delimiter).is_some_and(|columns| {
        !js::is_blank(header) && {
            let cells = |row: &str| split_cells(row, None).len();
            cells(header) == columns || cells(&escape_table_cell_pipes(header)) == columns
        }
    })
}

pub(super) fn starts_with_table(src: &str) -> bool {
    let mut lines = src.split('\n');
    lines
        .next()
        .zip(lines.next())
        .is_some_and(|(header, delimiter)| opens_table(header, delimiter))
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
        mut last_paragraph_clipped: bool,
    ) {
        let mut starts = BlockStarts::new(source);
        let mut src = source;
        self.depth += 1;
        let containers = !self.too_deep();
        // Containers recurse here, so the big leaf frames stay off the stack.
        while !src.is_empty() {
            if containers && self.use_extensions && self.extension_block(&mut src, tokens) {
                continue;
            }
            if self.leading_leaf_block(&mut src, tokens) {
                continue;
            }
            if containers && self.container_block(&mut src, tokens) {
                continue;
            }
            if self.trailing_leaf_block(
                source,
                &mut src,
                tokens,
                &mut starts,
                &mut last_paragraph_clipped,
            ) {
                continue;
            }
            // marked throws here; every non-empty source matches `text` or `space`.
            break;
        }
        self.depth -= 1;
        self.top = true;
    }

    #[inline(never)]
    fn extension_block(&mut self, src: &mut &str, tokens: &mut Vec<Token>) -> bool {
        let Some(token) = self.block_extension(src) else {
            return false;
        };
        *src = advance(src, token.raw.len());
        tokens.push(token);
        true
    }

    #[inline(never)]
    fn container_block(&mut self, src: &mut &str, tokens: &mut Vec<Token>) -> bool {
        let Some(token) = self.blockquote(src).or_else(|| self.list(src)) else {
            return false;
        };
        *src = advance(src, token.raw.len());
        tokens.push(token);
        true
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
                    if !last.raw.ends_with('\n') {
                        last.raw.push('\n');
                    }
                    last.raw.push_str(&token.raw);
                    last.text.push('\n');
                    last.text.push_str(&token.text);
                    if let Some(entry) = self.queue.last_mut() {
                        entry.0 = last.text.clone();
                    }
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

    // Html, def, table, setext heading, paragraph and text, in marked's order.
    #[inline(never)]
    fn trailing_leaf_block(
        &mut self,
        source: &str,
        src: &mut &str,
        tokens: &mut Vec<Token>,
        starts: &mut BlockStarts,
        last_paragraph_clipped: &mut bool,
    ) -> bool {
        if let Some(token) = Self::html(src) {
            *src = advance(src, token.raw.len());
            tokens.push(token);
            return true;
        }
        if let Some((mut token, tag)) = Self::def(src) {
            *src = advance(src, token.raw.len());
            match tokens.last_mut() {
                Some(last) if matches!(last.kind, Kind::Paragraph | Kind::Text) => {
                    if !last.raw.ends_with('\n') {
                        last.raw.push('\n');
                    }
                    last.raw.push_str(&token.raw);
                    last.text.push('\n');
                    last.text.push_str(&token.raw);
                    if let Some(entry) = self.queue.last_mut() {
                        entry.0 = last.text.clone();
                    }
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
                        token.uses = link.uses.clone();
                    }
                    tokens.push(token);
                }
            }
            return true;
        }
        if let Some(token) = self.builtin_table(src).or_else(|| self.lheading(src)) {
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
                    if !last.raw.ends_with('\n') {
                        last.raw.push('\n');
                    }
                    last.raw.push_str(&token.raw);
                    last.text.push('\n');
                    last.text.push_str(&token.text);
                    self.queue.pop();
                    if let Some(entry) = self.queue.last_mut() {
                        entry.0 = last.text.clone();
                    }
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
                if !last.raw.ends_with('\n') {
                    last.raw.push('\n');
                }
                last.raw.push_str(&token.raw);
                last.text.push('\n');
                last.text.push_str(&token.text);
                self.queue.pop();
                if let Some(entry) = self.queue.last_mut() {
                    entry.0 = last.text.clone();
                }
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

    pub(super) fn blockquote(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&BLOCKQUOTE, src)?;
        let whole = js::rtrim_char(group(&caps, 0)?, '\n');
        let mut lines: Vec<String> = whole.split('\n').map(str::to_string).collect();
        let mut raw = String::new();
        let mut text = String::new();
        let mut tokens: Vec<Token> = Vec::new();

        while !lines.is_empty() {
            let mut in_blockquote = false;
            let mut current = Vec::new();
            let mut index = 0;
            while index < lines.len() {
                let line = &lines[index];
                if starts_after_indent(line, 3, &[">"]) {
                    current.push(line.clone());
                    in_blockquote = true;
                } else if !in_blockquote {
                    current.push(line.clone());
                } else {
                    break;
                }
                index += 1;
            }
            lines.drain(..index);

            let current_raw = current.join("\n");
            let current_text = SETEXT_IN_QUOTE.replace_all(&current_raw, "\n    $1");
            let current_text = QUOTE_MARKER.replace_all(&current_text, "").into_owned();
            raw = if raw.is_empty() {
                current_raw.clone()
            } else {
                format!("{raw}\n{current_raw}")
            };
            text = if text.is_empty() {
                current_text.clone()
            } else {
                format!("{text}\n{current_text}")
            };

            let top = self.top;
            self.top = true;
            self.block_tokens(&current_text, &mut tokens, true);
            self.top = top;

            if lines.is_empty()
                || !self.continue_quote(&mut lines, &mut raw, &mut text, &mut tokens)
            {
                break;
            }
        }

        let mut token = Token::new(Kind::Blockquote, raw);
        token.text = text;
        token.tokens = shared(tokens);
        Some(token)
    }

    // Lazy continuation of a quote's last nested quote or list; false stops.
    // Kept apart from `blockquote` so its frame stays small while recursing.
    #[inline(never)]
    fn continue_quote(
        &mut self,
        lines: &mut Vec<String>,
        raw: &mut String,
        text: &mut String,
        tokens: &mut [Token],
    ) -> bool {
        let Some(last) = tokens.last().cloned() else {
            return false;
        };
        match last.kind {
            Kind::Code => false,
            Kind::Blockquote => {
                let new_text = format!("{}\n{}", last.raw, lines.join("\n"));
                if let Some(new_token) = self.blockquote(&new_text)
                    && let Some(slot) = tokens.last_mut()
                {
                    *raw = format!("{}{}", cut_end(raw, last.raw.len()), new_token.raw);
                    *text = format!("{}{}", cut_end(text, last.text.len()), new_token.text);
                    *slot = new_token;
                }
                false
            }
            Kind::List => {
                let new_text = format!("{}\n{}", last.raw, lines.join("\n"));
                // marked throws when the continuation is no list for its own tokenizer.
                let Some(new_token) = self.list(&new_text) else {
                    return false;
                };
                let Some(slot) = tokens.last_mut() else {
                    return false;
                };
                *raw = format!("{}{}", cut_end(raw, last.raw.len()), new_token.raw);
                *text = format!("{}{}", cut_end(text, last.raw.len()), new_token.raw);
                *lines = advance(&new_text, new_token.raw.len())
                    .split('\n')
                    .map(str::to_string)
                    .collect();
                *slot = new_token;
                true
            }
            _ => true,
        }
    }

    pub(super) fn list(&mut self, src: &str) -> Option<Token> {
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

        for index in 0..list.items.len() {
            self.top = false;
            let item_text = list.items[index].text.clone();
            let mut item_tokens = Vec::new();
            self.block_tokens(&item_text, &mut item_tokens, false);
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
                    if list.loose {
                        match item_tokens.first_mut() {
                            Some(first) if matches!(first.kind, Kind::Paragraph | Kind::Text) => {
                                first.raw = format!("{}{}", checkbox.raw, first.raw);
                                first.text = format!("{}{}", checkbox.raw, first.text);
                                first.tokens.borrow_mut().insert(0, checkbox);
                            }
                            _ => {
                                let mut paragraph =
                                    Token::new(Kind::Paragraph, checkbox.raw.clone());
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
            if !list.loose {
                list.loose = item_tokens
                    .iter()
                    .any(|t| t.kind == Kind::Space && test(&ANY_LINE, &t.raw));
            }
            item.tokens = shared(item_tokens);
        }

        if list.loose {
            for item in &mut list.items {
                item.loose = true;
                for token in item.tokens.borrow_mut().iter_mut() {
                    if token.kind == Kind::Text {
                        token.kind = Kind::Paragraph;
                    }
                }
            }
        }
        Some(list)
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
        // First, as the rule reads every row.
        if !starts_with_table(src) {
            return None;
        }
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
        let columns = rows
            .iter()
            .map(|row| split_cells(row, None))
            .filter_map(|cells| cells.iter().rposition(|cell| !cell.is_empty()))
            .fold(headers.len(), |columns, last| columns.max(last + 1));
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
