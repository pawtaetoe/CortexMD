// Links kept as text with the `plainLink` mark, and saved as written:
// - links no app opens: any scheme but http, https and mailto (docs/03 §3, Untrusted Markdown);
// - links with nothing to click, `[](address)`;
// - links whose address, or one inside them, no text would carry, `[$x$](address)`;
// - images, which the apps load only when the reader asks: that tells their server the note
//   was opened;
// - references to a definition so long and so often used that inline links would fill the note;
// - definitions, unless every reference to them is written as an inline link.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{self, re, test};
use crate::lexer::{self, Kind, Lexer, Token};
use crate::model::{Mark, Node, NodeKind};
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

// Whether inline `token` is a link, image or definition kept as text.
pub(crate) fn is_plain_link(token: &Token) -> bool {
    match token.kind {
        Kind::Image | Kind::Def => true,
        Kind::Link => {
            token.saved_uses().too_long
                || js::is_blank(&token.text)
                || !is_safe_href(&token.href)
                || loses_address(token)
        }
        // An address without slashes, like `<tel:1>`, also reads as a tag.
        Kind::Html => {
            lexer::autolink_address(&token.raw).is_some_and(|address| !is_safe_href(address))
        }
        _ => false,
    }
}

// Whether the text of `link` would not carry its address, or that of a link inside it: text
// keeps one address, and formulas and wikilinks keep none.
fn loses_address(link: &Token) -> bool {
    let tokens = link.tokens.borrow();
    !tokens.iter().any(carries_address) || tokens.iter().any(|token| holds_other_link(token, link))
}

fn carries_address(token: &Token) -> bool {
    match token.kind {
        Kind::Text => !js::is_blank(&token.text),
        Kind::InlineMath | Kind::Wikilink | Kind::Br => false,
        Kind::Strong | Kind::Em | Kind::Del | Kind::Underline | Kind::ReviewHighlight => {
            token.tokens.borrow().iter().any(carries_address)
        }
        _ => true,
    }
}

// Whether `token` is or holds a link to elsewhere than `link`. An autolink shows its address.
fn holds_other_link(token: &Token, link: &Token) -> bool {
    match token.kind {
        Kind::Link => {
            token.raw.starts_with('[')
                && (&token.href, &token.title) != (&link.href, &link.title)
                && !is_plain_link(token)
        }
        Kind::Strong | Kind::Em | Kind::Del | Kind::Underline | Kind::ReviewHighlight => token
            .tokens
            .borrow()
            .iter()
            .any(|token| holds_other_link(token, link)),
        _ => false,
    }
}

// Whether `token` is a definition the note still needs, or that nothing refers to.
pub(crate) fn is_kept_definition(token: &Token) -> bool {
    token.kind == Kind::Def && {
        let uses = token.saved_uses();
        uses.as_written || !uses.as_inline_link
    }
}

// Whether `source` still reads as nothing but such links; edited text may not.
pub(crate) fn reads_as_plain_links(source: &str) -> bool {
    let mut lexer = Lexer::new();
    lexer.define_references(source, "plain:");
    let tokens = lexer.inline_tokens(source);
    !tokens.is_empty() && tokens.iter().all(is_plain_link)
}

// Whether `source` still reads as nothing but definitions.
pub(crate) fn reads_as_definitions(source: &str) -> bool {
    let tokens = Lexer::new().lex(source);
    !tokens.is_empty() && tokens.iter().all(|token| token.kind == Kind::Def)
}

// Kept definitions as paragraphs, joined with the text on the next line.
pub(crate) fn definitions_as_paragraphs(tokens: &[Token]) -> Cow<'_, [Token]> {
    if !tokens.iter().any(is_kept_definition) {
        return Cow::Borrowed(tokens);
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.iter().peekable();
    while let Some(token) = tokens.next() {
        if !is_kept_definition(token) {
            out.push(token.clone());
            continue;
        }
        let mut raw = token.raw.clone();
        let is_next_line = |raw: &str| !raw.ends_with("\n\n");
        while let Some(next) = tokens.next_if(|next| is_next_line(&raw) && is_kept_definition(next))
        {
            raw.push_str(&next.raw);
        }
        // Spaces around it stand apart, as a mark keeps none at its ends.
        let source = js::trim(&raw);
        let (indent, trailing) = raw.split_once(source).unwrap_or_default();
        let mut inline = vec![
            text_token(indent),
            Token::new(Kind::Def, source),
            text_token(trailing.trim_end_matches('\n')),
        ];
        let text = tokens.next_if(|next| {
            is_next_line(&raw) && matches!(next.kind, Kind::Paragraph | Kind::Text)
        });
        if let Some(text) = text {
            inline.push(text_token("\n"));
            // A break leading a paragraph reads as nothing.
            let tokens = text.tokens.borrow();
            let rest = tokens.iter().skip_while(|token| token.kind == Kind::Br);
            inline.extend(rest.cloned());
            raw.push_str(&text.raw);
        }
        let mut paragraph = Token::new(Kind::Paragraph, raw);
        paragraph.tokens = lexer::shared(inline);
        out.push(paragraph);
    }
    Cow::Owned(out)
}

// The labels `nodes` define.
pub(crate) fn definition_labels(nodes: &[Node]) -> HashSet<String> {
    let mut labels = HashSet::new();
    collect_definition_labels(nodes, &mut labels);
    labels
}

fn collect_definition_labels(nodes: &[Node], labels: &mut HashSet<String>) {
    for node in nodes {
        if let NodeKind::Text { text, .. } = &node.kind {
            if text.contains("]:") && node.kind.marks().contains(&Mark::PlainLink) {
                labels.extend(Lexer::new().definition_labels(text));
            }
        } else if let Some(content) = node.kind.content() {
            collect_definition_labels(content, labels);
        }
    }
}

fn text_token(text: &str) -> Token {
    let mut token = Token::new(Kind::Text, text);
    token.text = text.to_string();
    token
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
