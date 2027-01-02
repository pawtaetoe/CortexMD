// Markdown <-> block document codec for note bodies, byte-compatible with the
// JS editor codec (`src/editor/markdownCodec.js`).
// - `parse` reads Markdown into a `Document` (see `model.rs` for the model).
// - `serialize` writes the canonical form: one final newline, or nothing.
// - The lexer ports marked v17 (GFM) and the editor's tokenizer extensions, so
//   files round-trip byte for byte against the JS codec.

mod address;
mod edge_whitespace;
mod escape;
mod js;
mod lexer;
mod links;
mod meter;
mod model;
mod parse;
mod rewrite;
mod serialize;
#[cfg(feature = "wasm")]
mod wasm;

use serde::Deserialize;

pub use meter::{Limits, Stopped};
pub use model::{
    CalloutAttrs, CellAttrs, CodeBlockAttrs, DetailsAttrs, Document, FileEmbedAttrs, HeadingAttrs,
    LinkAttrs, Mark, MathAttrs, Node, NodeKind, OrderedListAttrs, ReviewAttrs, TaskItemAttrs,
    WikilinkAttrs,
};
pub use rewrite::{Rewrite, rewrite};

// Parses a note body (no frontmatter) into a document.
pub fn parse(markdown: &str) -> Document {
    parse::Parser::parse(markdown)
}

// A to-do line's Markdown as it reads on the page; as written when it is more than words.
pub fn plain_words(markdown: &str) -> String {
    parse(&format!("- [ ] {markdown}"))
        .item_words()
        .unwrap_or_else(|| markdown.to_owned())
}

// Where each block of a note body that is in no other starts, when all stand on their own.
pub fn block_starts(markdown: &str) -> Option<Vec<usize>> {
    lexer::Lexer::block_starts(markdown)
}

// Writes a document as canonical Markdown.
pub fn serialize(doc: &Document) -> String {
    serialize::serialize(doc.clone())
}

// `parse` with the document as Tiptap JSON.
pub fn parse_to_json(markdown: &str) -> String {
    serde_json::to_string(&parse(markdown)).unwrap_or_default()
}

// JSON nesting `serialize_json` accepts, past serde_json's default of 128.
// - Every document `parse` makes fits: lexer nesting stops at 100 levels.
// - Deserializing stays within a 2 MiB stack in debug builds at this depth.
const MAX_JSON_DEPTH: usize = 512;

// `serialize` from Tiptap JSON.
pub fn serialize_json(json: &str) -> Result<String, serde_json::Error> {
    if json_depth(json) > MAX_JSON_DEPTH {
        return Err(serde::de::Error::custom(format!(
            "document nests deeper than {MAX_JSON_DEPTH} levels",
        )));
    }
    let mut deserializer = serde_json::Deserializer::from_str(json);
    deserializer.disable_recursion_limit();
    let doc = Document::deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(serialize(&doc))
}

// Deepest `[`/`{` nesting in `json`, ignoring brackets inside strings.
fn json_depth(json: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0usize);
    let (mut in_string, mut escaped) = (false, false);
    for byte in json.bytes() {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}
