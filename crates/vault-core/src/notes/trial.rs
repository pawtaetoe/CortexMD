// How a note's links fare as the owner's editor reads and writes it.
use std::collections::HashMap;

use md_codec::{Document, Limits, Node, NodeKind, Rewrite, Stopped, rewrite};

use crate::notes::envelope::Envelope;
use crate::notes::projection::{link_key, note_links};

// Most times the editor's rewrite is tried. Nearly every text is as it stays after one.
const MAX_REWRITES: usize = 4;

pub(crate) struct Trial<'a> {
    // Each link looked for, with its place in what `broken` tells.
    links: HashMap<&'a str, usize>,
    limits: Limits,
}

impl<'a> Trial<'a> {
    // Looks for `links`, within `limits` at each rewrite.
    pub(crate) fn new(links: impl Iterator<Item = &'a String>, limits: Limits) -> Self {
        Self {
            links: links.map(String::as_str).zip(0..).collect(),
            limits,
        }
    }

    // How many of each link the editor would break, at most, in one of `texts`.
    pub(crate) fn broken(&self, texts: &[String]) -> Result<Vec<usize>, Stopped> {
        let mut broken = vec![0; self.links.len()];
        for text in texts {
            self.add_broken(text, &mut broken)?;
        }
        Ok(broken)
    }

    // Raises `broken` to how many of each link of `text` are none any more as the editor reads
    // it or as it then writes it: at each rewrite until it stays the same, and once with its
    // paragraphs made into list items, which reads the lines in them anew.
    fn add_broken(&self, text: &str, broken: &mut [usize]) -> Result<(), Stopped> {
        let needed = self.held(note_links(text));
        if needed.iter().all(|count| *count == 0) {
            return Ok(());
        }
        let mut compare = |left: Vec<usize>| {
            for (broken, (needed, left)) in broken.iter_mut().zip(needed.iter().zip(left)) {
                *broken = needed.saturating_sub(left).max(*broken);
            }
        };
        let envelope = Envelope::split(text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        let seen = |body: &str| self.held(note_links(&[frontmatter, body].concat()));
        let read = |links: Vec<String>| {
            let mut counts = HashMap::new();
            for link in links {
                *counts.entry(link_key(&link)).or_default() += 1;
            }
            self.held(counts)
        };
        let both = |document: Document| [document.clone(), in_lists(document)];
        let Rewrite { links, written } = rewrite(envelope.body, &self.limits, both)?;
        let [mut body, listed] = written;
        compare(read(links));
        compare(seen(&body));
        compare(seen(&listed));
        compare(read(rewrite(&listed, &self.limits, |_| [])?.links));
        let mut stays = body == envelope.body;
        for _ in 1..MAX_REWRITES {
            if stays {
                break;
            }
            let Rewrite { links, written } = rewrite(&body, &self.limits, |document| [document])?;
            let [written] = written;
            compare(read(links));
            compare(seen(&written));
            stays = written == body;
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

// `document` with each paragraph not in another block made a list of its own, by a divider before
// it. The block after it stays next to it, as it may read otherwise there.
fn in_lists(document: Document) -> Document {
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
        _ => vec![node],
    };
    Document {
        content: document.content.into_iter().flat_map(listed).collect(),
    }
}
