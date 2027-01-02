// The block document: a ProseMirror/Tiptap JSON tree, typed.
// - The wire format is Tiptap's `{type, attrs, content, marks, text}`, so the JS
//   editor and this codec read and write the same JSON.
// - `content: None` (no key) and `Some(vec![])` (`[]`) stay distinct: the
//   serializer treats them differently, as Tiptap does.
// - `id` is an optional client-side node id for the block editor. It is never
//   written to Markdown and parsing never sets it.
// - Unknown node and mark types read as `Unknown` and serialize to nothing.

use std::ops::Range;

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

    // Makes each `[[link]]` to `target` the text it shows, joined to text like it on both sides,
    // and takes all emphasis out, as links hold none. A callout's title reads as text of its own.
    // Returns how many there were.
    pub fn unlink(&mut self, target: &str) -> usize {
        self.unlink_in(target, true)
    }

    fn unlink_in(&mut self, target: &str, with_titles: bool) -> usize {
        let mut count = 0;
        let mut left = vec![&mut self.content];
        while let Some(nodes) = left.pop() {
            let mut joined: Vec<Node> = Vec::with_capacity(nodes.len());
            for mut node in std::mem::take(nodes) {
                if let NodeKind::Wikilink { attrs, marks } = &mut node.kind
                    && attrs.target == target
                {
                    let text = attrs.alias.take().unwrap_or_else(|| target.to_owned());
                    let text = without_emphasis(&text).unwrap_or(text);
                    let marks = marks.take();
                    node.kind = NodeKind::Text { text, marks };
                    count += 1;
                }
                if let NodeKind::Callout { attrs, .. } = &mut node.kind
                    && with_titles
                {
                    let mut title = crate::parse(&attrs.title);
                    count += title.unlink_in(target, false);
                    attrs.title = crate::serialize(&title).trim_end().to_owned();
                }
                if let NodeKind::Text { marks, .. } = &mut node.kind {
                    *marks = marks.take().and_then(|mut marks| {
                        marks.retain(|mark| !mark.is_emphasis());
                        (!marks.is_empty()).then_some(marks)
                    });
                }
                if let (
                    NodeKind::Text { text, marks },
                    Some(NodeKind::Text {
                        text: before,
                        marks: same,
                    }),
                ) = (&node.kind, joined.last_mut().map(|node| &mut node.kind))
                    && marks == same
                {
                    before.push_str(text);
                    continue;
                }
                joined.push(node);
            }
            *nodes = joined;
            left.extend(nodes.iter_mut().filter_map(|node| node.kind.content_mut()));
        }
        count
    }

    // The text a reader can select, one line for each block, anything else in it as `\u{FFFC}`,
    // and where the comment `id` marks it. The web view counts a passage's place the same way
    // (src/webview/useSelectedPassage.js).
    pub fn selectable_text(&self, id: &str) -> (String, Option<Range<usize>>) {
        let mut out = String::new();
        let mut marked: Option<Range<usize>> = None;
        let mut left: Vec<&Node> = self.content.iter().rev().collect();
        while let Some(node) = left.pop() {
            match &node.kind {
                NodeKind::Text { text, .. } => {
                    let from = out.len();
                    out.push_str(text);
                    let marks = node.kind.marks();
                    if marks.iter().any(|mark| {
                        matches!(mark, Mark::ReviewHighlight { attrs } if attrs.comment_id == id)
                    }) {
                        marked = Some(marked.map_or(from, |marked| marked.start)..out.len());
                    }
                }
                kind => match kind.content() {
                    Some(content) => {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        left.extend(content.iter().rev());
                    }
                    None => out.push('\u{FFFC}'),
                },
            }
        }
        (out, marked)
    }

    // The words of a document that is one to-do item of one paragraph, else None: a page link
    // as its name, an equation as its source.
    pub(crate) fn item_words(&self) -> Option<String> {
        let mut nodes = &self.content[..];
        while let [node] = nodes {
            match &node.kind {
                NodeKind::TaskList { content } | NodeKind::TaskItem { content, .. } => {
                    nodes = content.as_deref()?;
                }
                NodeKind::Paragraph { content } => {
                    return content
                        .iter()
                        .flatten()
                        .map(|node| match &node.kind {
                            NodeKind::Text { text, .. } => Some(text.as_str()),
                            NodeKind::HardBreak { .. } => Some(" "),
                            NodeKind::InlineMath { attrs, .. } => Some(attrs.latex.as_str()),
                            NodeKind::Wikilink { attrs, .. } => Some(
                                attrs
                                    .alias
                                    .as_deref()
                                    .filter(|alias| !alias.is_empty())
                                    .unwrap_or(&attrs.target),
                            ),
                            _ => None,
                        })
                        .collect();
                }
                _ => return None,
            }
        }
        None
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

// `text` as it reads, when nothing but emphasis sets it off.
fn without_emphasis(text: &str) -> Option<String> {
    // An `&` before a space stands for itself.
    let odd = ['\\', '&', '<', '`', '[', '$'];
    if !text.contains(['*', '_', '~']) || text.replace("& ", "").contains(odd) {
        return None;
    }
    let read = crate::parse(text);
    let [node] = &read.content[..] else {
        return None;
    };
    let NodeKind::Paragraph { content } = &node.kind else {
        return None;
    };
    let mut plain = String::new();
    for node in content.iter().flatten() {
        let NodeKind::Text { text, marks } = &node.kind else {
            return None;
        };
        if !marks.iter().flatten().all(Mark::is_emphasis) {
            return None;
        }
        plain.push_str(text);
    }
    Some(plain)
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
    fn is_emphasis(&self) -> bool {
        matches!(
            self,
            Mark::Bold | Mark::Italic | Mark::Strike | Mark::Underline
        )
    }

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
