// The block document: a ProseMirror/Tiptap JSON tree, typed.
// - The wire format is Tiptap's `{type, attrs, content, marks, text}`, so the JS
//   editor and this codec read and write the same JSON.
// - `content: None` (no key) and `Some(vec![])` (`[]`) stay distinct: the
//   serializer treats them differently, as Tiptap does.
// - `id` is an optional client-side node id for the block editor. It is never
//   written to Markdown and parsing never sets it.
// - Unknown node and mark types read as `Unknown` and serialize to nothing.

use serde::{Deserialize, Serialize, Serializer};

use crate::lexer::Lexer;

type Nodes = Option<Vec<Node>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "doc")]
pub struct Document {
    #[serde(default)]
    pub content: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(flatten)]
    pub kind: NodeKind,
}

impl Document {
    // The inside of each `[[link]]` and `![[file]]` the document keeps as one, in no particular
    // order: links and files, and those in a callout's title or a source block, which are held
    // as written.
    pub fn links(&self) -> Vec<String> {
        let mut links = Vec::new();
        let mut left: Vec<&Node> = self.content.iter().collect();
        while let Some(node) = left.pop() {
            let written = match &node.kind {
                NodeKind::Wikilink { attrs, .. } => {
                    links.push(link_source(&attrs.target, attrs.alias.as_deref()));
                    ""
                }
                NodeKind::FileEmbed { attrs } => {
                    links.push(link_source(&attrs.src, attrs.name.as_deref()));
                    ""
                }
                NodeKind::Callout { attrs, .. } => &attrs.title,
                _ => "",
            };
            links.extend(links_in(written));
            match &node.kind {
                NodeKind::CodeBlock { attrs, content } if attrs.source => {
                    for node in content.iter().flatten() {
                        if let NodeKind::Text { text, .. } = &node.kind {
                            links.extend(links_in(text));
                        }
                    }
                }
                kind => left.extend(kind.content().into_iter().flatten()),
            }
        }
        links
    }

    // The inside of each `[[link]]` that is only text here, which an edit there may escape.
    pub fn spelled_links(&self) -> Vec<String> {
        let mut links = Vec::new();
        let mut left: Vec<&Node> = self.content.iter().collect();
        while let Some(node) = left.pop() {
            match &node.kind {
                NodeKind::Text { text, .. } if text.contains("[[") => links.extend(links_in(text)),
                NodeKind::CodeBlock { attrs, .. } if attrs.source => {}
                kind => left.extend(kind.content().into_iter().flatten()),
            }
        }
        links
    }

    // Calls `found` with the inside of each `[[link]]` in reading order and the text before it,
    // as far as an edit can join the two: `before` starts as what the blocks above end in.
    // Another link, code or the like ends it; a line or block break is a line break.
    pub(crate) fn text_before_links(
        &self,
        before: &mut String,
        mut found: impl FnMut(String, &str),
    ) {
        let mut left: Vec<&Node> = self.content.iter().rev().collect();
        while let Some(node) = left.pop() {
            match &node.kind {
                NodeKind::Text { text, .. } => {
                    let marks = node.kind.marks();
                    if marks.iter().any(|mark| {
                        matches!(mark, Mark::Link { .. } | Mark::PlainLink | Mark::Code)
                    }) {
                        before.clear();
                    } else {
                        before.push_str(text);
                    }
                }
                NodeKind::HardBreak { .. } => before.push('\n'),
                NodeKind::Wikilink { attrs, .. } => {
                    let link = link_source(&attrs.target, attrs.alias.as_deref());
                    found(link, before);
                    // An address goes on after it.
                    before.push('-');
                }
                kind => match kind.content() {
                    Some(content) if !matches!(kind, NodeKind::CodeBlock { .. }) => {
                        if !before.ends_with('\n') {
                            before.push('\n');
                        }
                        left.extend(content.iter().rev());
                    }
                    // An empty block joins nothing either way.
                    _ if matches!(kind, NodeKind::Paragraph { .. }) => {}
                    _ => before.clear(),
                },
            }
            crate::address::keep_end(before);
        }
    }
}

fn links_in(markdown: &str) -> impl Iterator<Item = String> {
    Lexer::wikilinks(markdown)
        .into_iter()
        .map(|(_, link)| link_source(&link.target, link.alias.as_deref()))
}

// What is between a link's brackets.
pub(crate) fn link_source(target: &str, name: Option<&str>) -> String {
    match name.filter(|name| !name.is_empty()) {
        Some(name) => format!("{target}|{name}"),
        None => target.to_string(),
    }
}

