// Tokens to document nodes, as `MarkdownManager.parse` and the extensions'
// `parseMarkdown` handlers do it.

use std::borrow::Cow;
use std::sync::LazyLock;

use crate::js::{self, Regex, WS, captures, group, re, test};
use crate::lexer::{Align, FENCE_LINE, Kind, Lexer, TASK_START, Token, closing_tags};
use crate::links::{definitions_as_paragraphs, is_kept_definition, is_plain_link};
use crate::meter;
use crate::model::{
    CalloutAttrs, CellAttrs, CodeBlockAttrs, DetailsAttrs, Document, FileEmbedAttrs, HeadingAttrs,
    LinkAttrs, Mark, MathAttrs, Node, NodeKind, OrderedListAttrs, ReviewAttrs, TaskItemAttrs,
    WikilinkAttrs,
};

// `/\n[^\S\n]*(?:\n[^\S\n]*)+$/`: blank lines a token swallowed at its end.
static TRAILING_BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| {
    let space = WS.replace(r"\n", "");
    re(&format!(r"\n[{space}]*(?:\n[{space}]*)+$"))
});
static TASK_ITEM_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^[{WS}]*[-+*][{WS}]+\[([ xX])\][{WS}]+([^\n]*)$")));
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| re(r"&(?:#([0-9]{1,7})|#[xX]([0-9a-fA-F]{1,6})|(lt|gt|quot|amp));"));

const NBSP_MARKDOWN: &str = "&nbsp;";
const NBSP: &str = "\u{A0}";

// Windows-1252 code points the HTML spec maps `&#128;`..`&#159;` to.
const WINDOWS_1252: [(u32, u32); 27] = [
    (128, 8364),
    (130, 8218),
    (131, 402),
    (132, 8222),
    (133, 8230),
    (134, 8224),
    (135, 8225),
    (136, 710),
    (137, 8240),
    (138, 352),
    (139, 8249),
    (140, 338),
    (142, 381),
    (145, 8216),
    (146, 8217),
    (147, 8220),
    (148, 8221),
    (149, 8226),
    (150, 8211),
    (151, 8212),
    (152, 732),
    (153, 8482),
    (154, 353),
    (155, 8250),
    (156, 339),
    (158, 382),
    (159, 376),
];

fn decode_code_point(value: u32) -> char {
    if value == 0 || value > 0x10FFFF || (0xD800..=0xDFFF).contains(&value) {
        return '\u{FFFD}';
    }
    let mapped = WINDOWS_1252
        .iter()
        .find(|(from, _)| *from == value)
        .map_or(value, |(_, to)| *to);
    char::from_u32(mapped).unwrap_or('\u{FFFD}')
}

// `decodeHtmlEntities` from @tiptap/core: the four named entities and numeric ones.
pub(crate) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut pos = 0;
    while let Some(caps) = js::find_at(&ENTITY, text, pos) {
        let Some(whole) = caps.get(0) else { break };
        out.push_str(&text[last..whole.start()]);
        if let Some(dec) = group(&caps, 1) {
            out.push(decode_code_point(dec.parse().unwrap_or(0)));
        } else if let Some(hex) = group(&caps, 2) {
            out.push(decode_code_point(u32::from_str_radix(hex, 16).unwrap_or(0)));
        } else {
            out.push_str(match group(&caps, 3) {
                Some("lt") => "<",
                Some("gt") => ">",
                Some("quot") => "\"",
                _ => "&",
            });
        }
        last = whole.end();
        pos = whole.end();
    }
    out.push_str(&text[last..]);
    out
}

fn node(kind: NodeKind) -> Node {
    // With what a growing list of nodes keeps free.
    meter::charge(2 * size_of::<Node>());
    Node::from(kind)
}

fn text(text: impl Into<String>) -> Node {
    let text = text.into();
    meter::charge(text.len());
    node(NodeKind::Text { text, marks: None })
}

// The source of a link kept as text.
fn plain_link(token: &Token) -> Node {
    node(NodeKind::Text {
        text: token.raw.clone(),
        marks: Some(vec![Mark::PlainLink]),
    })
}

fn paragraph(content: Vec<Node>) -> Node {
    node(NodeKind::Paragraph {
        content: Some(content),
    })
}

