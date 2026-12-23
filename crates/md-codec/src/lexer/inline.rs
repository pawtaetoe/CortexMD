// marked's inline loop (`Lexer.inlineTokens`) and inline tokenizers.
// The masked source keeps JS's UTF-16 layout, so delimiter offsets map back exactly.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::block::{advance, collapse_ws, remove_escapes};
use super::extensions::Ahead;
use super::rules::{
    ANY_PUNCTUATION, AUTOLINK, BACKPEDAL, BLOCK_SKIP, BR, CODESPAN, DEL_LDELIM, DEL_RDELIM,
    EM_STRONG_LDELIM, EM_STRONG_RDELIM_AST, EM_STRONG_RDELIM_UND, ESCAPE, INLINE_TEXT, LINK,
    NOLINK, PUNCTUATION, REFLINK, REFLINK_SEARCH, TAG_RULE,
};
use super::{Kind, Lexer, LinkDef, Token, Uses, shared};
use crate::escape::INLINE_MATH;
use crate::js::{self, Captures, WS, captures, find_at, find_at_starts, group, re, test};
use crate::links::is_plain_link;

static HTML_OPEN: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^<[{WS}]*([A-Za-z0-9_-]+)(?:[{WS}]|>|/|$)")));
static HTML_CLOSE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^</[{WS}]*[A-Za-z0-9_-]+")));
static ALPHANUMERIC: LazyLock<Regex> = LazyLock::new(|| re(r"^[\p{L}\p{N}]$"));

// The character before a delimiter run, as JS sees `raw.slice(-1)`.
#[derive(Clone, Copy)]
enum Prev {
    None,
    Char(char),
    // Half of an astral character: neither letter nor punctuation.
    LoneSurrogate,
}

impl Prev {
    fn of(raw: &str) -> Self {
        match raw.chars().last() {
            None => Prev::None,
            Some(c) if c.len_utf16() == 2 => Prev::LoneSurrogate,
            Some(c) => Prev::Char(c),
        }
    }

    fn is_alphanumeric(self) -> bool {
        matches!(self, Prev::Char(c) if test(&ALPHANUMERIC, c.encode_utf8(&mut [0; 4])))
    }

    fn is_punctuation(self) -> bool {
        matches!(self, Prev::Char(c) if test(&PUNCTUATION, c.encode_utf8(&mut [0; 4])))
    }
}

// `'[' + 'a'.repeat(n - 2) + ']'` for a match `n` UTF-16 units long.
fn bracket_mask(units: usize) -> String {
    format!("[{}]", "a".repeat(units.saturating_sub(2)))
}

fn first_group<'t>(caps: &Captures<'t>, last: usize) -> Option<&'t str> {
    (1..=last).find_map(|i| group(caps, i).filter(|g| !g.is_empty()))
}

fn present(caps: &Captures<'_>, index: usize) -> bool {
    group(caps, index).is_some_and(|g| !g.is_empty())
}

// marked's `findClosingBracket` for `()`, as a byte index.
fn find_closing_paren(s: &str) -> Result<Option<usize>, ()> {
    if !s.contains(')') {
        return Ok(None);
    }
    let mut level = 0i32;
    let mut chars = s.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '(' => level += 1,
            ')' => {
                level -= 1;
                if level < 0 {
                    return Ok(Some(index));
                }
            }
            _ => {}
        }
    }
    if level > 0 { Err(()) } else { Ok(None) }
}

fn link_text(token_kind: Kind, raw: &str, text: &str) -> Token {
    let mut token = Token::new(token_kind, raw);
    token.text = text.to_string();
    token
}

// An inline link or image as written, escapes kept.
struct LinkParts {
    raw: String,
    label: String,
    href: String,
    title: String,
}

// Whether `src` starts with an inline link or image.
pub(crate) fn starts_inline_link(src: &str) -> bool {
    link_parts(src).is_some()
}

// The address in `<...>` when that is all of `src`.
pub(crate) fn autolink_address(src: &str) -> Option<&str> {
    let caps = captures(&AUTOLINK, src)?;
    group(&caps, 1).filter(|address| address.len() + 2 == src.len())
}

