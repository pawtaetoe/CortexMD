// Text escaping on serialize (`escapeMarkdownText.js`), and patterns shared with the lexer.
// - Only characters that would reparse as syntax are escaped.
// - Neighbours are read as JS reads UTF-16: half of an astral character is
//   neither a letter nor punctuation.

use std::collections::HashSet;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{self, WS, re, test};
use crate::lexer::{Labels, NextMatch, opens_table};

// Inline math `$x$`, not followed by a digit or `$`.
pub(crate) static INLINE_MATH: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^\$([^{WS}$](?:[^$\n]*[^{WS}$])?)\$(?![0-9$])")));
// Line starts that would reparse as a heading, list, rule, or block math.
static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(?:(#{{1,6}}|[-+*]|[-=]{{3,}})(?=[{WS}]|$)|([0-9]{{1,9}})([.)])(?=[{WS}]|$)|(\$\$))"
    ))
});
// A line that makes the text above it a heading.
static UNDERLINE: LazyLock<Regex> = LazyLock::new(|| re(r"^ {0,3}(?:-+|=+)[ \t]*$"));
static ALPHANUMERIC: LazyLock<Regex> = LazyLock::new(|| re(r"^[\p{L}\p{N}]$"));
// One character a backslash escapes, and that `*` and `_` read as punctuation.
pub(crate) static PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| re(r"^[\p{P}\p{S}]$"));
// A destination holding any of these needs `<...>`.
static BREAKS_BARE_DESTINATION: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"[{WS}\x00-\x1f]")));

const DOLLAR_ENTITY: &str = "&#36;";

fn is_alphanumeric(c: Option<char>) -> bool {
    match c {
        Some(c) if c.len_utf16() == 1 => test(&ALPHANUMERIC, c.encode_utf8(&mut [0; 4])),
        _ => false,
    }
}

// `encodeHtmlEntities` from @tiptap/core.
pub(crate) fn encode_html_entities(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// Unescaped `[` still open in a text block, across its text nodes.
pub(crate) struct OpenBrackets<'a> {
    // Labels the note defines.
    labels: &'a HashSet<String>,
    count: usize,
    // The outermost one opens the block, so `]:` would make it a definition.
    leads_block: bool,
    past_start: bool,
}

impl<'a> OpenBrackets<'a> {
    pub(crate) fn new(labels: &'a HashSet<String>) -> Self {
        Self {
            labels,
            count: 0,
            leads_block: false,
            past_start: false,
        }
    }

    fn open(&mut self, before: &str) {
        if self.count == 0 {
            self.leads_block = !self.past_start && js::is_blank(before);
        }
        self.count += 1;
    }

    fn close(&mut self) {
        self.count = self.count.saturating_sub(1);
    }

    // Whether `]` before `next` would end a link or definition label.
    fn ends_label(&self, next: Option<char>) -> bool {
        self.count > 0 && (next == Some('(') || (next == Some(':') && self.leads_block))
    }
}

// Whether the `[` at `at` would open a wikilink, link, reference, definition or task box.
fn is_link_like(text: &str, at: usize, label_end: &mut NextMatch) -> bool {
    if text[at + 1..].starts_with('[') {
        return true;
    }
    let Some(end) = label_end.next(text, at + 1, &[']', '\n']) else {
        return false;
    };
    ["](", "][", "]:"]
        .iter()
        .any(|link| text[end..].starts_with(link))
        || matches!(&text[at + 1..=end], " ]" | "x]" | "X]")
}

