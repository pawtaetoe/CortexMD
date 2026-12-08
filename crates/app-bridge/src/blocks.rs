// md-codec's block document flattened for the read-only view: lists become indented items,
// quotes and callouts become rails on the blocks inside them.

use md_codec::{Mark, Node, NodeKind};

use crate::api::page::{Block, BlockKind, Rail, Span};

// Where a block sits: list nesting and the quotes and callouts around it.
#[derive(Clone, Default)]
struct Place {
    indent: u32,
    rails: Vec<Rail>,
}

impl Place {
    fn nested(&self) -> Self {
        Self {
            indent: self.indent + 1,
            rails: self.rails.clone(),
        }
    }

    fn railed(&self, callout: Option<String>) -> Self {
        let mut rails = self.rails.clone();
        rails.push(Rail { callout });
        Self {
            indent: self.indent,
            rails,
        }
    }
}

// The body's blocks, from md-codec's document of `markdown`.
pub(crate) fn blocks_of(markdown: &str) -> Vec<Block> {
    let mut flat = Flattener::default();
    flat.nodes(&md_codec::parse(markdown).content, &Place::default());
    flat.blocks
}

#[derive(Default)]
struct Flattener {
    blocks: Vec<Block>,
}

impl Flattener {
    fn push(&mut self, kind: BlockKind, spans: Vec<Span>, place: &Place) -> &mut Block {
        self.blocks.push(Block {
            kind,
            spans,
            level: 0,
            number: 0,
            checked: false,
            language: String::new(),
            cells: Vec::new(),
            header: false,
            indent: place.indent,
            rails: place.rails.clone(),
        });
        self.blocks.last_mut().expect("just pushed")
    }

    fn nodes(&mut self, nodes: &[Node], place: &Place) {
        for node in nodes {
            self.node(node, place);
        }
    }

    fn node(&mut self, node: &Node, place: &Place) {
        match &node.kind {
            NodeKind::Paragraph { content } => {
                self.push(BlockKind::Paragraph, spans(content), place);
            }
            NodeKind::Heading { attrs, content } => {
                self.push(BlockKind::Heading, spans(content), place).level =
                    attrs.level.clamp(1, 6);
            }
            NodeKind::Blockquote { content } => {
                self.nodes(children(content), &place.railed(None));
            }
            NodeKind::Callout { attrs, content } => {
                let inside = place.railed(Some(attrs.kind.clone()));
                let title = match attrs.title.trim() {
                    "" => callout_name(&attrs.kind),
                    title => title.to_owned(),
                };
                self.push(BlockKind::CalloutTitle, vec![plain(title)], &inside)
                    .language = attrs.kind.clone();
                self.nodes(children(content), &inside);
            }
            // Its summary, then its content one level in, always shown.
            NodeKind::Details { content, .. } => self.nodes(children(content), place),
            NodeKind::DetailsSummary { content } => {
                self.push(BlockKind::Toggle, spans(content), place);
            }
            NodeKind::DetailsContent { content } => self.nodes(children(content), &place.nested()),
            NodeKind::BulletList { content } => {
                for item in children(content) {
                    self.item(item, place, BlockKind::Bullet, 0, false);
                }
            }
            NodeKind::OrderedList { attrs, content } => {
                let start = attrs.as_ref().and_then(|attrs| attrs.start).unwrap_or(1);
                for (at, item) in (0..).zip(children(content)) {
                    self.item(item, place, BlockKind::Numbered, start + at, false);
                }
            }
            NodeKind::TaskList { content } => {
                for item in children(content) {
                    let checked =
                        matches!(&item.kind, NodeKind::TaskItem { attrs, .. } if attrs.checked);
                    self.item(item, place, BlockKind::Task, 0, checked);
                }
            }
            // A list item outside a list still reads as one.
            NodeKind::ListItem { .. } => self.item(node, place, BlockKind::Bullet, 0, false),
            NodeKind::TaskItem { attrs, .. } => {
                self.item(node, place, BlockKind::Task, 0, attrs.checked);
            }
            NodeKind::CodeBlock { attrs, content } => {
                let text = plain_text(children(content));
                self.push(BlockKind::Code, vec![plain(text)], place)
                    .language = attrs.language.clone().unwrap_or_default();
            }
            NodeKind::BlockMath { attrs } => {
                self.push(BlockKind::Math, vec![plain(attrs.latex.clone())], place);
            }
            NodeKind::HorizontalRule {} => {
                self.push(BlockKind::Rule, Vec::new(), place);
            }
            NodeKind::FileEmbed { attrs } => {
                let name = attrs.name.clone().unwrap_or_else(|| attrs.src.clone());
                self.push(BlockKind::Embed, vec![plain(name)], place);
            }
            NodeKind::Table { content } => {
                for row in children(content) {
                    self.table_row(row, place);
                }
            }
            NodeKind::TableRow { .. } => self.table_row(node, place),
            // Inline nodes outside a block read as a paragraph of their own.
            NodeKind::Text { .. }
            | NodeKind::HardBreak { .. }
            | NodeKind::InlineMath { .. }
            | NodeKind::Wikilink { .. } => {
                self.push(
                    BlockKind::Paragraph,
                    spans_of(std::slice::from_ref(node)),
                    place,
                );
            }
            NodeKind::TableHeader { .. } | NodeKind::TableCell { .. } | NodeKind::Unknown => {}
        }
    }