// Where the link or image leading `src` ends, when it is one with a plain address, or None
// when only the whole rule can tell. The rule reads an address to the last `)` before a
// space, so in a long run of links it would read the rest of the run for each of them.
fn plain_link_end(src: &str) -> Option<usize> {
    if !src.starts_with(['[', '!']) {
        return None;
    }
    let start = src.find("](")? + 2;
    let address = &src[start..];
    let is_plain = !address.starts_with(|c: char| c == '<' || c == '\u{feff}' || c.is_whitespace());
    // A code span in the label may hold the `](`.
    if !is_plain || src[..start].contains('`') {
        return None;
    }
    let mut open = 0;
    let mut chars = address.char_indices().take_while(|(_, c)| *c > ' ');
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '(' => open += 1,
            ')' if open == 0 => return Some(start + index + 1),
            ')' => open -= 1,
            _ => {}
        }
    }
    None
}

fn link_parts(src: &str) -> Option<LinkParts> {
    let caps = plain_link_end(src)
        .and_then(|end| captures(&LINK, &src[..end]))
        .or_else(|| captures(&LINK, src))?;
    let mut whole = group(&caps, 0)?.to_string();
    let label = group(&caps, 1)?.to_string();
    let mut href = group(&caps, 2).unwrap_or("").to_string();
    let mut title_group = group(&caps, 3).map(str::to_string);

    let trimmed_url = js::trim(&href).to_string();
    if trimmed_url.starts_with('<') {
        if !trimmed_url.ends_with('>') {
            return None;
        }
        let before = &trimmed_url[..trimmed_url.len() - 1];
        let slashes = before.len() - before.trim_end_matches('\\').len();
        if (slashes + 1).is_multiple_of(2) {
            return None;
        }
    } else {
        match find_closing_paren(&href) {
            Err(()) => return None,
            Ok(Some(index)) => {
                let start = if whole.starts_with('!') { 5 } else { 4 };
                let link_len = start + label.len() + index;
                href.truncate(index);
                let mut end = link_len.min(whole.len());
                while !whole.is_char_boundary(end) {
                    end += 1;
                }
                whole = js::trim(&whole[..end]).to_string();
                title_group = Some(String::new());
            }
            Ok(None) => {}
        }
    }

    let title = match title_group {
        Some(t) if !t.is_empty() => {
            let mut chars = t.chars();
            chars.next();
            chars.next_back();
            chars.as_str().to_string()
        }
        _ => String::new(),
    };
    let mut href = js::trim(&href).to_string();
    if href.starts_with('<') {
        let mut chars = href.chars();
        chars.next();
        chars.next_back();
        href = chars.as_str().to_string();
    }
    Some(LinkParts {
        raw: whole,
        label,
        href,
        title,
    })
}

