// A page as the editor opens and saves it: the note's parts as app-core split them, and its
// body as md-codec's block document in Tiptap JSON. md-codec stays the one Markdown
// implementation, so the editor never reads or writes Markdown itself.

use flutter_rust_bridge::frb;

use crate::api::app::BridgeError;

// The note as loaded or last saved; a save starts from it (rev compare-and-swap in app-core).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteBase {
    pub frontmatter: String,
    pub body: String,
    pub review: String,
    pub rev: String,
}

// A page opened for editing; `title` from its frontmatter, None to keep the listed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDoc {
    pub path: String,
    pub title: Option<String>,
    pub note: NoteBase,
    pub doc_json: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStatus {
    // Written as sent.
    Saved,
    // Written with other writers' changes merged in; `doc_json` shows the result.
    Merged,
    // The edits overlapped another writer's and went to `copy`; the file is as it stands.
    Conflict,
    // The note was deleted meanwhile; the edits went to `copy`.
    Deleted,
}

// What a save did. `note` is the file now (none when deleted); `doc_json` its body's
// document, only when it differs from what was sent (merged or conflict).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    pub status: SaveStatus,
    pub note: Option<NoteBase>,
    pub doc_json: Option<String>,
    pub copy: Option<String>,
}

// The Markdown md-codec writes for a document given as Tiptap JSON.
#[frb(sync)]
pub fn markdown_of(doc_json: String) -> Result<String, BridgeError> {
    md_codec::serialize_json(&doc_json).map_err(BridgeError::internal)
}

// md-codec's document of `markdown`, as Tiptap JSON.
#[frb(sync)]
pub fn doc_of(markdown: String) -> String {
    md_codec::parse_to_json(&markdown)
}
