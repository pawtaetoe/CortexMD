// The sidebar's sections in order (docs/03 §4): Server, the pages shared with the user, the
// spaces, then Local; all but Local only while the Server side is open.

use std::collections::BTreeMap;

use app_core::sides::Side;
use app_core::spaces::{SharedRoot, Space};

use crate::api::tree::{SideKind, SideTree};
use crate::page_tree::{Listed, tree_rows};

pub(crate) struct Roots {
    pub server_open: bool,
    pub spaces: Vec<Space>,
    pub shared: Vec<SharedRoot>,
}

fn tree(side: &Side, kind: SideKind, name: &str, pages: Vec<Listed>) -> SideTree {
    SideTree {
        id: side.to_string(),
        kind,
        name: name.to_owned(),
        badge: None,
        archived: false,
        sharer: None,
        writable: true,
        rows: tree_rows(&side.qualify(""), pages),
    }
}

pub(crate) fn side_trees(roots: Roots, pages: Vec<Listed>) -> Vec<SideTree> {
    let mut by_side: BTreeMap<Side, Vec<Listed>> = BTreeMap::new();
    for page in pages {
        let side = Side::of(&page.path).0;
        by_side.entry(side).or_default().push(page);
    }
    let mut take = |side: &Side| by_side.remove(side).unwrap_or_default();
    let mut trees = Vec::new();
    if roots.server_open {
        trees.push(tree(
            &Side::Server,
            SideKind::Server,
            "Synced",
            take(&Side::Server),
        ));
        for root in roots.shared {
            let side = Side::Shared(root.slug.clone());
            let mut shared = tree(&side, SideKind::Shared, &root.title, take(&side));
            shared.writable = root.writable();
            shared.badge = Some(root.level);
            shared.sharer = Some(root.sharer);
            trees.push(shared);
        }
        for space in roots.spaces {
            let side = Side::Space(space.slug.clone());
            let mut tree = tree(&side, SideKind::Space, &space.name, take(&side));
            tree.writable = space.writable();
            tree.archived = space.archived;
            tree.badge = Some(space.role);
            trees.push(tree);
        }
    }
    trees.push(tree(
        &Side::Local,
        SideKind::Local,
        "This device",
        take(&Side::Local),
    ));
    trees
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(path: &str) -> Listed {
        Listed {
            path: path.to_owned(),
            title: path.to_owned(),
            icon: None,
            agent_threads: 0,
            conflict: None,
        }
    }

    fn space(slug: &str, role: &str) -> Space {
        Space {
            slug: slug.to_owned(),
            name: format!("Team {slug}"),
            role: role.to_owned(),
            agents: "write".to_owned(),
            archived: false,
            members: 2,
            repos: Vec::new(),
        }
    }

    fn summary(trees: &[SideTree]) -> Vec<(String, usize, bool)> {
        trees
            .iter()
            .map(|tree| (tree.id.clone(), tree.rows.len(), tree.writable))
            .collect()
    }

    #[test]
    fn with_a_server_the_sections_go_server_shared_spaces_local() {
        let roots = Roots {
            server_open: true,
            spaces: vec![space("ops", "viewer")],
            shared: vec![SharedRoot {
                slug: "plan".to_owned(),
                title: "Plan".to_owned(),
                sharer: "Bob".to_owned(),
                level: "edit".to_owned(),
            }],
        };
        let pages = vec![
            listed("a.md"),
            listed("server:b.md"),
            listed("space:ops:c.md"),
            listed("shared:plan:plan.md"),
        ];
        let trees = side_trees(roots, pages);
        assert_eq!(
            summary(&trees),
            vec![
                ("server".to_owned(), 1, true),
                ("shared:plan".to_owned(), 1, true),
                ("space:ops".to_owned(), 1, false),
                ("local".to_owned(), 1, true),
            ]
        );
        assert_eq!(trees[1].sharer.as_deref(), Some("Bob"));
        assert_eq!(trees[2].badge.as_deref(), Some("viewer"));
        assert_eq!(trees[2].rows[0].key, "space:ops:c");
    }

    #[test]
    fn without_a_server_only_local_shows() {
        let roots = Roots {
            server_open: false,
            spaces: vec![space("ops", "owner")],
            shared: Vec::new(),
        };
        let trees = side_trees(roots, vec![listed("a.md")]);
        assert_eq!(summary(&trees), vec![("local".to_owned(), 1, true)]);
    }
}
