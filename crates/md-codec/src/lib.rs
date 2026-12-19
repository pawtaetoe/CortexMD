// Markdown <-> block document codec for note bodies, byte-compatible with the
// JS editor codec (`src/editor/markdownCodec.js`).
// - `parse` reads Markdown into a `Document` (see `model.rs` for the model).
// - `serialize` writes the canonical form: one final newline, or nothing.
// - The lexer ports marked v17 (GFM) and the editor's tokenizer extensions, so
//   files round-trip byte for byte against the JS codec.

mod edge_whitespace;
mod escape;
mod js;
mod lexer;
mod model;
mod parse;
mod serialize;
#[cfg(feature = "wasm")]
mod wasm;

pub use model::{
    CalloutAttrs, CellAttrs, CodeBlockAttrs, DetailsAttrs, Document, FileEmbedAttrs, HeadingAttrs,
    LinkAttrs, Mark, MathAttrs, Node, NodeKind, OrderedListAttrs, ReviewAttrs, TaskItemAttrs,
    WikilinkAttrs,
};

// Parses a note body (no frontmatter) into a document.
pub fn parse(markdown: &str) -> Document {
    parse::Parser::parse(markdown)
}

// Writes a document as canonical Markdown.
pub fn serialize(doc: &Document) -> String {
    serialize::serialize(doc)
}

// `parse` with the document as Tiptap JSON.
pub fn parse_to_json(markdown: &str) -> String {
    serde_json::to_string(&parse(markdown)).unwrap_or_default()
}

// `serialize` from Tiptap JSON.
pub fn serialize_json(json: &str) -> Result<String, serde_json::Error> {
    let doc: Document = serde_json::from_str(json)?;
    Ok(serialize(&doc))
}
