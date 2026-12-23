// Links no app opens: any scheme but http, https and mailto (docs/03 §3, Untrusted Markdown).
// They stay in the file as written, as text with the `plainLink` mark.

use std::borrow::Cow;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{self, re, test};
use crate::lexer::{self, Kind, Lexer, Token};
use crate::parse::decode_entities;

static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z][A-Za-z0-9+.\-]*:"));

// Whether a link to `href` may be opened: a web or mail address, or a relative one.
pub(crate) fn is_safe_href(href: &str) -> bool {
    // As a browser reads it: entities decoded, no leading spaces, tabs or line breaks.
    let address = decode_entities(href)
        .replace("&colon;", ":")
        .replace("&Tab;", "")
        .replace("&NewLine;", "")
        .replace(['\t', '\n', '\r'], "");
    let address = address.trim_start_matches(|c: char| c <= ' ');
    let Ok(Some(scheme)) = SCHEME.find(address) else {
        return true;
    };
    let scheme = scheme.as_str().to_ascii_lowercase();
    matches!(scheme.as_str(), "http:" | "https:" | "mailto:")
}

// Whether `token` is a link, image or definition no app opens.
pub(crate) fn is_plain_link(token: &Token) -> bool {
    match token.kind {
        Kind::Link | Kind::Image | Kind::Def => !is_safe_href(&token.href),
        // An address without slashes, like `<tel:1>`, also reads as a tag.
        Kind::Html => {
            lexer::autolink_address(&token.raw).is_some_and(|address| !is_safe_href(address))
        }
        _ => false,
    }
}

pub(crate) fn is_plain_definition(token: &Token) -> bool {
    token.kind == Kind::Def && is_plain_link(token)
}

// Whether `source` still reads as nothing but such links; edited text may not.
pub(crate) fn reads_as_plain_links(source: &str) -> bool {
    let mut lexer = Lexer::new();
    lexer.define_references(source, "plain:");
    let tokens = lexer.inline_tokens(source);
    !tokens.is_empty() && tokens.iter().all(is_plain_link)
}

// Whether `source` still reads as nothing but definitions of such links.
pub(crate) fn reads_as_plain_definitions(source: &str) -> bool {
    let tokens = Lexer::new().lex(source);
    !tokens.is_empty() && tokens.iter().all(is_plain_definition)
}

// Definitions of such links as paragraphs, joined with the text on the next line.
pub(crate) fn definitions_as_paragraphs(tokens: &[Token]) -> Cow<'_, [Token]> {
    if !tokens.iter().any(is_plain_definition) {
        return Cow::Borrowed(tokens);
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.iter().peekable();
    while let Some(token) = tokens.next() {
        if !is_plain_definition(token) {
            out.push(token.clone());
            continue;
        }
        let mut raw = token.raw.clone();
        let is_next_line = |raw: &str| !raw.ends_with("\n\n");
        while let Some(next) =
            tokens.next_if(|next| is_next_line(&raw) && is_plain_definition(next))
        {
            raw.push_str(&next.raw);
        }
        // Spaces around it stand apart, as a mark keeps none at its ends.
        let source = js::trim(&raw);
        let (indent, trailing) = raw.split_once(source).unwrap_or_default();
        let mut inline = vec![
            text_token(indent),
            Token {
                href: token.href.clone(),
                ..Token::new(Kind::Def, source)
            },
            text_token(trailing.trim_end_matches('\n')),
        ];
        let text = tokens.next_if(|next| {
            is_next_line(&raw) && matches!(next.kind, Kind::Paragraph | Kind::Text)
        });
        if let Some(text) = text {
            inline.push(text_token("\n"));
            inline.extend(text.tokens.borrow().iter().cloned());
            raw.push_str(&text.raw);
        }
        let mut paragraph = Token::new(Kind::Paragraph, raw);
        paragraph.tokens = lexer::shared(inline);
        out.push(paragraph);
    }
    Cow::Owned(out)
}

fn text_token(text: &str) -> Token {
    Token {
        text: text.to_string(),
        ..Token::new(Kind::Text, text)
    }
}

// Whether `text` right after the reference link `link` would turn it into another link or, at
// a paragraph's start, into a definition.
pub(crate) fn joins_reference(link: &str, text: &str, leads_paragraph: bool) -> bool {
    if !link.ends_with(']') || !text.starts_with(['(', ':']) {
        return false;
    }
    let joined = format!("{link}{text}");
    lexer::starts_inline_link(&joined) || (leads_paragraph && test(&lexer::rules::DEF, &joined))
}
