// Text escaping on serialize (`escapeMarkdownText.js`), and patterns shared with the lexer.
// - Only characters that would reparse as syntax are escaped.
// - Neighbours are read as JS reads UTF-16: half of an astral character is
//   neither a letter nor punctuation.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{WS, re, test};

// Inline math `$x$`, not followed by a digit or `$`.
pub(crate) static INLINE_MATH: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^\$([^{WS}$](?:[^$\n]*[^{WS}$])?)\$(?![0-9$])")));
// `[` that would open a wikilink, link, reference, definition, or task box.
static LINK_LIKE_BRACKET: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[(?:\[|[^\]\n]*\][(\[:]|[ xX]\])"));
// Line starts that would reparse as a heading, list, rule, or block math.
static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(?:(#{{1,6}}|[-+*]|[-=]{{3,}})(?=[{WS}]|$)|([0-9]{{1,9}})([.)])(?=[{WS}]|$)|(\$\$))"
    ))
});
static ALPHANUMERIC: LazyLock<Regex> = LazyLock::new(|| re(r"^[\p{L}\p{N}]$"));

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

// `escapeInlineText`.
pub(crate) fn escape_inline_text(text: &str) -> String {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let has_tilde_pair = text.matches('~').count() > 1;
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
                if next.is_none_or(|n| n.is_ascii_punctuation()) {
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
            '[' => {
                if test(&LINK_LIKE_BRACKET, &text[at..]) {
                    out.push_str("\\[");
                } else {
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
    out
}

// `escapeBlockStarts`: escapes block-syntax lookalikes at each line start.
pub(crate) fn escape_block_starts(markdown: &str) -> String {
    if markdown.is_empty() {
        return String::new();
    }
    markdown
        .split('\n')
        .map(|line| {
            let Some(caps) = crate::js::captures(&BLOCK_START, line) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_only_syntax_lookalikes() {
        assert_eq!(
            escape_inline_text("snake_case and [decision]"),
            "snake_case and [decision]"
        );
        assert_eq!(escape_inline_text("_x_ [a](b) *"), "\\_x\\_ \\[a](b) \\*");
        assert_eq!(escape_inline_text("$5 and $x$"), "$5 and &#36;x$");
        assert_eq!(escape_inline_text("~a"), "\\~a");
    }

    #[test]
    fn escapes_block_starts_per_line() {
        assert_eq!(
            escape_block_starts("# a\n1. b\n$$\nplain"),
            "\\# a\n1\\. b\n&#36;$\nplain"
        );
    }
}
