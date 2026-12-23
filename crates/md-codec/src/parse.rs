// Tokens to document nodes, as `MarkdownManager.parse` and the extensions'
// `parseMarkdown` handlers do it.

use std::borrow::Cow;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{self, DOT, WS, captures, group, re, test};
use crate::lexer::{Align, FENCE_LINE, Kind, Lexer, Token};
use crate::links::{definitions_as_paragraphs, is_plain_definition, is_plain_link};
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
static TASK_ITEM_START: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^([{WS}]*)[-+*][{WS}]+\[([ xX])\][{WS}]+")));
static TASK_ITEM_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^[{WS}]*[-+*][{WS}]+\[([ xX])\][{WS}]+({DOT}*)$")));
static HTML_OPEN: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^<[{WS}]*([A-Za-z0-9_-]+)(?:[{WS}]|>|/|$)")));
static HTML_CLOSE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^</[{WS}]*[A-Za-z0-9_-]+")));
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
    Node::from(kind)
}

fn text(text: impl Into<String>) -> Node {
    node(NodeKind::Text {
        text: text.into(),
        marks: None,
    })
}

// The source of a link no app opens.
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
fn html_as_text(html: &str, block: bool) -> Option<Node> {
    if js::is_blank(html) {
        return None;
    }
    let text = js::trim_end(html);
    if text.is_empty() {
        return None;
    }
    Some(if block {
        paragraph(vec![self::text(text)])
    } else {
        self::text(text)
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

// Lexed text in a list item becomes a paragraph: as a bare text node,
// text after a block in a tight item kept its escapes literally.
fn text_as_paragraphs(tokens: &[Token]) -> Vec<Token> {
    definitions_as_paragraphs(tokens)
        .into_owned()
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

fn without_plain_links(mut content: Vec<Node>) -> Vec<Node> {
    for child in &mut content {
        if let Some(marks) = child.kind.marks_mut() {
            *marks = marks
                .take()
                .map(|marks| {
                    let kept = marks.into_iter().filter(|mark| *mark != Mark::PlainLink);
                    kept.collect::<Vec<_>>()
                })
                .filter(|marks| !marks.is_empty());
        }
    }
    content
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
        let tokens = lexer.lex(markdown);
        let mut parser = Parser { lexer };
        Document {
            content: parser.parse_tokens(&tokens, true),
        }
    }

    fn parse_tokens(&mut self, tokens: &[Token], implicit_paragraphs: bool) -> Vec<Node> {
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
                let at_edge = previous.is_none() || pointer >= non_space.len();
                let count = if at_edge {
                    separators
                } else {
                    separators.saturating_sub(1)
                };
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
        let is_task = |item: &Token| {
            test(
                &TASK_ITEM_START,
                if item.raw.is_empty() {
                    &item.text
                } else {
                    &item.raw
                },
            )
        };
        let has_task = token.items.iter().any(is_task);
        let has_other = token.items.iter().any(|item| !is_task(item));
        if token.items.is_empty() || !has_task || !has_other {
            return self.parse_with_handlers(token);
        }

        let mut groups: Vec<(bool, Vec<Token>)> = Vec::new();
        for item in &token.items {
            let task = is_task(item);
            let processed = if task {
                self.rebuild_task_item(item)
            } else {
                item.clone()
            };
            match groups.last_mut() {
                Some((kind, items)) if *kind == task => items.push(processed),
                _ => groups.push((task, vec![processed])),
            }
        }
        let mut out = Vec::new();
        for (task, items) in groups {
            let mut sub = token.clone();
            sub.kind = if task { Kind::TaskList } else { Kind::List };
            sub.items = items;
            out.extend(self.parse_token(&sub, false));
        }
        out
    }

    // A task line inside a marked list, rebuilt from its raw text.
    fn rebuild_task_item(&mut self, item: &Token) -> Token {
        let source = if item.raw.is_empty() {
            &item.text
        } else {
            &item.raw
        };
        let lines: Vec<&str> = source.split('\n').collect();
        let mut main = captures(&TASK_ITEM_LINE, lines[0])
            .and_then(|c| group(&c, 2).map(str::to_string))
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
        let checked = captures(&TASK_ITEM_START, source)
            .is_some_and(|c| group(&c, 2) == Some("x") || group(&c, 2) == Some("X"));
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
                nested_tokens = Lexer::new().lex(&format!("{content}\n"));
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
                if tokens.len() == 1 && tokens[0].kind == Kind::Image && !is_plain_link(&tokens[0])
                {
                    return Some(self.parse_tokens(&tokens, false));
                }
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
                let summary = token.summary.borrow();
                NodeKind::Details {
                    attrs: DetailsAttrs { open: false },
                    content: Some(vec![
                        node(NodeKind::DetailsSummary {
                            content: Some(self.parse_inline(&summary)),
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
                    let start = token.start.filter(|start| *start != 0).unwrap_or(1);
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
            Kind::Wikilink => NodeKind::Wikilink {
                attrs: WikilinkAttrs {
                    target: token.target.clone(),
                    alias: token.alias.clone(),
                },
                marks: None,
            },
            // Marks at block level keep their content and lose the mark, as in JS.
            Kind::Strong
            | Kind::Em
            | Kind::Del
            | Kind::Underline
            | Kind::ReviewHighlight
            | Kind::Link => {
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
            )
            .into_iter()
            .collect(),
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
        let defines = item
            .tokens
            .borrow()
            .first()
            .is_some_and(is_plain_definition);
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
                    let raw = if token.raw.is_empty() {
                        token.text.as_str()
                    } else {
                        token.raw.as_str()
                    };
                    if let Some(close_at) = self.closing_html(tokens, index, raw) {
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
                            vec![text(token.text.clone())]
                        } else {
                            self.parse_inline(&children)
                        };
                        // The label's own escapes are gone by now, so a link inside one that
                        // has any may have been written as text.
                        let content = if token.kind == Kind::Link && token.raw.contains("\\[") {
                            without_plain_links(content)
                        } else {
                            content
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
        for item in result.into_iter().rev() {
            if let Some(next) = merged.last_mut()
                && let (
                    NodeKind::Text {
                        text: next_text,
                        marks: next_marks,
                    },
                    NodeKind::Text { text, marks },
                ) = (&mut next.kind, &item.kind)
                && marks_equal(
                    next_marks.as_deref().unwrap_or(&[]),
                    marks.as_deref().unwrap_or(&[]),
                )
            {
                *next_text = format!("{text}{next_text}");
                *next_marks = marks.clone();
                continue;
            }
            merged.push(item);
        }
        merged.reverse();
        merged
    }

    // Index of the closing tag that pairs with the opening tag at `index`.
    fn closing_html(&self, tokens: &[Token], index: usize, raw: &str) -> Option<usize> {
        if test(&HTML_CLOSE, raw) || raw.ends_with("/>") {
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
        tokens
            .iter()
            .enumerate()
            .skip(index + 1)
            .find_map(|(j, t)| {
                let t_raw = if t.raw.is_empty() { &t.text } else { &t.raw };
                (t.kind == Kind::Html && test(&closing, t_raw)).then_some(j)
            })
    }
}
