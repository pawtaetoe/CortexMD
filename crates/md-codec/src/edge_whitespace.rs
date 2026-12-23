// Drops edge whitespace the parser strips, so it cannot drift over two saves:
// - both ends of a heading;
// - blank lines at both ends of a paragraph, left by a link definition;
// - the start of a list item's first paragraph;
// - the end of a bullet or task list's last line, however deeply nested;
// - the end of a task item's blocks, in a task list beside a bullet list;
// - in an ordered item (its own tokenizer trims each part), both ends of the
//   first paragraph and the start of its lines, the start of the next block,
//   and the end of its last line before any nested ordered list.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{self, re};
use crate::model::{Document, Mark, Node, NodeKind};

static FIRST_BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[ \t]*\n)+"));
static LAST_BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\n[ \t]*)+$"));
static LINE_INDENT: LazyLock<Regex> = LazyLock::new(|| re(r"\n[ \t]+"));

pub(crate) fn trim(doc: &Document) -> Document {
    let mut doc = doc.clone();
    trim_nodes(&mut doc.content);
    doc
}

fn trim_nodes(nodes: &mut [Node]) {
    for node in nodes.iter_mut() {
        trim_node(node);
    }
    for index in 1..nodes.len() {
        match (&nodes[index - 1].kind, &nodes[index].kind) {
            (NodeKind::BulletList { .. }, NodeKind::TaskList { .. }) => {
                trim_task_blocks(&mut nodes[index]);
            }
            (NodeKind::TaskList { .. }, NodeKind::BulletList { .. }) => {
                trim_task_blocks(&mut nodes[index - 1]);
            }
            _ => {}
        }
    }
}

// The two lists are read as one, whose task items have their blocks trimmed.
fn trim_task_blocks(list: &mut Node) {
    for item in list.kind.content_mut().into_iter().flatten() {
        if let Some([_, .., last]) = item.kind.content_mut().map(Vec::as_mut_slice) {
            trim_last_line(last);
        }
    }
}

fn trim_node(node: &mut Node) {
    match &mut node.kind {
        NodeKind::Heading {
            content: Some(content),
            ..
        } => {
            trim_start(content);
            trim_end(content);
        }
        NodeKind::Paragraph {
            content: Some(content),
        } => trim_blank_lines(content),
        NodeKind::ListItem {
            content: Some(content),
        }
        | NodeKind::TaskItem {
            content: Some(content),
            ..
        } => {
            if let Some(NodeKind::Paragraph {
                content: Some(first),
            }) = content.first_mut().map(|node| &mut node.kind)
            {
                trim_start(first);
            }
            trim_nodes(content);
        }
        NodeKind::OrderedList {
            content: Some(items),
            ..
        } => {
            trim_nodes(items);
            for item in items {
                trim_ordered_item(item);
            }
        }
        NodeKind::BulletList {
            content: Some(items),
        }
        | NodeKind::TaskList {
            content: Some(items),
        } => {
            trim_nodes(items);
            if let Some(last) = items.last_mut() {
                trim_last_line(last);
            }
        }
        kind => {
            if let Some(content) = kind.content_mut() {
                trim_nodes(content);
            }
        }
    }
}

fn trim_ordered_item(item: &mut Node) {
    let NodeKind::ListItem {
        content: Some(blocks),
    } = &mut item.kind
    else {
        return;
    };
    if let Some(NodeKind::Paragraph {
        content: Some(first),
    }) = blocks.first_mut().map(|node| &mut node.kind)
    {
        trim_end(first);
        trim_line_starts(first);
        if let Some(NodeKind::Paragraph {
            content: Some(next),
        }) = blocks.get_mut(1).map(|node| &mut node.kind)
        {
            trim_start(next);
        }
    }
    let last = blocks
        .iter_mut()
        .rev()
        .find(|node| !matches!(node.kind, NodeKind::OrderedList { .. }));
    if let Some(last) = last {
        trim_last_line(last);
    }
}

// Trims the end of the textblock that writes `node`'s last line.
fn trim_last_line(node: &mut Node) {
    match &mut node.kind {
        NodeKind::Paragraph {
            content: Some(content),
        }
        | NodeKind::Heading {
            content: Some(content),
            ..
        } => trim_end(content),
        NodeKind::ListItem {
            content: Some(content),
        }
        | NodeKind::TaskItem {
            content: Some(content),
            ..
        }
        | NodeKind::Blockquote {
            content: Some(content),
        }
        | NodeKind::Callout {
            content: Some(content),
            ..
        } => {
            if let Some(last) = content.last_mut() {
                trim_last_line(last);
            }
        }
        _ => {}
    }
}

fn trim_blank_lines(content: &mut [Node]) {
    if let Some(NodeKind::Text { text, .. }) = content.first_mut().map(|node| &mut node.kind) {
        *text = FIRST_BLANK_LINES.replace(text, "").into_owned();
    }
    if let Some(NodeKind::Text { text, .. }) = content.last_mut().map(|node| &mut node.kind) {
        *text = LAST_BLANK_LINES.replace(text, "").into_owned();
    }
}

fn trim_line_starts(content: &mut [Node]) {
    for node in content {
        if let NodeKind::Text { text, marks } = &mut node.kind
            && !marks
                .iter()
                .flatten()
                .any(|mark| matches!(mark, Mark::Code))
        {
            *text = LINE_INDENT.replace_all(text, "\n").into_owned();
        }
    }
}

fn trim_start(content: &mut Vec<Node>) {
    while let Some(NodeKind::Text { text, .. }) = content.first_mut().map(|node| &mut node.kind) {
        let trimmed = js::trim_start(text);
        if !trimmed.is_empty() {
            *text = trimmed.to_string();
            return;
        }
        content.remove(0);
    }
}

fn trim_end(content: &mut Vec<Node>) {
    while let Some(NodeKind::Text { text, .. }) = content.last_mut().map(|node| &mut node.kind) {
        let trimmed = js::trim_end(text);
        if !trimmed.is_empty() {
            *text = trimmed.to_string();
            return;
        }
        content.pop();
    }
}
