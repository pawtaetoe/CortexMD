// A page as the editor opens and saves it: the note's parts as app-core split them, and its
// body as md-codec's block document in Tiptap JSON. md-codec stays the one Markdown
// implementation, so the editor never reads or writes Markdown itself.

use flutter_rust_bridge::frb;

use crate::api::app::BridgeError;
use crate::api::views::{PropertyEdit, edits_of};
use crate::core_calls::{NoteBody, base_of, typed};

// The note as loaded or last saved; a save starts from it (rev compare-and-swap in app-core).
// `properties` is its frontmatter as a JSON object, None when the YAML can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteBase {
    pub frontmatter: String,
    pub body: String,
    pub review: String,
    pub rev: String,
    pub properties: Option<String>,
}

// Frontmatter after property changes, and its properties as a JSON object.
pub struct EditedProperties {
    pub frontmatter: String,
    pub properties: Option<String>,
}

// `frontmatter` (its whole fenced block) with `edits` made by app-core, which changes only
// the edited keys' lines and refuses a known key of the wrong shape (docs/01 §2). Touches
// no file: the editor saves the result with the body.
#[frb(sync)]
pub fn set_properties(
    path: String,
    frontmatter: String,
    edits: Vec<PropertyEdit>,
) -> Result<EditedProperties, BridgeError> {
    let edits = edits_of(edits)?;
    #[derive(serde::Deserialize)]
    struct Edited {
        frontmatter: String,
        properties: Option<serde_json::Value>,
    }
    let edited: Edited = typed(app_core::commands::set_properties(
        path,
        frontmatter,
        edits,
    )?)?;
    Ok(EditedProperties {
        frontmatter: edited.frontmatter,
        properties: edited.properties.as_ref().map(ToString::to_string),
    })
}

// A page opened for editing; `title` from its frontmatter, None to keep the listed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDoc {
    pub path: String,
    pub title: Option<String>,
    pub note: NoteBase,
    pub doc_json: String,
}

// The page at `path` as app-core read it, its body as md-codec's document.
pub(crate) fn page_doc(path: String, note: NoteBody) -> PageDoc {
    let title = note
        .properties
        .as_ref()
        .and_then(|properties| properties.get("title"))
        .and_then(|title| title.as_str())
        .map(str::to_owned);
    PageDoc {
        path,
        title,
        doc_json: md_codec::parse_to_json(&note.body),
        note: base_of(note),
    }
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

// As `markdown_of`, on a bridge worker rather than the UI thread, for saves of whole pages.
pub fn page_markdown(doc_json: String) -> Result<String, BridgeError> {
    markdown_of(doc_json)
}

// md-codec's document of `markdown`, as Tiptap JSON.
#[frb(sync)]
pub fn doc_of(markdown: String) -> String {
    md_codec::parse_to_json(&markdown)
}
