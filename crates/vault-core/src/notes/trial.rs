// How a note's links fare as the owner's editor reads and writes it.
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;

use md_codec::{Document, Limits, Node, NodeKind, Stopped, rewrite};

use crate::notes::addresses::{escaped_links, joined_links};
use crate::notes::envelope::Envelope;
use crate::notes::projection::{link_key, note_links};

// Most times the editor's rewrite is tried. Nearly every text is as it stays after one.
const MAX_REWRITES: usize = 4;

// How many of a link the editor would break in one rewrite, at most, by how: as it reads the
// text and as it reads it `in_lists`, those it holds as no link, those of them it holds as
// text, those that are no link once written, or are but joined to an address, those it writes
// out as text, and those that one small edit joins to an address.
pub(crate) type Broken = [usize; 2 * WAYS];
const WAYS: usize = 6;
const JOINED: usize = 3;

pub(crate) struct Trial<'a> {
    // Each link looked for, with its place in what `broken` tells.
    links: HashMap<&'a str, usize>,
    limits: &'a Limits,
}

impl<'a> Trial<'a> {
    // Looks for `links`, within `limits` at each rewrite.
    pub(crate) fn new(links: impl Iterator<Item = &'a String>, limits: &'a Limits) -> Self {
        Self {
            links: links.map(String::as_str).zip(0..).collect(),
            limits,
        }
    }

    // How many of each link the editor would break, at most, in one of `texts`.
    pub(crate) fn broken<'t>(
        &self,
        texts: impl Iterator<Item = &'t String>,
    ) -> Result<Vec<Broken>, Stopped> {
        let mut broken = vec![Broken::default(); self.links.len()];
        for text in texts {
            self.add_broken(text, &mut broken)?;
        }
        Ok(broken)
    }

    // Raises `broken` to how many of each link of `text` are none any more as the editor reads
    // it or as it then writes it: at each rewrite until it stays the same, each time also with
    // its paragraphs made into list items, which reads the lines in them anew.
    fn add_broken(&self, text: &str, broken: &mut [Broken]) -> Result<(), Stopped> {
        let needed = self.held(note_links(text));
        if needed.iter().all(|count| *count == 0) {
            return Ok(());
        }
        for (ways, joined) in broken.iter_mut().zip(self.held(joined_links(text))) {
            ways[JOINED] = joined.max(ways[JOINED]);
        }
        let envelope = Envelope::split(text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        let mut compare = |ways: usize, read: [Vec<String>; 3], body: &str| {
            let [read, spelled, near] = read.map(|links| self.held(counted(links)));
            let body = [frontmatter, body].concat();
            let written = self.held(note_links(&body));
            let joined = self.held(joined_links(&body));
            let as_text = self.held(escaped_links(&body));
            for (link, broken) in broken.iter_mut().enumerate() {
                let unread = needed[link].saturating_sub(read[link]);
                let gone = needed[link].saturating_sub(written[link]);
                let now: [usize; WAYS] = [
                    unread,
                    spelled[link].min(unread),
                    gone,
                    joined[link],
                    as_text[link],
                    near[link],
                ];
                for (most, now) in broken[ways..].iter_mut().zip(now) {
                    *most = now.max(*most);
                }
            }
        };
        let mut body = envelope.body.to_owned();
        for _ in 0..MAX_REWRITES {
            let indented = Cell::new(false);
            let read = rewrite(&body, self.limits, |document| {
                indented.set(indented.get() || document.content.iter().any(is_indented));
                [document.clone(), in_lists(document, 0)]
            })?;
            let [written, listed] = read.written;
            compare(0, [read.links, read.spelled, read.near_address], &written);
            let mut compare_listed = |listed: &str| {
                let read = rewrite(listed, self.limits, |_| [])?;
                compare(WAYS, [read.links, read.spelled, read.near_address], listed);
                Ok(())
            };
            compare_listed(&listed)?;
            drop(listed);
            for columns in [3, usize::MAX].into_iter().filter(|_| indented.get()) {
                let lists = |document| [in_lists(document, columns)];
                let [listed] = rewrite(&body, self.limits, lists)?.written;
                compare_listed(&listed)?;
            }
            if written == body {
                break;
            }
            body = written;
        }
        Ok(())
    }

    // How many `counts` has of each link looked for.
    fn held(&self, counts: HashMap<String, usize>) -> Vec<usize> {
        let mut held = vec![0; self.links.len()];
        for (link, count) in counts {
            if let Some(&place) = self.links.get(&*link) {
                held[place] = count;
            }
        }
        held
    }
}

fn counted(links: Vec<String>) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for link in links {
        *counts.entry(link_key(&link)).or_default() += 1;
    }
    counts
}

// `document` with each paragraph not in another block made a list of its own, by a divider before
// it. The block after it stays next to it, as it may read otherwise there: text indented as code
// has up to `columns` less of its indent left in an item, by the item's marker.
fn in_lists(document: Document, columns: usize) -> Document {
    let listed = |node: Node| match node.kind {
        NodeKind::Paragraph { .. } => {
            let item = NodeKind::ListItem {
                content: Some(vec![node]),
            };
            let list = NodeKind::BulletList {
                content: Some(vec![Node::from(item)]),
            };
            vec![Node::from(NodeKind::HorizontalRule {}), Node::from(list)]
        }
        NodeKind::CodeBlock { attrs, content } if attrs.source => {
            let outdented = |node| outdented(node, columns);
            let content = content.map(|nodes| nodes.into_iter().map(outdented).collect());
            vec![Node::from(NodeKind::CodeBlock { attrs, content })]
        }
        _ => vec![node],
    };
    Document {
        content: document.content.into_iter().flat_map(listed).collect(),
    }
}

fn is_indented(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::CodeBlock { attrs, .. } if attrs.source)
}

fn outdented(node: Node, columns: usize) -> Node {
    match node.kind {
        NodeKind::Text { text, marks } => {
            let lines: Vec<Cow<str>> = text
                .split('\n')
                .map(|line| without_columns(line, columns))
                .collect();
            let text = lines.join("\n");
            Node::from(NodeKind::Text { text, marks })
        }
        _ => node,
    }
}

// `line` with up to `columns` less of its indent; what is left of a tab stays as spaces.
fn without_columns(line: &str, columns: usize) -> Cow<'_, str> {
    let rest = line.trim_start_matches([' ', '\t']);
    let indent: usize = line[..line.len() - rest.len()]
        .bytes()
        .fold(0, |width, byte| match byte {
            b'\t' => (width / 4 + 1) * 4,
            _ => width + 1,
        });
    match columns {
        0 => Cow::Borrowed(line),
        usize::MAX => Cow::Borrowed(line.trim_start()),
        _ => Cow::Owned(" ".repeat(indent.saturating_sub(columns)) + rest),
    }
}