impl Lexer {
    pub(crate) fn inline_tokens(&mut self, src: &str) -> Vec<Token> {
        let masked = self.mask(src);
        let mut tokens: Vec<Token> = Vec::new();
        let mut rest = src;
        let mut keep_prev = false;
        let mut prev = Prev::None;
        let mut ahead = Ahead::new(src);

        while !rest.is_empty() {
            if !keep_prev {
                prev = Prev::None;
            }
            keep_prev = false;

            if self.use_extensions
                && let Some(token) = self.inline_extension(rest, &mut ahead)
            {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = Self::escape(rest) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = self.tag(rest) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = self.link(rest) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = self.reflink(rest) {
                rest = advance(rest, token.raw.len());
                match tokens.last_mut() {
                    Some(last) if token.kind == Kind::Text && last.kind == Kind::Text => {
                        last.raw.push_str(&token.raw);
                        last.text.push_str(&token.text);
                    }
                    _ => tokens.push(token),
                }
                continue;
            }
            if let Some(token) = self.em_strong(rest, &masked, prev) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = Self::codespan(rest) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(caps) = captures(&BR, rest) {
                let token = Token::new(Kind::Br, group(&caps, 0).unwrap_or(""));
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = self.del(rest, &masked, prev) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if let Some(token) = Self::autolink(rest) {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }
            if !self.in_link
                && let Some(token) = Self::url(rest)
            {
                rest = advance(rest, token.raw.len());
                tokens.push(token);
                continue;
            }

            let mut cut = rest;
            let offset = ahead.offset_of(rest);
            if self.use_extensions
                && let Some(first) = rest.chars().next()
                && let Some(index) = Self::inline_start(&mut ahead, offset + first.len_utf8())
            {
                cut = &rest[..index - offset];
            }
            if let Some(caps) = captures(&INLINE_TEXT, cut) {
                let raw = group(&caps, 0).unwrap_or("");
                rest = advance(rest, raw.len());
                if !raw.ends_with('_') {
                    prev = Prev::of(raw);
                }
                keep_prev = true;
                match tokens.last_mut() {
                    Some(last) if last.kind == Kind::Text => {
                        last.raw.push_str(raw);
                        last.text.push_str(raw);
                    }
                    _ => tokens.push(link_text(Kind::Text, raw, raw)),
                }
                continue;
            }

            // marked throws here; inline text matches any non-empty source.
            break;
        }
        if !self.links.is_empty() {
            note_html_pairs(&tokens);
        }
        tokens
    }

    // Masks reference links, escapes and skipped spans so emphasis ignores them.
    fn mask(&self, src: &str) -> String {
        let mut masked = src.to_string();

        if !self.links.is_empty() {
            let mut pos = 0;
            while let Some(caps) = find_at_starts(&REFLINK_SEARCH, &masked, pos, &['!', '[']) {
                let whole = caps
                    .get(0)
                    .map(|m| (m.start(), m.end(), m.as_str().to_string()));
                let Some((start, end, text)) = whole else {
                    break;
                };
                let label = &text[text.rfind('[').map_or(0, |i| i + 1)..text.len() - 1];
                if self.links.contains_key(label) {
                    let replacement = bracket_mask(js::utf16_len(&text));
                    masked.replace_range(start..end, &replacement);
                    pos = start + replacement.len();
                } else {
                    pos = end.max(start + 1);
                }
                if pos > masked.len() {
                    break;
                }
            }
        }

        masked = Self::hide_code_spans(&masked);

        let mut pos = 0;
        while let Some(caps) = find_at(&ANY_PUNCTUATION, &masked, pos) {
            let Some(m) = caps.get(0) else { break };
            let (start, end) = (m.start(), m.end());
            // As wide as the escape, where marked writes `++` even for an emoji and
            // shifts every later offset.
            let replacement = "+".repeat(js::utf16_len(m.as_str()));
            masked.replace_range(start..end, &replacement);
            pos = start + replacement.len();
        }

        let mut pos = 0;
        while let Some(caps) = find_at_starts(&BLOCK_SKIP, &masked, pos, &['[', '<']) {
            let Some(m) = caps.get(0) else { break };
            let (start, end) = (m.start(), m.end());
            let replacement = bracket_mask(js::utf16_len(m.as_str()));
            masked.replace_range(start..end, &replacement);
            pos = start + replacement.len();
        }
        masked
    }

    // Hides the code spans the inline loop will read, and links, whose parts may hold
    // backticks. Matching backticks in the masked text alone pairs them wrongly when a
    // span holds backticks or ends in a backslash.
    fn hide_code_spans(src: &str) -> String {
        if !src.contains('`') {
            return src.to_string();
        }
        let mut hidden = String::with_capacity(src.len());
        let mut ahead = Ahead::new(src);
        let mut rest = src;
        while let Some(at) = rest.find(['\\', '`', '<', '[', '$']) {
            hidden.push_str(&rest[..at]);
            rest = &rest[at..];
            let end_of = |regex: &Regex| captures(regex, rest)?.get(0).map(|m| m.end());
            let (end, hide) = match rest.as_bytes()[0] {
                b'\\' => (end_of(&ESCAPE), false),
                b'`' => (end_of(&CODESPAN), true),
                b'<' => (end_of(&TAG_RULE).or_else(|| end_of(&AUTOLINK)), false),
                b'$' => (end_of(&INLINE_MATH), false),
                _ => match Self::wikilink(rest, &mut ahead) {
                    Some(token) => (Some(token.raw.len()), false),
                    None => (link_parts(rest).map(|link| link.raw.len()), true),
                },
            };
            // An unclosed backtick run is skipped whole: no shorter one starts inside it.
            let run = rest.len() - rest.trim_start_matches('`').len();
            let (token, after) = rest.split_at(end.unwrap_or(run.max(1)));
            if hide && end.is_some() {
                let inside = js::utf16_len(token).saturating_sub(2);
                hidden.push_str(&format!("+{}+", "a".repeat(inside)));
            } else {
                hidden.push_str(token);
            }
            rest = after;
        }
        hidden.push_str(rest);
        hidden
    }

    fn escape(src: &str) -> Option<Token> {
        let caps = captures(&ESCAPE, src)?;
        Some(link_text(Kind::Escape, group(&caps, 0)?, group(&caps, 1)?))
    }

    fn tag(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&TAG_RULE, src)?;
        let raw = group(&caps, 0)?;
        let lower = raw.to_ascii_lowercase();
        if !self.in_link && lower.starts_with("<a ") {
            self.in_link = true;
        } else if self.in_link && lower.starts_with("</a>") {
            self.in_link = false;
        }
        Some(link_text(Kind::Html, raw, raw))
    }

    fn link(&mut self, src: &str) -> Option<Token> {
        let link = link_parts(src)?;
        let target = LinkDef {
            href: remove_escapes(&link.href),
            title: (!link.title.is_empty()).then(|| remove_escapes(&link.title)),
            ..LinkDef::default()
        };
        Some(self.output_link(&link.raw, &link.label, &target))
    }

    fn output_link(&mut self, raw: &str, label: &str, link: &LinkDef) -> Token {
        let kind = if raw.starts_with('!') {
            Kind::Image
        } else {
            Kind::Link
        };
        let mut token = link_text(kind, raw, label);
        token.href = link.href.clone();
        token.title = link.title.clone().filter(|t| !t.is_empty());

        // Escapes stay, where marked drops those of brackets and reads `\[a\](b)` as a link.
        self.in_link = true;
        token.tokens = shared(self.inline_tokens(label));
        self.in_link = false;

        token.uses = link.uses.clone();
        token.uses.set(Uses {
            as_inline_link: true,
            ..token.uses.get()
        });
        if is_plain_link(&token) {
            note_written(&token);
        }
        token
    }

    fn reflink(&mut self, src: &str) -> Option<Token> {
        let caps = captures(&REFLINK, src).or_else(|| captures(&NOLINK, src))?;
        let whole = group(&caps, 0)?;
        let label = group(&caps, 1).unwrap_or("");
        let Some(link) = self.links.get(&reference_key(&caps)).cloned() else {
            let first = whole.chars().next().map(String::from).unwrap_or_default();
            return Some(link_text(Kind::Text, &first, &first));
        };
        Some(self.output_link(whole, label, &link))
    }

    // Gives every reference in `src` an address, for text read apart from its note.
    pub(crate) fn define_references(&mut self, src: &str, href: &str) {
        for (at, _) in src.match_indices('[') {
            let rest = &src[at..];
            let Some(label) = reference_label(rest) else {
                continue;
            };
            let link = LinkDef {
                href: href.to_string(),
                ..LinkDef::default()
            };
            self.links.insert(label, link);
        }
    }

    fn em_strong(&mut self, src: &str, masked: &str, prev: Prev) -> Option<Token> {
        let caps = captures(&EM_STRONG_LDELIM, src)?;
        if !(1..=4).any(|i| present(&caps, i)) {
            return None;
        }
        if present(&caps, 4) && prev.is_alphanumeric() {
            return None;
        }
        let next_char = group(&caps, 1)
            .filter(|g| !g.is_empty())
            .or_else(|| group(&caps, 3))
            .unwrap_or("");
        if !(next_char.is_empty() || matches!(prev, Prev::None) || prev.is_punctuation()) {
            return None;
        }

        let opening = group(&caps, 0)?;
        let l_length = opening.chars().count() - 1;
        let (end_reg, last_group): (&Regex, usize) = if opening.starts_with('*') {
            (&EM_STRONG_RDELIM_AST, 6)
        } else {
            (&EM_STRONG_RDELIM_UND, 5)
        };
        let window = js::slice_last_utf16(masked, js::utf16_len(src).saturating_sub(l_length));

        let mut delim_total = l_length as i64;
        let mut mid_delim_total = 0i64;
        let mut pos = 0;
        while let Some(m) = find_at(end_reg, window, pos) {
            let Some(whole) = m.get(0) else { break };
            pos = if whole.end() > whole.start() {
                whole.end()
            } else {
                whole.end() + 1
            };
            let Some(r_delim) = first_group(&m, last_group) else {
                continue;
            };
            let mut r_length = r_delim.chars().count() as i64;
            if present(&m, 3) || present(&m, 4) {
                delim_total += r_length;
                continue;
            } else if (present(&m, 5) || present(&m, 6))
                // Not where it closes emphasis inside this one, which marked gets wrong.
                && delim_total != l_length as i64 + r_length
                && l_length % 3 != 0
                && (l_length as i64 + r_length) % 3 == 0
            {
                mid_delim_total += r_length;
                continue;
            }
            delim_total -= r_length;
            if delim_total > 0 {
                continue;
            }
            r_length = r_length.min(r_length + delim_total + mid_delim_total);
            let index_units = js::utf16_len(&window[..whole.start()]);
            // The closing match's first character, the one before its delimiter run.
            let first_char_units = whole.as_str().chars().next().map_or(0, char::len_utf16);
            let end_units = l_length + index_units + first_char_units + r_length.max(0) as usize;
            let raw = &src[..js::byte_at_utf16(src, end_units)];
            let (kind, inner) = if (l_length as i64).min(r_length) % 2 == 1 {
                (Kind::Em, strip_ends(raw, 1))
            } else {
                (Kind::Strong, strip_ends(raw, 2))
            };
            let children = self.inline_tokens(inner);
            let mut token = link_text(kind, raw, inner);
            token.tokens = shared(children);
            return Some(token);
        }
        None
    }

    fn codespan(src: &str) -> Option<Token> {
        let caps = captures(&CODESPAN, src)?;
        let mut text = group(&caps, 2)?.replace('\n', " ");
        let has_non_space = text.contains(|c| c != ' ');
        if has_non_space && text.starts_with(' ') && text.ends_with(' ') {
            text = text[1..text.len() - 1].to_string();
        }
        Some(link_text(Kind::Codespan, group(&caps, 0)?, &text))
    }

    fn del(&mut self, src: &str, masked: &str, prev: Prev) -> Option<Token> {
        let caps = captures(&DEL_LDELIM, src)?;
        let next_char = group(&caps, 1).unwrap_or("");
        if !(next_char.is_empty() || matches!(prev, Prev::None) || prev.is_punctuation()) {
            return None;
        }
        let opening = group(&caps, 0)?;
        let l_length = opening.chars().count() - 1;
        let window = js::slice_last_utf16(masked, js::utf16_len(src).saturating_sub(l_length));
        let mut delim_total = l_length as i64;
        let mut pos = 0;
        while let Some(m) = find_at(&DEL_RDELIM, window, pos) {
            let Some(whole) = m.get(0) else { break };
            pos = if whole.end() > whole.start() {
                whole.end()
            } else {
                whole.end() + 1
            };
            let Some(r_delim) = first_group(&m, 6) else {
                continue;
            };
            let mut r_length = r_delim.chars().count() as i64;
            if r_length != l_length as i64 {
                continue;
            }
            if present(&m, 3) || present(&m, 4) {
                delim_total += r_length;
                continue;
            }
            delim_total -= r_length;
            if delim_total > 0 {
                continue;
            }
            r_length = r_length.min(r_length + delim_total);
            let index_units = js::utf16_len(&window[..whole.start()]);
            let first_char_units = whole.as_str().chars().next().map_or(0, char::len_utf16);
            let end_units = l_length + index_units + first_char_units + r_length.max(0) as usize;
            let raw = &src[..js::byte_at_utf16(src, end_units)];
            let inner = strip_ends(raw, l_length);
            let children = self.inline_tokens(inner);
            let mut token = link_text(Kind::Del, raw, inner);
            token.tokens = shared(children);
            return Some(token);
        }
        None
    }

    fn autolink(src: &str) -> Option<Token> {
        let caps = captures(&AUTOLINK, src)?;
        let text = group(&caps, 1)?;
        let href = if group(&caps, 2) == Some("@") {
            format!("mailto:{text}")
        } else {
            text.to_string()
        };
        let mut token = link_text(Kind::Link, group(&caps, 0)?, text);
        token.href = href;
        token.tokens = shared(vec![link_text(Kind::Text, text, text)]);
        Some(token)
    }

    fn url(src: &str) -> Option<Token> {
        let caps = captures(&crate::lexer::rules::URL, src)?;
        let mut whole = group(&caps, 0)?.to_string();
        let href = if group(&caps, 2) == Some("@") {
            format!("mailto:{whole}")
        } else {
            loop {
                let before = whole.clone();
                whole = BACKPEDAL
                    .find(&whole)
                    .ok()
                    .flatten()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_default();
                if before == whole {
                    break;
                }
            }
            if group(&caps, 1) == Some("www.") {
                format!("http://{whole}")
            } else {
                whole.clone()
            }
        };
        let mut token = link_text(Kind::Link, &whole, &whole);
        token.href = href;
        token.tokens = shared(vec![link_text(Kind::Text, &whole, &whole)]);
        Some(token)
    }
}

// Notes that `token` is saved as written, so the definitions named in it have to stay.
fn note_written(token: &Token) {
    token.uses.set(Uses {
        as_written: true,
        ..token.uses.get()
    });
    token.tokens.borrow().iter().for_each(note_written);
}

// A tag up to its closing one is saved as written.
fn note_html_pairs(tokens: &[Token]) {
    let mut index = 0;
    while index < tokens.len() {
        if let Some(close_at) = closing_html(tokens, index) {
            tokens[index..close_at].iter().for_each(note_written);
            index = close_at;
        }
        index += 1;
    }
}

// Index of the closing tag that pairs with the opening tag at `index`.
pub(crate) fn closing_html(tokens: &[Token], index: usize) -> Option<usize> {
    let raw = &tokens[index].raw;
    if tokens[index].kind != Kind::Html || test(&HTML_CLOSE, raw) || raw.ends_with("/>") {
        return None;
    }
    let caps = captures(&HTML_OPEN, raw)?;
    let name = group(&caps, 1)?;
    // JS `\b` with ASCII word characters.
    let boundary = if name.ends_with('-') {
        "(?=[A-Za-z0-9_])"
    } else {
        "(?![A-Za-z0-9_])"
    };
    let closing = re(&format!(
        r"(?i)^</[{WS}]*{}{boundary}",
        fancy_regex::escape(name)
    ));
    let is_closing = |token: &Token| token.kind == Kind::Html && test(&closing, &token.raw);
    let after = index + 1;
    Some(after + tokens[after..].iter().position(is_closing)?)
}

// The definition a reference link's match names.
fn reference_key(caps: &Captures) -> String {
    let reference = group(caps, 2)
        .filter(|reference| !reference.is_empty())
        .or_else(|| group(caps, 1))
        .unwrap_or("");
    collapse_ws(reference).to_lowercase()
}

// The definition the reference link opening `src` names.
pub(crate) fn reference_label(src: &str) -> Option<String> {
    let caps = captures(&REFLINK, src).or_else(|| captures(&NOLINK, src))?;
    Some(reference_key(&caps))
}

// `raw.slice(n, -n)` for ASCII delimiters.
fn strip_ends(raw: &str, n: usize) -> &str {
    if raw.len() < 2 * n {
        return "";
    }
    &raw[n..raw.len() - n]
}