fn bare_paragraph() -> Node {
    node(NodeKind::Paragraph { content: None })
}

fn align_name(align: Option<Align>) -> Option<String> {
    align.map(|align| {
        match align {
            Align::Left => "left",
            Align::Right => "right",
            Align::Center => "center",
        }
        .to_string()
    })
}

// HTML is never parsed: it stays literal text (docs/03 §3).
fn html_as_text(html: &str, block: bool) -> Vec<Node> {
    let source = js::trim_end(html);
    if source.is_empty() {
        return Vec::new();
    }
    let content = with_wikilinks(source, source);
    if block {
        vec![paragraph(content)]
    } else {
        content
    }
}

// `text` with the links of `source`, the same text as written, as links: as text they would
// be escaped, and no longer hidden from a guest.
fn with_wikilinks(text: &str, source: &str) -> Vec<Node> {
    let mut content = Vec::new();
    let mut from = 0;
    for (start, link) in Lexer::wikilinks(source) {
        if start > from {
            content.push(self::text(&text[from..start]));
        }
        from = start + link.raw.len();
        content.push(wikilink(&link));
    }
    if from < text.len() {
        content.push(self::text(&text[from..]));
    }
    content
}

// A code span is one line once saved, so its links on a line of their own stay links.
fn code_span(token: &Token) -> Vec<Node> {
    if !token.raw.contains('\n') {
        return vec![text(token.text.clone())];
    }
    let source = token.raw.trim_matches('`');
    let padding = (source.len() - token.text.len()) / 2;
    with_wikilinks(&token.text, &source[padding..source.len() - padding])
}

fn wikilink(token: &Token) -> Node {
    node(NodeKind::Wikilink {
        attrs: WikilinkAttrs {
            target: token.target.clone(),
            alias: token.alias.clone(),
        },
        marks: None,
    })
}

fn ensure_leading_paragraph(mut content: Vec<Node>) -> Vec<Node> {
    if content
        .first()
        .is_some_and(|first| !matches!(first.kind, NodeKind::Paragraph { .. }))
    {
        content.insert(0, paragraph(Vec::new()));
    }
    content
}

// The `&nbsp;` of an item without text apart from text right under it, which was a lettered
// list to the writer.
fn split_empty_text(mut tokens: Vec<Token>) -> Vec<Token> {
    let Some(first) = tokens.first_mut() else {
        return tokens;
    };
    if !matches!(first.kind, Kind::Paragraph | Kind::Text) {
        return tokens;
    }
    let rest = first.raw.strip_prefix("&nbsp;\n");
    let Some(rest) = rest.filter(|rest| !js::is_blank(rest)) else {
        return tokens;
    };
    first.raw = rest.to_string();
    let mut inline = first.tokens.borrow().clone();
    let Some(text) = inline.first_mut() else {
        return tokens;
    };
    for source in [&mut text.raw, &mut text.text] {
        if let Some(rest) = source.strip_prefix("&nbsp;\n") {
            *source = js::trim_start(rest).to_string();
        }
    }
    first.tokens = crate::lexer::shared(inline);
    let empty = Token::new(Kind::Paragraph, NBSP_MARKDOWN);
    tokens.insert(0, empty);
    tokens
}

// Lexed text in a list item becomes a paragraph: as a bare text node,
// text after a block in a tight item kept its escapes literally.
#[inline(never)]
fn text_as_paragraphs(tokens: &[Token]) -> Vec<Token> {
    split_empty_text(definitions_as_paragraphs(tokens).into_owned())
        .into_iter()
        .map(|mut token| {
            if token.kind == Kind::Text && !token.tokens.borrow().is_empty() {
                token.kind = Kind::Paragraph;
            }
            token
        })
        .collect()
}

// Splits trailing blank lines off tokens into their own space token.
#[inline(never)]
fn extract_absorbed_blank_lines(tokens: &[Token]) -> Vec<Cow<'_, Token>> {
    let mut out = Vec::with_capacity(tokens.len());
    for (index, token) in tokens.iter().enumerate() {
        let next_is_space = tokens
            .get(index + 1)
            .is_some_and(|next| next.kind == Kind::Space);
        if token.kind == Kind::Space || next_is_space {
            out.push(Cow::Borrowed(token));
            continue;
        }
        let Some(start) = js::find_at(&TRAILING_BLANK_LINES, &token.raw, 0)
            .and_then(|c| c.get(0))
            .map(|m| m.start())
        else {
            out.push(Cow::Borrowed(token));
            continue;
        };
        let mut trimmed = token.clone();
        trimmed.raw.truncate(start);
        out.push(Cow::Owned(trimmed));
        out.push(Cow::Owned(Token::new(Kind::Space, &token.raw[start..])));
    }
    out
}

