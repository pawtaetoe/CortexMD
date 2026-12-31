// Each side's pages nested by path (`a/b.md` holds the pages in `a/b/`, docs/01 §1) and
// sorted by title, as rows in tree order, each with its own open agent threads.

use std::collections::HashMap;

use app_core::vault_core::compare_text;

use crate::api::tree::{ConflictCopy, TreeRow};

// A listed page: its path as the app names it (side prefix kept), its title and icon, and
// the note it was kept from when it is a conflict copy.
pub(crate) struct Listed {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub agent_threads: u32,
    pub conflict: Option<ConflictCopy>,
}

struct TreeNode {
    key: String,
    path: Option<String>,
    title: String,
    icon: Option<String>,
    agent_threads: u32,
    conflict: Option<ConflictCopy>,
    children: Vec<usize>,
}

#[derive(Default)]
struct Nodes {
    all: Vec<TreeNode>,
    at: HashMap<String, usize>,
    roots: Vec<usize>,
}

// The rows of one side's pages; `prefix` is the side's path prefix, kept in keys and paths.
pub(crate) fn tree_rows(prefix: &str, pages: Vec<Listed>) -> Vec<TreeRow> {
    let mut nodes = Nodes::default();
    for page in pages {
        let plain = page.path.strip_prefix(prefix).unwrap_or(&page.path);
        let key = plain.strip_suffix(".md").unwrap_or(plain).to_owned();
        let index = nodes.node_at(&key, prefix);
        let node = &mut nodes.all[index];
        node.path = Some(page.path);
        node.title = page.title;
        node.icon = page.icon;
        node.agent_threads = page.agent_threads;
        node.conflict = page.conflict;
    }
    let mut roots = std::mem::take(&mut nodes.roots);
    sort_by_title(&mut roots, &nodes.all);
    let mut rows = Vec::with_capacity(nodes.all.len());
    for root in roots {
        flatten(root, 0, &mut nodes.all, &mut rows);
    }
    rows
}

impl Nodes {
    // The node at `key`, made with its parents if new; a parent with no page shows its
    // folder's name.
    fn node_at(&mut self, key: &str, prefix: &str) -> usize {
        if let Some(&index) = self.at.get(key) {
            return index;
        }
        let (parent, name) = match key.rsplit_once('/') {
            Some((parent, name)) => (Some(parent), name),
            None => (None, key),
        };
        let parent = parent.map(|parent| self.node_at(parent, prefix));
        let index = self.all.len();
        self.all.push(TreeNode {
            key: format!("{prefix}{key}"),
            path: None,
            title: name.to_owned(),
            icon: None,
            agent_threads: 0,
            conflict: None,
            children: Vec::new(),
        });
        self.at.insert(key.to_owned(), index);
        match parent {
            Some(parent) => self.all[parent].children.push(index),
            None => self.roots.push(index),
        }
        index
    }
}

// By title in natural order, then by key so equal titles keep one order.
fn sort_by_title(indexes: &mut [usize], nodes: &[TreeNode]) {
    indexes.sort_by(|&a, &b| {
        let (a, b) = (&nodes[a], &nodes[b]);
        compare_text(&a.title, &b.title).then_with(|| a.key.cmp(&b.key))
    });
}

fn flatten(index: usize, depth: u32, nodes: &mut [TreeNode], rows: &mut Vec<TreeRow>) {
    let mut children = std::mem::take(&mut nodes[index].children);
    sort_by_title(&mut children, nodes);
    let node = &mut nodes[index];
    let at = rows.len();
    rows.push(TreeRow {
        key: std::mem::take(&mut node.key),
        path: node.path.take(),
        title: std::mem::take(&mut node.title),
        icon: node.icon.take(),
        agent_threads: node.agent_threads,
        conflict: node.conflict.take(),
        depth,
        descendants: 0,
    });
    for child in children {
        flatten(child, depth + 1, nodes, rows);
    }
    rows[at].descendants = u32::try_from(rows.len() - at - 1).unwrap_or(u32::MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(path: &str, title: &str) -> Listed {
        Listed {
            path: path.to_owned(),
            title: title.to_owned(),
            icon: None,
            agent_threads: 0,
            conflict: None,
        }
    }

    fn outline(rows: &[TreeRow]) -> Vec<(String, u32, u32, bool)> {
        rows.iter()
            .map(|row| {
                let opens = row.path.is_some();
                (row.title.clone(), row.depth, row.descendants, opens)
            })
            .collect()
    }

    #[test]
    fn pages_nest_under_their_parent_page_sorted_by_title() {
        let pages = vec![
            listed("b.md", "beta"),
            listed("a/z.md", "Zed"),
            listed("a.md", "Alpha"),
            listed("a/m.md", "mid"),
        ];
        let rows = tree_rows("", pages);
        assert_eq!(
            outline(&rows),
            vec![
                ("Alpha".to_owned(), 0, 2, true),
                ("mid".to_owned(), 1, 0, true),
                ("Zed".to_owned(), 1, 0, true),
                ("beta".to_owned(), 0, 0, true),
            ]
        );
    }

    #[test]
    fn numbers_in_titles_sort_by_value() {
        let pages = vec![
            listed("c.md", "Week 10"),
            listed("a.md", "week 2"),
            listed("b.md", "Week 1"),
        ];
        let titles: Vec<String> = tree_rows("", pages)
            .into_iter()
            .map(|row| row.title)
            .collect();
        assert_eq!(titles, ["Week 1", "week 2", "Week 10"]);
    }

    #[test]
    fn a_folder_with_no_page_shows_its_name_and_opens_nothing() {
        let rows = tree_rows("", vec![listed("notes/today.md", "Today")]);
        assert_eq!(
            outline(&rows),
            vec![
                ("notes".to_owned(), 0, 1, false),
                ("Today".to_owned(), 1, 0, true)
            ]
        );
        assert_eq!(rows[0].key, "notes");
    }

    #[test]
    fn server_rows_keep_the_side_prefix_in_keys_and_paths() {
        let rows = tree_rows("server:", vec![listed("server:x/y.md", "Y")]);
        assert_eq!(rows[0].key, "server:x");
        assert_eq!(rows[1].key, "server:x/y");
        assert_eq!(rows[1].path.as_deref(), Some("server:x/y.md"));
    }

    #[test]
    fn no_pages_make_no_rows() {
        assert!(tree_rows("", Vec::new()).is_empty());
    }
}