    // The item's first paragraph carries its marker; what follows sits one level in.
    fn item(&mut self, item: &Node, place: &Place, kind: BlockKind, number: i64, checked: bool) {
        let content = match &item.kind {
            NodeKind::ListItem { content } | NodeKind::TaskItem { content, .. } => {
                children(content)
            }
            _ => std::slice::from_ref(item),
        };
        let (first, rest) = match content.split_first() {
            Some((
                Node {
                    kind: NodeKind::Paragraph { content },
                    ..
                },
                rest,
            )) => (spans(content), rest),
            _ => (Vec::new(), content),
        };
        let block = self.push(kind, first, place);
        block.number = number;
        block.checked = checked;
        self.nodes(rest, &place.nested());
    }

    fn table_row(&mut self, row: &Node, place: &Place) {
        let NodeKind::TableRow { content } = &row.kind else {
            return;
        };
        let cells = children(content);
        let header = cells
            .iter()
            .any(|cell| matches!(cell.kind, NodeKind::TableHeader { .. }));
        let texts = cells
            .iter()
            .map(|cell| match &cell.kind {
                NodeKind::TableHeader { content, .. } | NodeKind::TableCell { content, .. } => {
                    text_of(children(content))
                }
                _ => String::new(),
            })
            .collect();
        let block = self.push(BlockKind::TableRow, Vec::new(), place);
        block.cells = texts;
        block.header = header;
    }
}

fn children(content: &Option<Vec<Node>>) -> &[Node] {
    content.as_deref().unwrap_or(&[])
}

// "NOTE" reads as "Note", as the editor names a callout with no title.
fn callout_name(kind: &str) -> String {
    let lower = kind.to_lowercase();
    let mut letters = lower.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "Note".to_owned(),
    }
}

fn plain(text: String) -> Span {
    Span {
        text,
        ..Span::default()
    }
}

fn spans(content: &Option<Vec<Node>>) -> Vec<Span> {
    spans_of(children(content))
}

fn spans_of(inline: &[Node]) -> Vec<Span> {
    inline.iter().filter_map(span).collect()
}

fn span(node: &Node) -> Option<Span> {
    let (mut span, marks) = match &node.kind {
        NodeKind::Text { text, marks } => (plain(text.clone()), marks),
        NodeKind::HardBreak { marks } => (plain("\n".to_owned()), marks),
        NodeKind::InlineMath { attrs, marks } => (
            Span {
                math: true,
                ..plain(attrs.latex.clone())
            },
            marks,
        ),
        NodeKind::Wikilink { attrs, marks } => (
            Span {
                page_link: Some(attrs.target.clone()),
                ..plain(attrs.alias.clone().unwrap_or_else(|| attrs.target.clone()))
            },
            marks,
        ),
        _ => return None,
    };
    for mark in marks.as_deref().unwrap_or(&[]) {
        match mark {
            Mark::Bold => span.bold = true,
            Mark::Italic => span.italic = true,
            Mark::Strike => span.strike = true,
            Mark::Underline => span.underline = true,
            Mark::Code => span.code = true,
            Mark::Link { attrs } => span.link = Some(attrs.href.clone()),
            Mark::ReviewHighlight { .. } | Mark::Unknown => {}
        }
    }
    Some(span)
}

