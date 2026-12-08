// The sidebar's page trees (`crate::page_tree` builds them), flattened in tree order so the
// window shows the rows of unfolded pages in a lazy list.

// One page or folder row.
// - `key`: its path without `.md`, side prefix included; unique within the trees.
// - `path`: the page to open, None for a folder with no page of its own.
// - `descendants`: how many rows follow it inside it, so folding skips them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub key: String,
    pub path: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub depth: u32,
    pub descendants: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideKind {
    Local,
    Server,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideTree {
    pub side: SideKind,
    pub rows: Vec<TreeRow>,
}
