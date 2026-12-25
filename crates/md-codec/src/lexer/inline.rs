// marked's inline loop (`Lexer.inlineTokens`) and inline tokenizers.
// The masked source keeps JS's UTF-16 layout, so delimiter offsets map back exactly.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

use super::ahead::Ahead;
use super::block::{advance, remove_escapes};
use super::delimiters::{CharClass, Delimiter, Delimiters};
use super::link::{Labels, Links, Reference};
use super::rules::{
    ANY_PUNCTUATION, AUTOLINK, BEFORE_PUNCTUATED, BLOCK_SKIP, ESCAPE, TAG_RULE, URL,
};
use super::{Kind, Lexer, LinkDef, MAX_NESTING, Token, Uses, shared};
use crate::escape::INLINE_MATH;
use crate::js::{self, Captures, Regex, WS, captures, find_at, find_at_starts, group, re, test};
use crate::links::is_plain_link;
use crate::meter;

static HTML_OPEN: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^<[{WS}]*([A-Za-z0-9_-]+)(?:[{WS}]|>|/|$)")));
static HTML_CLOSE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^</[{WS}]*([A-Za-z0-9_-]+)")));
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
        matches!(self, Prev::Char(c) if test(&BEFORE_PUNCTUATED, c.encode_utf8(&mut [0; 4])))
    }
}

// `'[' + 'a'.repeat(n - 2) + ']'` for a match `n` UTF-16 units long.
fn bracket_mask(units: usize) -> String {
    format!("[{}]", "a".repeat(units.saturating_sub(2)))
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
    link_parts(&mut Links::new(src), src, 0).is_some()
}

// The address in `<...>` when that is all of `src`.
pub(crate) fn autolink_address(src: &str) -> Option<&str> {
    let caps = captures(&AUTOLINK, src)?;
    group(&caps, 1).filter(|address| address.len() + 2 == src.len())
}

// The inline link or image at `at` in `src`.
fn link_parts(links: &mut Links, src: &str, at: usize) -> Option<LinkParts> {
    let link = links.link(at)?;
    let mut end = link.tail.end;
    // marked counts characters, so the end may fall inside one.
    while !src.is_char_boundary(end) {
        end += 1;
    }
    let mut href = js::trim(&src[link.tail.href]);
    if href.starts_with('<') {
        href = strip_ends(href, 1);
    }
    let title = link
        .tail
        .title
        .map_or("", |title| strip_ends(&src[title], 1));
    Some(LinkParts {
        raw: js::trim(&src[at..end]).to_string(),
        label: src[link.label].to_string(),
        href: href.to_string(),
        title: title.to_string(),
    })
}

impl Lexer {
    pub(crate) fn inline_tokens(&mut self, src: &str) -> Vec<Token> {
        meter::briefly(|| self.read_inline(src))
    }

    fn read_inline(&mut self, src: &str) -> Vec<Token> {
        // The masked copies below.
        meter::charge_brief(2 * src.len());
        let mut ahead = Ahead::boxed(src);
        let mut delimiters = None;
        let mut tokens: Vec<Token> = Vec::new();
        let mut rest = src;
        let mut keep_prev = false;
        let mut prev = Prev::None;

        while let Some(first) = rest.chars().next() {
            if !keep_prev {
                prev = Prev::None;
            }
            keep_prev = false;
            let at = ahead.offset_of(rest);

            if matches!(first, '*' | '_' | '~') && delimiters.is_none() {
                delimiters = Some(Delimiters::new(src, self.mask(src, &mut ahead)));
            }
            if let Some(token) = self
                .nesting_token(&mut ahead, delimiters.as_ref(), at, prev)
                .or_else(|| self.leaf_token(&mut ahead, at))
            {
                rest = advance(rest, token.raw.len());
                push_token(&mut tokens, *token);
                continue;
            }

            let next = at + first.len_utf8();
            let limit = if self.use_extensions {
                Self::inline_start(&mut ahead, next)
            } else {
                None
            };
            let end = ahead.text_end(at, limit.unwrap_or(src.len()));
            let raw = &src[at..end];
            rest = &src[end..];
            if !raw.ends_with('_') {
                prev = Prev::of(raw);
            }
            keep_prev = true;
            push_token(&mut tokens, link_text(Kind::Text, raw, raw));
        }
        if !self.links.is_empty() {
            note_html_pairs(&tokens);
        }
        tokens
    }