fn mark_for(token: &Token) -> Option<Mark> {
    Some(match token.kind {
        Kind::Strong => Mark::Bold,
        Kind::Em => Mark::Italic,
        Kind::Del => Mark::Strike,
        Kind::Underline => Mark::Underline,
        Kind::Codespan => Mark::Code,
        Kind::Link => Mark::Link {
            attrs: LinkAttrs {
                href: token.href.clone(),
                title: token.title.clone(),
            },
        },
        Kind::ReviewHighlight => Mark::ReviewHighlight {
            attrs: ReviewAttrs {
                comment_id: token.comment_id.clone(),
            },
        },
        _ => return None,
    })
}

// `applyMarkToContent`: marks go on text nodes only, innermost first.
fn apply_mark(mark: &Mark, content: Vec<Node>) -> Vec<Node> {
    let address = match mark {
        Mark::Link { attrs } => attrs.href.len() + attrs.title.as_ref().map_or(0, String::len),
        _ => 0,
    };
    meter::charge(content.len() * (2 * size_of::<Mark>() + address));
    content
        .into_iter()
        .map(|mut child| {
            if let NodeKind::Text { marks, .. } = &mut child.kind {
                marks.get_or_insert_with(Vec::new).push(mark.clone());
            }
            child
        })
        .collect()
}

// `marksEqual`: same marks in any order.
fn marks_equal(a: &[Mark], b: &[Mark]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut used = vec![false; b.len()];
    a.iter().all(|mark| {
        match b
            .iter()
            .enumerate()
            .position(|(i, other)| !used[i] && other == mark)
        {
            Some(index) => {
                used[index] = true;
                true
            }
            None => false,
        }
    })
}

pub(crate) struct Parser {
    lexer: Lexer,
}

impl Parser {
    pub(crate) fn parse(markdown: &str) -> Document {
        let mut lexer = Lexer::new();
        let before = meter::held();
        let tokens = lexer.lex(markdown);
        let lexed = meter::held();
        let mut parser = Parser { lexer };
        let content = parser.parse_tokens(&tokens, true);
        meter::hold_only(before + meter::held() - lexed);
        Document { content }
    }

    // `parse` of a text whose blocks stand on their own (`Lexer::lex_apart`), a few at a time.
    // `each` gets the memory each part takes too, and returns what `lex_apart` asks for.
    pub(crate) fn parse_apart(
        markdown: &str,
        mut each: impl FnMut(Document, usize) -> Option<usize>,
    ) -> bool {
        Lexer::lex_apart(markdown, |lexer, tokens, goes_on| {
            let mut parser = Parser {
                lexer: std::mem::take(lexer),
            };
            let before = meter::held();
            let content = parser.parse_blocks(tokens, true, goes_on);
            *lexer = parser.lexer;
            each(Document { content }, meter::held() - before)
        })
    }

    fn parse_tokens(&mut self, tokens: &[Token], implicit_paragraphs: bool) -> Vec<Node> {
        self.parse_blocks(tokens, implicit_paragraphs, false)
    }