// Text nodes only, as a code block holds.
fn plain_text(nodes: &[Node]) -> String {
    nodes
        .iter()
        .filter_map(|node| match &node.kind {
            NodeKind::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

// Every inline's text in a cell, its paragraphs joined by spaces.
fn text_of(nodes: &[Node]) -> String {
    let parts: Vec<String> = nodes
        .iter()
        .map(|node| match &node.kind {
            NodeKind::Paragraph { content } => {
                spans(content).into_iter().map(|span| span.text).collect()
            }
            _ => span(node).map(|span| span.text).unwrap_or_default(),
        })
        .collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(block: &Block) -> String {
        block.spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn headings_and_paragraphs_keep_their_level_and_marks() {
        let blocks = blocks_of("## Plan\n\nSome **bold** and `code` and [[Roadmap|the map]].\n");
        assert_eq!(blocks.len(), 2);
        assert_eq!((blocks[0].kind, blocks[0].level), (BlockKind::Heading, 2));
        assert_eq!(texts(&blocks[0]), "Plan");
        let spans = &blocks[1].spans;
        assert!(spans.iter().any(|span| span.bold && span.text == "bold"));
        assert!(spans.iter().any(|span| span.code && span.text == "code"));
        let link = spans.iter().find(|span| span.page_link.is_some()).unwrap();
        assert_eq!(
            (link.text.as_str(), link.page_link.as_deref()),
            ("the map", Some("Roadmap"))
        );
    }

    #[test]
    fn nested_lists_indent_and_number_from_their_start() {
        let blocks = blocks_of("3. three\n4. four\n   - inner\n");
        let summary: Vec<_> = blocks
            .iter()
            .map(|block| (block.kind, block.number, block.indent, texts(block)))
            .collect();
        assert_eq!(
            summary,
            vec![
                (BlockKind::Numbered, 3, 0, "three".to_owned()),
                (BlockKind::Numbered, 4, 0, "four".to_owned()),
                (BlockKind::Bullet, 0, 1, "inner".to_owned()),
            ]
        );
    }

    #[test]
    fn tasks_carry_whether_they_are_done() {
        let blocks = blocks_of("- [x] shipped\n- [ ] next\n");
        let checked: Vec<_> = blocks
            .iter()
            .map(|block| (block.kind, block.checked))
            .collect();
        assert_eq!(
            checked,
            vec![(BlockKind::Task, true), (BlockKind::Task, false)]
        );
    }

    #[test]
    fn quotes_and_callouts_put_a_rail_on_each_block_inside() {
        let blocks = blocks_of("> [!WARNING]\n> Careful\n\n> plain quote\n");
        assert_eq!(blocks[0].kind, BlockKind::CalloutTitle);
        assert_eq!(texts(&blocks[0]), "Warning");
        let warning = Rail {
            callout: Some("WARNING".to_owned()),
        };
        assert_eq!(blocks[1].rails, vec![warning]);
        assert_eq!(texts(&blocks[1]), "Careful");
        assert_eq!(blocks[2].rails, vec![Rail { callout: None }]);
    }

    #[test]
    fn code_keeps_its_text_and_language() {
        let blocks = blocks_of("```rust\nfn main() {}\n```\n");
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            (blocks[0].kind, blocks[0].language.as_str()),
            (BlockKind::Code, "rust")
        );
        assert_eq!(texts(&blocks[0]), "fn main() {}");
    }

    #[test]
    fn a_table_row_gives_each_cell_its_text() {
        let blocks = blocks_of("| A | B |\n| --- | --- |\n| one | **two** |\n");
        let rows: Vec<_> = blocks
            .iter()
            .map(|block| (block.kind, block.header, block.cells.clone()))
            .collect();
        assert_eq!(
            rows,
            vec![
                (
                    BlockKind::TableRow,
                    true,
                    vec!["A".to_owned(), "B".to_owned()]
                ),
                (
                    BlockKind::TableRow,
                    false,
                    vec!["one".to_owned(), "two".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn an_empty_body_has_no_blocks() {
        assert!(blocks_of("").is_empty());
    }
}