impl From<NodeKind> for Node {
    fn from(kind: NodeKind) -> Self {
        Self { id: None, kind }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum NodeKind {
    Paragraph {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    Heading {
        #[serde(default)]
        attrs: HeadingAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    Blockquote {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    // `> [!KIND] title` callout.
    Callout {
        #[serde(default)]
        attrs: CalloutAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    // Toggle: a `detailsSummary` then a `detailsContent`.
    Details {
        #[serde(default)]
        attrs: DetailsAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    DetailsSummary {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    DetailsContent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    BulletList {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    OrderedList {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attrs: Option<OrderedListAttrs>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    ListItem {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    TaskList {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    TaskItem {
        #[serde(default)]
        attrs: TaskItemAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    CodeBlock {
        #[serde(default)]
        attrs: CodeBlockAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    BlockMath {
        #[serde(default)]
        attrs: MathAttrs,
    },
    HorizontalRule {},
    // `![[src|name]]` embedded file.
    FileEmbed {
        #[serde(default)]
        attrs: FileEmbedAttrs,
    },
    Table {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    TableRow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    TableHeader {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attrs: Option<CellAttrs>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    TableCell {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attrs: Option<CellAttrs>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Nodes,
    },
    // Inline nodes.
    Text {
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marks: Option<Vec<Mark>>,
    },
    HardBreak {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marks: Option<Vec<Mark>>,
    },
    InlineMath {
        #[serde(default)]
        attrs: MathAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marks: Option<Vec<Mark>>,
    },
    // `[[target|alias]]` link to another note.
    Wikilink {
        #[serde(default)]
        attrs: WikilinkAttrs,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marks: Option<Vec<Mark>>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeadingAttrs {
    pub level: u8,
}

impl Default for HeadingAttrs {
    fn default() -> Self {
        Self { level: 1 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CalloutAttrs {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DetailsAttrs {
    #[serde(default)]
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OrderedListAttrs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    // Marker style: `a`, `A`, `i` or `I`; numbers when unset.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskItemAttrs {
    #[serde(default)]
    pub checked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeBlockAttrs {
    #[serde(default)]
    pub language: Option<String>,
    // Markdown too much to show, saved as it is rather than in a fence.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MathAttrs {
    #[serde(default)]
    pub latex: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileEmbedAttrs {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WikilinkAttrs {
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub alias: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellAttrs {
    // `left`, `right` or `center`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    // Column width in pixels, from the `<!-- column-widths: -->` line.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "widths"
    )]
    pub colwidth: Option<Vec<Option<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colspan: Option<u32>,
}

// Whole widths as JSON integers, as JS writes them.
fn widths<S: Serializer>(
    values: &Option<Vec<Option<f64>>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let values: Option<Vec<Option<serde_json::Number>>> = values.as_ref().map(|values| {
        values
            .iter()
            .map(|value| {
                value.and_then(|value| {
                    if value.fract() == 0.0 && value.abs() < 9e15 {
                        Some(serde_json::Number::from(value as i64))
                    } else {
                        serde_json::Number::from_f64(value)
                    }
                })
            })
            .collect()
    });
    values.serialize(serializer)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Mark {
    Bold,
    Italic,
    Strike,
    Code,
    Underline,
    Link {
        #[serde(default)]
        attrs: LinkAttrs,
    },
    // Review comment anchor `<mark data-c="c1">`.
    ReviewHighlight {
        #[serde(default)]
        attrs: ReviewAttrs,
    },
    // Text holding the source of a link, image or definition, such as `[a](obsidian://b)`.
    PlainLink,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkAttrs {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewAttrs {
    #[serde(default, rename = "commentId")]
    pub comment_id: String,
}

impl Mark {
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Mark::Bold => "bold",
            Mark::Italic => "italic",
            Mark::Strike => "strike",
            Mark::Code => "code",
            Mark::Underline => "underline",
            Mark::Link { .. } => "link",
            Mark::ReviewHighlight { .. } => "reviewHighlight",
            Mark::PlainLink => "plainLink",
            Mark::Unknown => "unknown",
        }
    }
}

impl NodeKind {
    pub(crate) fn content(&self) -> Option<&Vec<Node>> {
        match self {
            NodeKind::Paragraph { content }
            | NodeKind::Heading { content, .. }
            | NodeKind::Blockquote { content }
            | NodeKind::Callout { content, .. }
            | NodeKind::Details { content, .. }
            | NodeKind::DetailsSummary { content }
            | NodeKind::DetailsContent { content }
            | NodeKind::BulletList { content }
            | NodeKind::OrderedList { content, .. }
            | NodeKind::ListItem { content }
            | NodeKind::TaskList { content }
            | NodeKind::TaskItem { content, .. }
            | NodeKind::CodeBlock { content, .. }
            | NodeKind::Table { content }
            | NodeKind::TableRow { content }
            | NodeKind::TableHeader { content, .. }
            | NodeKind::TableCell { content, .. } => content.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn content_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            NodeKind::Paragraph { content }
            | NodeKind::Heading { content, .. }
            | NodeKind::Blockquote { content }
            | NodeKind::Callout { content, .. }
            | NodeKind::Details { content, .. }
            | NodeKind::DetailsSummary { content }
            | NodeKind::DetailsContent { content }
            | NodeKind::BulletList { content }
            | NodeKind::OrderedList { content, .. }
            | NodeKind::ListItem { content }
            | NodeKind::TaskList { content }
            | NodeKind::TaskItem { content, .. }
            | NodeKind::CodeBlock { content, .. }
            | NodeKind::Table { content }
            | NodeKind::TableRow { content }
            | NodeKind::TableHeader { content, .. }
            | NodeKind::TableCell { content, .. } => content.as_mut(),
            _ => None,
        }
    }

    pub(crate) fn marks(&self) -> &[Mark] {
        match self {
            NodeKind::Text { marks, .. }
            | NodeKind::HardBreak { marks }
            | NodeKind::InlineMath { marks, .. }
            | NodeKind::Wikilink { marks, .. } => marks.as_deref().unwrap_or(&[]),
            _ => &[],
        }
    }

    pub(crate) fn marks_mut(&mut self) -> Option<&mut Option<Vec<Mark>>> {
        match self {
            NodeKind::Text { marks, .. }
            | NodeKind::HardBreak { marks }
            | NodeKind::InlineMath { marks, .. }
            | NodeKind::Wikilink { marks, .. } => Some(marks),
            _ => None,
        }
    }
}
