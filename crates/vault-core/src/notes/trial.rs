// How a note's links fare as the owner's editor reads and writes it. The parts of a note that
// stand alone (`pieces`) are tried one by one, which takes the memory of one and tells the same
// as the whole.
use std::collections::HashMap;
use std::rc::Rc;

use md_codec::{Document, Node, NodeKind};

use crate::notes::envelope::Envelope;
use crate::notes::pieces::{BREAK, has_break, is_mark, pieces, reaches_on};
use crate::notes::projection::{link_key, note_links};
use crate::store::hash::RevHash;

// Most times the editor's rewrite is tried. Nearly every text is as it stays after one.
const MAX_REWRITES: usize = 4;
// Most marks and line ends in one part. Each may take 700 bytes of memory, so 350 MB in all.
// Prose of 5 MB has fewer.
const MAX_MARKS: usize = 512 * 1024;

// How many of each link looked for a text holds, by its place in `Trial::links`.
type Held = Vec<(usize, usize)>;

// What one part holds as the editor reads it and as it then writes it, at each rewrite until it
// stays the same, and once with its paragraphs made into list items, which reads the lines in
// them anew.
struct Readings {
    rewrites: Vec<[Held; 2]>,
    listed: [Held; 2],
}

impl Readings {
    // Those of every step, the last rewrite standing for all after it.
    fn steps(&self) -> impl Iterator<Item = &Held> {
        let last = self.rewrites.len() - 1;
        (0..MAX_REWRITES)
            .flat_map(move |pass| &self.rewrites[pass.min(last)])
            .chain(&self.listed)
    }
}

enum Failed {
    // Nobody waits for it any more, or it takes too long or too much memory.
    Stopped,
    // What one part says reaches into the next.
    Joined,
}

pub(crate) struct Trial<'a> {
    links: HashMap<&'a str, usize>,
    goes_on: &'a dyn Fn() -> bool,
    // Of the parts tried so far, as most are in the text served too.
    tried: HashMap<RevHash, Rc<Readings>>,
}