    // Masks reference links, escapes and skipped spans so emphasis ignores them.
    fn mask(&self, src: &str, ahead: &mut Ahead) -> String {
        let masked = self.hide_references(src, ahead);
        let masked = Self::hide_code_spans(&masked);
        // As wide as the escape, where marked writes `++` even for an emoji and shifts
        // every later offset.
        let masked = replace_matches(
            &masked,
            |src, from| find_at(&ANY_PUNCTUATION, src, from),
            |units| "+".repeat(units),
        );
        replace_matches(
            &masked,
            |src, from| find_at_starts(&BLOCK_SKIP, src, from, &['[', '<']),
            bracket_mask,
        )
    }

    fn hide_references(&self, src: &str, ahead: &mut Ahead) -> String {
        if self.links.is_empty() || !src.contains('[') {
            return src.to_string();
        }
        let labels = &ahead.links().labels;
        let mut masked = String::with_capacity(src.len());
        let mut done = 0;
        let mut pos = 0;
        while let Some(index) = src[pos..].find(['!', '[']) {
            let at = pos + index;
            let Some(end) = labels.reference(at).and_then(|r| r.end_in_text(src)) else {
                pos = at + 1;
                continue;
            };
            pos = end;
            let text = &src[at..end];
            let label = &text[text.rfind('[').map_or(0, |i| i + 1)..text.len() - 1];
            if self.links.contains_key(label) {
                masked.push_str(&src[done..at]);
                masked.push_str(&bracket_mask(js::utf16_len(text)));
                done = end;
            }
        }
        masked.push_str(&src[done..]);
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
        let mut ahead = Ahead::boxed(src);
        let mut rest = src;
        while let Some(at) = rest.find(['\\', '`', '<', '[', '$']) {
            hidden.push_str(&rest[..at]);
            rest = &rest[at..];
            let at = ahead.offset_of(rest);
            let end_of = |regex: &Regex| captures(regex, rest)?.get(0).map(|m| m.end());
            let (end, hide) = match rest.as_bytes()[0] {
                b'\\' => (end_of(&ESCAPE), false),
                b'`' => {
                    let end = |code: Range<usize>| code.end + (code.start - at) - at;
                    (ahead.code_span(at).map(end), true)
                }
                b'<' if ahead.is_open_tag(at) => (None, false),
                b'<' => (end_of(&TAG_RULE).or_else(|| end_of(&AUTOLINK)), false),
                b'$' => (end_of(&INLINE_MATH), false),
                _ => match Self::wikilink(rest, &mut ahead) {
                    Some(token) => (Some(token.raw.len()), false),
                    None => {
                        let link = link_parts(ahead.links(), src, at);
                        (link.map(|link| link.raw.len()), true)
                    }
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

    // What may hold more inline text, apart from the rest, whose frames are big.
    #[inline(never)]
    fn nesting_token(
        &mut self,
        ahead: &mut Ahead,
        delimiters: Option<&Delimiters>,
        at: usize,
        prev: Prev,
    ) -> Option<Box<Token>> {
        let rest = &ahead.src[at..];
        let first = rest.chars().next()?;
        if let Some(token) = self.extension_token(first, rest, ahead) {
            return Some(token);
        }
        match first {
            '[' | '!' => self.link(ahead, at).or_else(|| self.reflink(ahead, at)),
            '*' | '_' | '~' => self.delimited(ahead, delimiters?, at, prev),
            _ => None,
        }
    }

    #[inline(never)]
    fn leaf_token(&mut self, ahead: &mut Ahead, at: usize) -> Option<Box<Token>> {
        let rest = &ahead.src[at..];
        let token = match rest.chars().next()? {
            '\\' => Self::escape(rest).or_else(|| Self::line_break(ahead, at)),
            ' ' => Self::line_break(ahead, at),
            '`' => Self::codespan(ahead, at),
            '<' => self.tag(ahead, at).or_else(|| Self::autolink(rest)),
            _ => None,
        };
        token
            .or_else(|| (!self.in_link).then(|| Self::url(ahead, at)).flatten())
            .map(Box::new)
    }

    fn extension_token(
        &mut self,
        first: char,
        rest: &str,
        ahead: &mut Ahead,
    ) -> Option<Box<Token>> {
        (self.use_extensions && matches!(first, '<' | '[' | '$'))
            .then(|| self.inline_extension(rest, ahead))?
    }

    // marked's `br` rule: ` {2,}` or a backslash before a line end that more text follows.
    fn line_break(ahead: &mut Ahead, at: usize) -> Option<Token> {
        let rest = &ahead.src[at..];
        let marks = match ahead.spaces_end(at) - at {
            0 => usize::from(rest.starts_with('\\')),
            1 => 0,
            spaces => spaces,
        };
        let end = marks + 1;
        (marks > 0 && rest[marks..].starts_with('\n') && at + end < ahead.trimmed_end())
            .then(|| Token::new(Kind::Br, &rest[..end]))
    }

    fn tag(&mut self, ahead: &mut Ahead, at: usize) -> Option<Token> {
        if ahead.is_open_tag(at) {
            return None;
        }
        let src = &ahead.src[at..];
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

    fn link(&mut self, ahead: &mut Ahead, at: usize) -> Option<Box<Token>> {
        let src = ahead.src;
        let link = link_parts(ahead.links(), src, at)?;
        let target = LinkDef {
            href: remove_escapes(&link.href),
            title: (!link.title.is_empty()).then(|| remove_escapes(&link.title)),
            ..LinkDef::default()
        };
        Some(self.output_link(&link.raw, &link.label, &target))
    }

    fn output_link(&mut self, raw: &str, label: &str, link: &LinkDef) -> Box<Token> {
        let kind = if raw.starts_with('!') {
            Kind::Image
        } else {
            Kind::Link
        };
        let mut token = Box::new(link_text(kind, raw, label));
        token.href = link.href.clone();
        token.title = link.title.clone().filter(|t| !t.is_empty());

        // Escapes stay, where marked drops those of brackets and reads `\[a\](b)` as a link.
        self.in_link = true;
        token.tokens = shared(self.inline_tokens(label));
        self.in_link = false;

        link.uses.set(Uses {
            as_inline_link: true,
            ..link.uses.get()
        });
        token.uses = Some(link.uses.clone());
        if is_plain_link(&token) {
            note_written(&token);
        }
        token
    }

    fn reflink(&mut self, ahead: &mut Ahead, at: usize) -> Option<Box<Token>> {
        let src = ahead.src;
        let labels = &ahead.links().labels;
        let reference = labels.reference(at)?;
        let link = match self.links.get(&labels.key(&reference)) {
            Some(link) if link.uses.get().too_long => LinkDef {
                uses: link.uses.clone(),
                ..LinkDef::default()
            },
            Some(link) => link.clone(),
            None => {
                let first = &src[at..at + 1];
                return Some(Box::new(link_text(Kind::Text, first, first)));
            }
        };
        let Reference { label, end, .. } = reference;
        Some(self.output_link(&src[at..end], &src[label], &link))
    }

    // Gives every reference in `src` an address, for text read apart from its note.
    pub(crate) fn define_references(&mut self, src: &str, href: &str) {
        let labels = Labels::new(src);
        for (at, _) in src.match_indices('[') {
            let Some(reference) = labels.reference(at) else {
                continue;
            };
            let link = LinkDef {
                href: href.to_string(),
                ..LinkDef::default()
            };
            self.links.insert(labels.key(&reference), link);
        }
    }

    // marked's `emStrong` and `del`, at the delimiter at `at`.
    fn delimited(
        &mut self,
        ahead: &mut Ahead,
        delimiters: &Delimiters,
        at: usize,
        prev: Prev,
    ) -> Option<Box<Token>> {
        // Past it, the text stays plain, as each level is lexed anew.
        if self.depth >= MAX_NESTING {
            return None;
        }
        let src = ahead.src;
        let mark = src[at..].chars().next()?;
        let after = ahead.delimiter_end(at, mark);
        let length = after - at;
        let next = src[after..].chars().next()?;
        let class = match CharClass::of(next) {
            CharClass::Space => return None,
            // marked reads it as a letter after `*` and `_`.
            CharClass::Punctuation if next == '~' => CharClass::Letter,
            class => class,
        };
        let may_open = match class {
            CharClass::Punctuation => matches!(prev, Prev::None) || prev.is_punctuation(),
            _ => mark != '_' || !prev.is_alphanumeric(),
        };
        let delimiter = Delimiter::of(mark, length)?;
        if !may_open {
            return None;
        }
        let (end, taken) = delimiters.closing(delimiter, length, after)?;
        let raw = &src[at..end];
        let (kind, inner) = if mark == '~' {
            (Kind::Del, strip_ends(raw, length))
        } else if length.min(taken) % 2 == 1 {
            (Kind::Em, strip_ends(raw, 1))
        } else {
            (Kind::Strong, strip_ends(raw, 2))
        };
        self.depth += 1;
        let children = self.inline_tokens(inner);
        self.depth -= 1;
        let mut token = Box::new(link_text(kind, raw, inner));
        token.tokens = shared(children);
        Some(token)
    }

    fn codespan(ahead: &mut Ahead, at: usize) -> Option<Token> {
        let code = ahead.code_span(at)?;
        let end = code.end + (code.start - at);
        let mut text = ahead.src[code].replace('\n', " ");
        let has_non_space = text.contains(|c| c != ' ');
        if has_non_space && text.starts_with(' ') && text.ends_with(' ') {
            text = text[1..text.len() - 1].to_string();
        }
        Some(link_text(Kind::Codespan, &ahead.src[at..end], &text))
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

    fn url(ahead: &mut Ahead, at: usize) -> Option<Token> {
        if !starts_url(&ahead.src[at..]) && !ahead.starts_address(at) {
            return None;
        }
        let src = &ahead.src[at..ahead.url_end(at)];
        let caps = captures(&URL, src)?;
        let mut whole = group(&caps, 0)?;
        let href = if group(&caps, 2) == Some("@") {
            format!("mailto:{whole}")
        } else {
            whole = trim_url_end(whole);
            if group(&caps, 1) == Some("www.") {
                format!("http://{whole}")
            } else {
                whole.to_string()
            }
        };
        let mut token = link_text(Kind::Link, whole, whole);
        token.href = href;
        token.tokens = shared(vec![link_text(Kind::Text, whole, whole)]);
        Some(token)
    }
}

// Adds `token`, or joins its text to the text before it.
fn push_token(tokens: &mut Vec<Token>, token: Token) {
    match tokens.last_mut() {
        Some(last) if token.kind == Kind::Text && last.kind == Kind::Text => {
            // What `Token::new` counted but for its text.
            meter::release(2 * size_of::<Token>());
            last.raw.push_str(&token.raw);
            last.text.push_str(&token.text);
        }
        _ => tokens.push(token),
    }
}

// `src` with each match `find` gives replaced by what `mask` makes of its UTF-16 length.
fn replace_matches<'s>(
    src: &'s str,
    find: impl Fn(&'s str, usize) -> Option<Captures<'s>>,
    mask: impl Fn(usize) -> String,
) -> String {
    let mut masked = String::with_capacity(src.len());
    let mut done = 0;
    while let Some(found) = find(src, done).and_then(|caps| caps.get(0)) {
        masked.push_str(&src[done..found.start()]);
        masked.push_str(&mask(js::utf16_len(found.as_str())));
        done = found.end();
    }
    masked.push_str(&src[done..]);
    masked
}

// Whether `src` starts as an address marked links without `<>`.
fn starts_url(src: &str) -> bool {
    let scheme_end = ["http://", "https://", "ftp://"].iter().find_map(|scheme| {
        let start = src.get(..scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then_some(scheme.len())
    });
    let host = scheme_end.map_or_else(|| src.strip_prefix("www."), |end| Some(&src[end..]));
    host.is_some_and(|host| host.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-'))
}

// `url` without its final punctuation and entities (marked's `_backpedal`). Its parentheses
// are all closed.
fn trim_url_end(url: &str) -> &str {
    let mut closed = 0;
    while let Some(open) = url[closed..].find('(') {
        let Some(close) = url[closed + open..].find(')') else {
            break;
        };
        closed += open + close + 1;
    }
    let (closed, tail) = url.split_at(closed);
    let mut kept = tail;
    loop {
        let entity = kept.strip_suffix(';').and_then(|entity| {
            let name = entity.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
            (name.len() < entity.len()).then(|| name.strip_suffix('&'))?
        });
        let trimmed = entity.or_else(|| {
            kept.strip_suffix(['?', '!', '.', ',', ':', ';', '*', '_', '\'', '"', '~', ')'])
        });
        let Some(trimmed) = trimmed else {
            return &url[..closed.len() + kept.len()];
        };
        kept = trimmed;
    }
}

// Notes that `token` is saved as written, so the definitions named in it have to stay.
fn note_written(token: &Token) {
    if let Some(uses) = &token.uses {
        uses.set(Uses {
            as_written: true,
            ..uses.get()
        });
    }
    token.tokens.borrow().iter().for_each(note_written);
}

// A tag up to its closing one is saved as written.
fn note_html_pairs(tokens: &[Token]) {
    let closing = closing_tags(tokens);
    let mut index = 0;
    while index < tokens.len() {
        if let Some(close_at) = closing[index] {
            tokens[index..close_at].iter().for_each(note_written);
            index = close_at;
        }
        index += 1;
    }
}

// For each opening tag in `tokens`, the index of the closing tag that pairs with it.
pub(crate) fn closing_tags(tokens: &[Token]) -> Vec<Option<usize>> {
    let opens = |token: &Token| {
        if token.kind != Kind::Html || token.raw.ends_with("/>") {
            return None;
        }
        let caps = captures(&HTML_OPEN, &token.raw)?;
        Some(group(&caps, 1)?.to_ascii_lowercase())
    };
    let names: Vec<Option<String>> = tokens.iter().map(opens).collect();
    let lengths: BTreeSet<usize> = names.iter().flatten().map(String::len).collect();
    let mut closing = vec![None; tokens.len()];
    // The nearest closing tag from the token at hand on, by the names it closes.
    let mut nearest = HashMap::new();
    for (index, token) in tokens.iter().enumerate().rev() {
        if let Some(name) = &names[index] {
            closing[index] = nearest.get(name).copied();
        } else if !lengths.is_empty()
            && token.kind == Kind::Html
            && let Some(caps) = captures(&HTML_CLOSE, &token.raw)
            && let Some(name) = group(&caps, 1)
        {
            let name = name.to_ascii_lowercase();
            let is_word = |c: Option<&u8>| c.is_some_and(|c| *c != b'-');
            // As marked matches, `</a-b>` closes `<a>` too.
            let is_closed = |length: &usize| {
                let bytes = name.as_bytes();
                is_word(bytes.get(*length)) != is_word(bytes.get(length - 1))
            };
            for length in lengths.range(..=name.len()).filter(|l| is_closed(l)) {
                nearest.insert(name[..*length].to_string(), index);
            }
        }
    }
    closing
}

// `raw.slice(n, -n)` for ASCII delimiters.
fn strip_ends(raw: &str, n: usize) -> &str {
    if raw.len() < 2 * n {
        return "";
    }
    &raw[n..raw.len() - n]
}