    // The nodes of `tokens`, with another block after them if it `goes_on`.
    fn parse_blocks(
        &mut self,
        tokens: &[Token],
        implicit_paragraphs: bool,
        goes_on: bool,
    ) -> Vec<Node> {
        let tokens = &*definitions_as_paragraphs(tokens);
        let tokens: Vec<Cow<'_, Token>> = if implicit_paragraphs {
            extract_absorbed_blank_lines(tokens)
        } else {
            tokens.iter().map(Cow::Borrowed).collect()
        };
        let non_space: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind != Kind::Space)
            .map(|(i, _)| i)
            .collect();
        let mut previous: Option<usize> = None;
        let mut pointer = 0;
        let mut out = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            while pointer < non_space.len() && non_space[pointer] < index {
                previous = Some(non_space[pointer]);
                pointer += 1;
            }
            if implicit_paragraphs && token.kind == Kind::Space {
                let separators = token.raw.matches("\n\n").count();
                let at_edge = previous.is_none() || (pointer >= non_space.len() && !goes_on);
                let count = if at_edge {
                    separators
                } else {
                    separators.saturating_sub(1)
                };
                meter::charge(count * size_of::<Node>());
                out.extend((0..count).map(|_| paragraph(Vec::new())));
                continue;
            }
            out.extend(self.parse_token(token, implicit_paragraphs));
        }
        out
    }

    fn parse_token(&mut self, token: &Token, implicit_paragraphs: bool) -> Vec<Node> {
        if token.kind == Kind::List {
            return self.parse_list_token(token);
        }
        match self.handle(token) {
            Some(nodes) if !nodes.is_empty() => nodes,
            _ => self.fallback(token, implicit_paragraphs),
        }
    }

    // `parseTokenWithHandlers`.
    fn parse_with_handlers(&mut self, token: &Token) -> Vec<Node> {
        match self.handle(token) {
            Some(nodes) if !nodes.is_empty() => nodes,
            _ => self.fallback(token, false),
        }
    }

    fn parse_list_token(&mut self, token: &Token) -> Vec<Node> {
        if !token.is_mixed() {
            return self.parse_with_handlers(token);
        }

        self.task_and_other_lists(token)
            .iter()
            .flat_map(|list| self.parse_token(list, false))
            .collect()
    }

    // Each run of tasks and each of other items as a list of its own.
    #[inline(never)]
    fn task_and_other_lists(&mut self, token: &Token) -> Vec<Token> {
        // Never the whole token per run, as many short runs would copy every item each time.
        let list_of = |task: bool| {
            let mut list = Token::new(if task { Kind::TaskList } else { Kind::List }, "");
            list.depth = token.depth;
            list.ordered = token.ordered;
            list.start = token.start;
            list.loose = token.loose;
            list.type_marker = token.type_marker.clone();
            list
        };
        let mut lists: Vec<(bool, Token)> = Vec::new();
        for item in &token.items {
            let task = item.is_task_item();
            let processed = if task {
                self.rebuild_task_item(item, token.depth)
            } else {
                item.clone()
            };
            if lists.last().is_none_or(|(kind, _)| *kind != task) {
                lists.push((task, list_of(task)));
            }
            if let Some((_, list)) = lists.last_mut() {
                list.items.push(processed);
            }
        }
        lists.into_iter().map(|(_, list)| list).collect()
    }

    // A task line inside a marked list in `depth` containers, rebuilt from its raw text.
    fn rebuild_task_item(&mut self, item: &Token, depth: usize) -> Token {
        let source = if item.raw.is_empty() {
            &item.text
        } else {
            &item.raw
        };
        let lines: Vec<&str> = source.split('\n').collect();
        let mut main = captures(&TASK_ITEM_LINE, lines[0])
            // As the JS codec, whose rule for this line stops at these separators.
            .and_then(|c| group(&c, 2).map(|text| text.replace(['\u{2028}', '\u{2029}'], " ")))
            .unwrap_or_default();
        // A code fence on the marker line opens a block under an empty first line.
        let fence = test(&FENCE_LINE, &main).then(|| {
            let indent = lines[0].len() - js::trim_start(lines[0]).len();
            format!("{}  {}", &lines[0][..indent], std::mem::take(&mut main))
        });
        let nested: Vec<&str> = fence
            .as_deref()
            .into_iter()
            .chain(lines[1..].iter().copied())
            .collect();
        let checked = captures(&TASK_START, source)
            .is_some_and(|c| group(&c, 1) == Some("x") || group(&c, 1) == Some("X"));
        let mut nested_tokens = Vec::new();
        if !js::is_blank(&nested.join("\n")) {
            let min_indent = nested
                .iter()
                .filter(|line| !js::is_blank(line))
                .map(|line| js::utf16_len(line) - js::utf16_len(js::trim_start(line)))
                .min()
                .unwrap_or(0);
            let content = nested
                .iter()
                .map(|line| {
                    if js::is_blank(line) {
                        ""
                    } else {
                        &line[js::byte_at_utf16(line, min_indent)..]
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let content = js::trim(&content);
            if !content.is_empty() {
                nested_tokens = self.lexer.reread(&format!("{content}\n"), depth);
            }
        }
        let mut token = Token::new(Kind::TaskItem, "");
        token.checked = Some(checked);
        token.tokens = crate::lexer::shared(self.lexer.inline_tokens(&main));
        token.text = main;
        token.nested_tokens = Some(nested_tokens);
        token
    }

    // The extensions' `parseMarkdown` handlers; `None` when none applies.
    fn handle(&mut self, token: &Token) -> Option<Vec<Node>> {
        let tokens = token.tokens.borrow();
        let kind = match token.kind {
            Kind::Paragraph => {
                let content = self.parse_inline(&tokens);
                let is_nbsp = |s: &str| s == NBSP_MARKDOWN || s == NBSP;
                let empty_marker = tokens.len() == 1
                    && tokens[0].kind == Kind::Text
                    && (is_nbsp(&tokens[0].raw) || is_nbsp(&tokens[0].text))
                    && content.len() == 1
                    && matches!(&content[0].kind, NodeKind::Text { text, .. } if is_nbsp(text));
                NodeKind::Paragraph {
                    content: Some(if empty_marker { Vec::new() } else { content }),
                }
            }
            Kind::Heading => NodeKind::Heading {
                attrs: HeadingAttrs {
                    level: token.depth.clamp(1, 6) as u8,
                },
                content: Some(self.parse_inline(&tokens)),
            },
            Kind::Blockquote => NodeKind::Blockquote {
                content: Some(self.parse_tokens(&tokens, true)),
            },
            Kind::Callout => {
                let children = self.parse_tokens(&tokens, true);
                NodeKind::Callout {
                    attrs: CalloutAttrs {
                        kind: token.callout_kind.clone(),
                        title: token.text.clone(),
                    },
                    content: Some(if children.is_empty() {
                        vec![bare_paragraph()]
                    } else {
                        children
                    }),
                }
            }
            Kind::Details => {
                let body = self.parse_tokens(&tokens, true);
                let summary = token.summary.as_ref().map(|summary| summary.borrow());
                let summary = summary.as_deref().map_or(&[][..], Vec::as_slice);
                NodeKind::Details {
                    attrs: DetailsAttrs { open: false },
                    content: Some(vec![
                        node(NodeKind::DetailsSummary {
                            content: Some(self.parse_inline(summary)),
                        }),
                        node(NodeKind::DetailsContent {
                            content: Some(if body.is_empty() {
                                vec![bare_paragraph()]
                            } else {
                                body
                            }),
                        }),
                    ]),
                }
            }
            Kind::ListItem => return Some(vec![self.list_item(token, &tokens)]),
            Kind::List if token.ordered => NodeKind::OrderedList {
                attrs: {
                    let start = token.start.unwrap_or(1);
                    let attrs = OrderedListAttrs {
                        start: (start != 1).then_some(start),
                        marker: token.type_marker.clone().filter(|m| !m.is_empty()),
                    };
                    (attrs.start.is_some() || attrs.marker.is_some()).then_some(attrs)
                },
                content: Some(
                    token
                        .items
                        .iter()
                        .map(|item| self.ordered_list_item(item))
                        .collect(),
                ),
            },
            Kind::List => NodeKind::BulletList {
                content: Some(
                    token
                        .items
                        .iter()
                        .flat_map(|item| self.parse_token(item, false))
                        .collect(),
                ),
            },
            Kind::TaskList => NodeKind::TaskList {
                content: Some(
                    token
                        .items
                        .iter()
                        .flat_map(|item| self.parse_token(item, false))
                        .collect(),
                ),
            },
            Kind::TaskItem => {
                let mut content = vec![paragraph(self.parse_inline(&tokens))];
                if let Some(nested) = token
                    .nested_tokens
                    .as_ref()
                    .filter(|nested| !nested.is_empty())
                {
                    content.extend(self.parse_tokens(nested, false));
                }
                NodeKind::TaskItem {
                    attrs: TaskItemAttrs {
                        checked: token.checked.unwrap_or(false),
                    },
                    content: Some(content),
                }
            }
            Kind::Code => NodeKind::CodeBlock {
                attrs: CodeBlockAttrs {
                    language: token.lang.clone().filter(|lang| !lang.is_empty()),
                    source: token.source,
                },
                content: Some(if token.text.is_empty() {
                    Vec::new()
                } else {
                    vec![text(token.text.clone())]
                }),
            },
            Kind::Hr => NodeKind::HorizontalRule {},
            Kind::Text => NodeKind::Text {
                text: token.text.clone(),
                marks: None,
            },
            Kind::Table => return Some(vec![self.table(token)]),
            Kind::BlockMath => NodeKind::BlockMath {
                attrs: MathAttrs {
                    latex: token.latex.clone(),
                },
            },
            Kind::FileEmbed => NodeKind::FileEmbed {
                attrs: FileEmbedAttrs {
                    src: token.src.clone(),
                    name: token.name.clone(),
                },
            },
            Kind::Br => NodeKind::HardBreak { marks: None },
            Kind::InlineMath => NodeKind::InlineMath {
                attrs: MathAttrs {
                    latex: token.latex.clone(),
                },
                marks: None,
            },
            Kind::Wikilink => return Some(vec![wikilink(token)]),
            // Marks at block level keep their content and lose the mark, as in JS.
            Kind::Strong
            | Kind::Em
            | Kind::Del
            | Kind::Underline
            | Kind::ReviewHighlight
            | Kind::Link
            | Kind::Image => {
                return Some(self.mark_content(token, &tokens));
            }
            Kind::Codespan => return Some(vec![text(token.text.clone())]),
            _ => return None,
        };
        Some(vec![node(kind)])
    }

    fn mark_content(&mut self, token: &Token, tokens: &[Token]) -> Vec<Node> {
        if is_plain_link(token) {
            return vec![plain_link(token)];
        }
        self.parse_inline(tokens)
    }

    // `parseFallbackToken`.
    fn fallback(&mut self, token: &Token, implicit_paragraphs: bool) -> Vec<Node> {
        let tokens = token.tokens.borrow();
        match token.kind {
            Kind::Paragraph => vec![paragraph(self.parse_inline(&tokens))],
            Kind::Html => html_as_text(
                if token.text.is_empty() {
                    &token.raw
                } else {
                    &token.text
                },
                token.block,
            ),
            Kind::Escape => vec![text(token.text.clone())],
            Kind::Space => Vec::new(),
            _ => self.parse_tokens(&tokens, implicit_paragraphs),
        }
    }

    fn list_item(&mut self, token: &Token, tokens: &[Token]) -> Node {
        let item = |content| {
            node(NodeKind::ListItem {
                content: Some(content),
            })
        };
        let mut content = Vec::new();
        if let Some(first) = tokens.first() {
            let same_line_ordered = !token.text.is_empty()
                && tokens.len() == 1
                && first.kind == Kind::List
                && first.ordered
                && first.raw == token.text;
            if same_line_ordered {
                let inline = self.lexer.inline_tokens(&token.text);
                return item(vec![paragraph(self.parse_inline(&inline))]);
            }
        }
        let tokens = &text_as_paragraphs(tokens);
        if let Some(first) = tokens.first() {
            let first_tokens = first.tokens.borrow();
            if tokens.iter().any(|t| t.kind == Kind::Paragraph) {
                content = self.parse_tokens(tokens, true);
            } else if first.kind == Kind::Text && !first_tokens.is_empty() {
                content = vec![paragraph(self.parse_inline(&first_tokens))];
                if tokens.len() > 1 {
                    content.extend(self.parse_tokens(&tokens[1..], true));
                }
            } else {
                content = self.parse_tokens(tokens, true);
            }
        }
        if content.is_empty() {
            content = vec![paragraph(Vec::new())];
        }
        item(ensure_leading_paragraph(content))
    }

    // `parseListItems` of the ordered list.
    fn ordered_list_item(&mut self, item: &Token) -> Node {
        let tokens = text_as_paragraphs(&item.tokens.borrow());
        let mut content: Vec<Node> = tokens
            .iter()
            .flat_map(|token| self.parse_token(token, false))
            .collect();
        // An empty item (`1.`) or one opening with a block still gets its leading
        // paragraph, as bullet items do: the schema needs one and the writer expects it.
        // A definition is no item text either.
        let defines = item.tokens.borrow().first().is_some_and(is_kept_definition);
        if content.is_empty() || defines {
            content.insert(0, paragraph(Vec::new()));
        }
        node(NodeKind::ListItem {
            content: Some(ensure_leading_paragraph(content)),
        })
    }

    fn table(&mut self, token: &Token) -> Node {
        let cell = |parser: &mut Self, header: bool, index: usize, cell_tokens: &[Token]| {
            let align = align_name(token.align.get(index).copied().flatten());
            let width = token
                .widths
                .as_ref()
                .and_then(|w| w.get(index).copied().flatten())
                .filter(|w| *w != 0.0);
            let attrs = (align.is_some() || width.is_some()).then(|| CellAttrs {
                align,
                colwidth: width.map(|w| vec![Some(w)]),
                colspan: None,
            });
            let content = Some(vec![paragraph(parser.parse_inline(cell_tokens))]);
            node(if header {
                NodeKind::TableHeader { attrs, content }
            } else {
                NodeKind::TableCell { attrs, content }
            })
        };
        let mut rows = Vec::new();
        let header: Vec<Node> = token
            .header
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let tokens = c.tokens.borrow();
                cell(self, true, index, &tokens)
            })
            .collect();
        rows.push(node(NodeKind::TableRow {
            content: Some(header),
        }));
        for row in &token.rows {
            let cells: Vec<Node> = row
                .iter()
                .enumerate()
                .map(|(index, c)| {
                    let tokens = c.tokens.borrow();
                    cell(self, false, index, &tokens)
                })
                .collect();
            rows.push(node(NodeKind::TableRow {
                content: Some(cells),
            }));
        }
        node(NodeKind::Table {
            content: Some(rows),
        })
    }

    // `parseInlineTokens`, then adjacent text with equal marks merged.
    fn parse_inline(&mut self, tokens: &[Token]) -> Vec<Node> {
        let closing = closing_tags(tokens);
        let mut result: Vec<Node> = Vec::new();
        let mut index = 0;
        while index < tokens.len() {
            let token = &tokens[index];
            match token.kind {
                _ if is_plain_link(token) => result.push(plain_link(token)),
                Kind::Text if token.text.is_empty() => {}
                Kind::Text => result.push(text(decode_entities(&token.text))),
                Kind::Escape => result.push(text(token.text.clone())),
                Kind::Html => {
                    if let Some(close_at) = closing[index] {
                        let merged: String = tokens[index..=close_at]
                            .iter()
                            .map(|t| {
                                if t.raw.is_empty() {
                                    t.text.as_str()
                                } else {
                                    t.raw.as_str()
                                }
                            })
                            .collect();
                        result.extend(html_as_text(&merged, false));
                        index = close_at + 1;
                        continue;
                    }
                    result.extend(html_as_text(
                        if token.text.is_empty() {
                            &token.raw
                        } else {
                            &token.text
                        },
                        token.block,
                    ));
                }
                _ => {
                    let children = token.tokens.borrow();
                    if let Some(mark) = mark_for(token) {
                        let content = if token.kind == Kind::Codespan {
                            code_span(token)
                        } else {
                            self.parse_inline(&children)
                        };
                        result.extend(apply_mark(&mark, content));
                    } else if matches!(token.kind, Kind::Br | Kind::InlineMath | Kind::Wikilink) {
                        result.extend(self.handle(token).unwrap_or_default());
                    } else {
                        result.extend(self.parse_inline(&children));
                    }
                }
            }
            index += 1;
        }
        let mut merged: Vec<Node> = Vec::with_capacity(result.len());
        for item in result {
            if let Some(last) = merged.last_mut()
                && let (
                    NodeKind::Text {
                        text: last_text,
                        marks: last_marks,
                    },
                    NodeKind::Text { text, marks },
                ) = (&mut last.kind, &item.kind)
                && marks_equal(
                    last_marks.as_deref().unwrap_or(&[]),
                    marks.as_deref().unwrap_or(&[]),
                )
            {
                last_text.push_str(text);
                continue;
            }
            merged.push(item);
        }
        merged
    }
}