impl<'a> Trial<'a> {
    // Looks for `links`, for as long as `goes_on` says.
    pub(crate) fn new(
        links: impl Iterator<Item = &'a String>,
        goes_on: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            links: links.map(String::as_str).zip(0..).collect(),
            goes_on,
            tried: HashMap::new(),
        }
    }

    // How many of each link the editor would break, at most, in one of `texts`; `None` when that
    // can't be told.
    pub(crate) fn broken(&mut self, texts: &[String]) -> Option<Vec<usize>> {
        let mut broken = vec![0; self.links.len()];
        for text in texts {
            self.add_broken(text, &mut broken)?;
        }
        Some(broken)
    }

    // Raises `broken` to how many of each link of `text` are none any more at one of the steps.
    fn add_broken(&mut self, text: &str, broken: &mut [usize]) -> Option<()> {
        let needed = self.held(note_links(text));
        if needed.is_empty() {
            return Some(());
        }
        let envelope = Envelope::split(text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        let readings = match self.read_all(frontmatter, &parts_of(&envelope)) {
            Err(Failed::Joined) => self.read_all(frontmatter, &[envelope.body]),
            readings => readings,
        };
        let readings = readings.ok()?;
        let mut steps: Vec<_> = readings.iter().map(|part| part.steps()).collect();
        for _ in 0..2 * MAX_REWRITES + 2 {
            let mut left = vec![0; broken.len()];
            for &(link, count) in steps.iter_mut().filter_map(Iterator::next).flatten() {
                left[link] += count;
            }
            for &(link, count) in &needed {
                broken[link] = broken[link].max(count.saturating_sub(left[link]));
            }
        }
        Some(())
    }

    // The readings of `parts`, the first after `frontmatter`, but for those without a link.
    fn read_all(&mut self, frontmatter: &str, parts: &[&str]) -> Result<Vec<Rc<Readings>>, Failed> {
        let mut readings = Vec::new();
        let last_break = parts.iter().rposition(|part| has_break(part)).unwrap_or(0);
        for (index, part) in parts.iter().enumerate() {
            if !part.contains("]]") {
                continue;
            }
            let before = if index == 0 { frontmatter } else { "" };
            let after = if index < last_break { BREAK } else { "" };
            let text = [part, after].concat();
            let id = RevHash::of([before, &text].concat().as_bytes());
            let known = self.tried.get(&id).cloned();
            let read = match known {
                Some(read) => read,
                None => Rc::new(self.read(before, text, parts.len() > 1)?),
            };
            self.tried.insert(id, read.clone());
            readings.push(read);
        }
        Ok(readings)
    }

    // The readings of `part` after `frontmatter`, which must go on standing alone if it is `one`
    // of several.
    fn read(&self, frontmatter: &str, part: String, one: bool) -> Result<Readings, Failed> {
        if part.bytes().filter(is_mark).count() > MAX_MARKS {
            return Err(Failed::Stopped);
        }
        let seen = |body: &str| self.held(note_links(&[frontmatter, body].concat()));
        let alone = |text: &str| !one || !reaches_on(text);
        let mut rewrites = Vec::new();
        let mut listed = <[Held; 2]>::default();
        let mut body = part;
        for pass in 0..MAX_REWRITES {
            let document = self.parse(&body)?;
            let read = self.held(links_of(&document));
            let written = md_codec::serialize(&document);
            if !alone(&written) {
                return Err(Failed::Joined);
            }
            if pass == 0 {
                let text = md_codec::serialize(&in_lists(document));
                if !alone(&text) {
                    return Err(Failed::Joined);
                }
                listed = [self.held(links_of(&self.parse(&text)?)), seen(&text)];
            }
            rewrites.push([read, seen(&written)]);
            if written == body {
                break;
            }
            body = written;
        }
        Ok(Readings { rewrites, listed })
    }

    fn parse(&self, text: &str) -> Result<Document, Failed> {
        if (self.goes_on)() {
            Ok(md_codec::parse(text))
        } else {
            Err(Failed::Stopped)
        }
    }

    // `counts` of the links looked for.
    fn held(&self, counts: HashMap<String, usize>) -> Held {
        let place = |(link, count): (String, usize)| Some((*self.links.get(&*link)?, count));
        counts.into_iter().filter_map(place).collect()
    }
}

// The most marks in one part of the note of `text`, which tells the memory its trial takes.
pub(crate) fn weight(text: &str) -> usize {
    let parts = parts_of(&Envelope::split(text)).into_iter();
    let with_links = parts.filter(|part| part.contains("]]"));
    with_links
        .map(|part| part.bytes().filter(is_mark).count())
        .max()
        .unwrap_or(0)
}

// The body whole where it may go on from its frontmatter, or be read as one.
fn parts_of<'t>(envelope: &Envelope<'t>) -> Vec<&'t str> {
    let whole = match envelope.frontmatter {
        Some(frontmatter) => frontmatter.contains("```") || frontmatter.contains("~~~"),
        None => envelope.body.starts_with("---"),
    };
    if whole {
        vec![envelope.body]
    } else {
        pieces(envelope.body)
    }
}

fn links_of(document: &Document) -> HashMap<String, usize> {
    let mut held = HashMap::new();
    for link in document.links() {
        *held.entry(link_key(&link)).or_default() += 1;
    }
    held
}

// `document` with each paragraph not in another block made a list item.
fn in_lists(document: Document) -> Document {
    let listed = |node: Node| match node.kind {
        NodeKind::Paragraph { .. } => {
            let item = NodeKind::ListItem {
                content: Some(vec![node]),
            };
            Node::from(NodeKind::BulletList {
                content: Some(vec![Node::from(item)]),
            })
        }
        _ => node,
    };
    Document {
        content: document.content.into_iter().map(listed).collect(),
    }
}
