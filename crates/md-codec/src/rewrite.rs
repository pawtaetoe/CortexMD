// A text read and written again, as the editor does it, a few blocks at a time: with the same
// lexer, parser and writer over the same text as for the whole of it, but without holding all of
// it in tokens and nodes at once.

use crate::address::near_addresses;
use crate::meter::{self, Limits, Stopped};
use crate::model::{Document, Node};
use crate::parse::Parser;
use crate::serialize::{Writer, serialize};

// What a text holds and becomes.
pub struct Rewrite<const N: usize> {
    // `Document::links` of what was read.
    pub links: Vec<String>,
    // `Document::spelled_links` of it.
    pub spelled: Vec<String>,
    // The links one small edit makes part of a web address.
    pub near_address: Vec<String>,
    // `serialize` of what was read, as each document `edit` made of it.
    pub written: [String; N],
}

// Bytes of the nodes `edit` may put around a block, in lists that keep room to grow.
const AROUND: usize = 8 * size_of::<Node>();

// `markdown` parsed and written again within `limits`. `edit` gets the document in parts and
// returns each as it is to be written, so it must change every block on its own.
pub fn rewrite<const N: usize>(
    markdown: &str,
    limits: &Limits,
    edit: impl Fn(Document) -> [Document; N],
) -> Result<Rewrite<N>, Stopped> {
    meter::within(limits, || {
        meter::charge(markdown.len());
        if let Some(done) = in_parts(markdown, &edit) {
            return done;
        }
        meter::hold_only(markdown.len());
        let document = Parser::parse(markdown);
        let (links, spelled) = (document.links(), document.spelled_links());
        let near_address = near_addresses(&document, &mut String::new());
        // `edit` makes copies.
        meter::charge(N.saturating_sub(1) * meter::held());
        let written = edit(document).map(serialize);
        Rewrite {
            links,
            spelled,
            near_address,
            written,
        }
    })
}

// `None` where one block says how others read or are written.
fn in_parts<const N: usize>(
    markdown: &str,
    edit: impl Fn(Document) -> [Document; N],
) -> Option<Rewrite<N>> {
    let (mut links, mut spelled, mut near_address) = (Vec::new(), Vec::new(), Vec::new());
    let mut before = String::new();
    let mut kept = 2 * markdown.len();
    let mut writers = [(); N].map(|()| Writer::default());
    let apart = Parser::parse_apart(markdown, |part, size| {
        for (held, found) in [
            (&mut links, part.links()),
            (&mut spelled, part.spelled_links()),
            (&mut near_address, near_addresses(&part, &mut before)),
        ] {
            kept += found
                .iter()
                .map(|link| size_of::<String>() + link.len())
                .sum::<usize>();
            held.extend(found);
        }
        let blocks = part.content.len();
        let mut settled = true;
        let mut written = 0;
        // `edit` makes copies, and may put nodes around each block.
        meter::charge(N.saturating_sub(1) * (size + blocks * AROUND));
        for (writer, part) in writers.iter_mut().zip(edit(part)) {
            writer.add(part.content);
            let (bytes, open) = writer.progress();
            // What a growing text keeps free counts too.
            written += 2 * bytes;
            settled &= open <= blocks.max(1);
        }
        settled.then_some(kept + written)
    });
    let written = writers.map(Writer::finish);
    if !apart || written.iter().any(Option::is_none) {
        return None;
    }
    Some(Rewrite {
        links,
        spelled,
        near_address,
        written: written.map(Option::unwrap_or_default),
    })
}