// `escapeInlineText`:
// - `in_link` escapes every bracket, so none ends a link label early.
// - `before_wikilink` escapes a last `[`, which would join a wikilink right after the text.
// - `brackets` carries over to the block's next text node.
pub(crate) fn escape_inline_text(
    text: &str,
    in_link: bool,
    before_wikilink: bool,
    brackets: &mut OpenBrackets<'_>,
) -> String {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let has_tilde_pair = text.matches('~').count() > 1;
    let labels = (!brackets.labels.is_empty()).then(|| Labels::new(text));
    let mut label_end = NextMatch::default();
    let mut starts_link = |at: usize| {
        is_link_like(text, at, &mut label_end)
            // A reference to a definition.
            || labels.as_ref().is_some_and(|labels| {
                let reference = labels.reference(at);
                reference.is_some_and(|r| brackets.labels.contains(&labels.key(&r)))
            })
    };
    let mut out = String::with_capacity(text.len() + 8);
    for (i, &(at, c)) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| chars[p].1);
        let next = chars.get(i + 1).map(|n| n.1);
        match c {
            '*' | '`' => {
                out.push('\\');
                out.push(c);
            }
            '\\' => {
                // Before a line end it would be a hard break.
                if next.is_none_or(|n| n == '\n' || n.is_ascii_punctuation()) {
                    out.push_str("\\\\");
                } else {
                    out.push(c);
                }
            }
            '_' => {
                if is_alphanumeric(prev) && is_alphanumeric(next) {
                    out.push(c);
                } else {
                    out.push_str("\\_");
                }
            }
            ']' if in_link => out.push_str("\\]"),
            // Would end an earlier `[` as a link or definition label.
            ']' if brackets.ends_label(next) => out.push_str("\\]"),
            ']' => {
                brackets.close();
                out.push(c);
            }
            '[' => {
                let joins_wikilink = before_wikilink && next.is_none();
                if in_link || joins_wikilink || starts_link(at) {
                    out.push_str("\\[");
                } else {
                    brackets.open(&text[..at]);
                    out.push(c);
                }
            }
            // `lastIndexOf('~', -1)` finds a `~` at index 0, so a leading one always escapes.
            '~' => {
                if has_tilde_pair || at == 0 {
                    out.push_str("\\~");
                } else {
                    out.push(c);
                }
            }
            '$' => {
                if test(&INLINE_MATH, &text[at..]) {
                    out.push_str(DOLLAR_ENTITY);
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    brackets.past_start |= !js::is_blank(text);
    out
}

// A link's href as its `(...)` destination, bracketed when bare would misparse.
pub(crate) fn link_destination(href: &str) -> String {
    let mut depth = 0i32;
    let mut balanced = true;
    for c in href.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                balanced &= depth >= 0;
            }
            _ => {}
        }
    }
    let bare =
        balanced && depth == 0 && !href.starts_with('<') && !test(&BREAKS_BARE_DESTINATION, href);
    if bare {
        escape_link_part(href, &[])
    } else {
        format!("<{}>", escape_link_part(href, &['<', '>']))
    }
}

// A link title, double-quoted.
pub(crate) fn link_title(title: &str) -> String {
    format!("\"{}\"", escape_link_part(title, &['"']))
}

// Escapes `delimiters`, and each `\` the parser would otherwise drop.
fn escape_link_part(text: &str, delimiters: &[char]) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let read_as_escape = c == '\\'
            && chars
                .peek()
                .is_none_or(|next| test(&PUNCTUATION, next.encode_utf8(&mut [0; 4])));
        if read_as_escape || delimiters.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

// `escapeBlockStarts`: escapes block-syntax lookalikes at each line start.
pub(crate) fn escape_block_starts(markdown: &str) -> String {
    if markdown.is_empty() {
        return String::new();
    }
    markdown
        .split('\n')
        .enumerate()
        .map(|(at, line)| {
            if at > 0 && test(&UNDERLINE, line) {
                let (indent, underline) = line.split_at(line.len() - line.trim_start().len());
                return format!("{indent}\\{underline}");
            }
            let Some(caps) = js::captures(&BLOCK_START, line) else {
                return line.to_string();
            };
            let Some(whole) = caps.get(0) else {
                return line.to_string();
            };
            let rest = &line[whole.end()..];
            let escaped = if caps.get(4).is_some() {
                format!("{DOLLAR_ENTITY}$")
            } else if let (Some(digits), Some(delimiter)) = (caps.get(2), caps.get(3)) {
                format!("{}\\{}", digits.as_str(), delimiter.as_str())
            } else {
                format!("\\{}", caps.get(1).map_or("", |m| m.as_str()))
            };
            format!("{escaped}{rest}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// Escapes each delimiter row that would make the line above it a table's header.
// `in_item_text`: the text of an ordered or task item, where only a line with a pipe below
// the first starts one.
pub(crate) fn escape_table_starts(markdown: &str, in_item_text: bool) -> String {
    let lines: Vec<&str> = markdown.split('\n').collect();
    let starts_table = |at: usize| {
        let Some(header) = at.checked_sub(1).map(|above| lines[above]) else {
            return false;
        };
        (!in_item_text || (at > 1 && header.contains('|'))) && opens_table(header, lines[at])
    };
    lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            if starts_table(at) {
                let indent = line.len() - line.trim_start_matches(' ').len();
                format!("{}\\{}", &line[..indent], &line[indent..])
            } else {
                (*line).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escaped(text: &str) -> String {
        escape_inline_text(text, false, false, &mut OpenBrackets::new(&HashSet::new()))
    }

    #[test]
    fn escapes_only_syntax_lookalikes() {
        assert_eq!(
            escaped("snake_case and [decision]"),
            "snake_case and [decision]"
        );
        assert_eq!(escaped("_x_ [a](b) *"), "\\_x\\_ \\[a](b) \\*");
        assert_eq!(escaped("$5 and $x$"), "$5 and &#36;x$");
        assert_eq!(escaped("~a"), "\\~a");
    }

    #[test]
    fn escapes_block_starts_per_line() {
        assert_eq!(
            escape_block_starts("# a\n1. b\n$$\nplain"),
            "\\# a\n1\\. b\n&#36;$\nplain"
        );
    }
}
