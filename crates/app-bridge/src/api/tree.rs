// The sidebar's page trees (`crate::page_tree` builds them), flattened in tree order so the
// window shows the rows of unfolded pages in a lazy list.

use flutter_rust_bridge::frb;

// One page or folder row.
// - `key`: its path without `.md`, side prefix included; unique within the trees.
// - `path`: the page to open, None for a folder with no page of its own.
// - `descendants`: how many rows follow it inside it, so folding skips them.
// - `agent_threads`: its open threads an agent started; a person's are never counted.
// - `conflict`: set on a conflict copy (`<name>.conflict-<device>.md`, docs/03 §2).
#[frb]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub key: String,
    pub path: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub depth: u32,
    pub descendants: u32,
    #[frb(default = 0)]
    pub agent_threads: u32,
    pub conflict: Option<ConflictCopy>,
}

// A conflict copy's page: `original` is the note beside it that it was kept from, None once
// that note was binned, moved or renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictCopy {
    pub original: Option<String>,
}

// Which kind of root a tree is (docs/03 §4, docs/06 §1, §10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideKind {
    Local,
    Server,
    Space,
    Shared,
}

// One side's tree and what its heading shows.
// - `id`: the side as app-core's commands take it: `local`, `server`, `space:<slug>` or
//   `shared:<root-slug>`.
// - `name`: Local, Server, the space's name or the shared page's title.
// - `badge`: a space's role (`owner`, `editor`, `viewer`) or a shared page's level (`view`,
//   `comment`, `edit`).
// - `sharer`: who shared a shared page.
// - `writable`: whether pages may be made, moved or binned here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideTree {
    pub id: String,
    pub kind: SideKind,
    pub name: String,
    pub badge: Option<String>,
    pub archived: bool,
    pub sharer: Option<String>,
    pub writable: bool,
    pub rows: Vec<TreeRow>,
}
