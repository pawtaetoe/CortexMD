// `[[@slug/...]]` links in this user's own Server pages (docs/06 §5, §6), kept pointing at
// space pages as they move. Only moves made here: other members' moves never touch them,
// and this user's agent's moves on the server are followed there.

use vault_core::Moved;

use crate::commands::human;
use crate::sides::Sides;

// What happened to a space's pages, for the Server side's links into it.
pub enum Relink {
    // They moved inside the space.
    Within(Vec<Moved>),
    // They moved from the Server side into the space.
    Into(Vec<Moved>),
    // They came back under the Server page with this slug.
    Back(String),
}

// Rewrites the Server side's links into the space `slug` as `relink` says. A link left as
// it was is logged, never failing the move: the pages are where they went either way.
pub async fn relink(sides: &Sides, slug: &str, relink: Relink) {
    let (space, actor) = (slug.to_owned(), human());
    let edited = sides
        .server
        .run(move |vault| match relink {
            Relink::Within(moves) => vault.rewrite_space_links(&space, &moves, &actor),
            Relink::Into(moves) => vault.link_into_space(&space, &moves, &actor),
            Relink::Back(under) => vault.unlink_space(&space, &under, &actor),
        })
        .await;
    match edited {
        Ok(Ok(skipped)) => {
            for (path, error) in skipped {
                eprintln!("Left the space links in {path} as they were: {error}");
            }
        }
        Ok(Err(error)) => eprintln!("Couldn't follow the space's moves in your pages: {error}"),
        Err(_) => {
            eprintln!("The Server pages aren't open, so their space links stay as they were.")
        }
    }
}

#[cfg(test)]
mod tests {
    use vault_core::{Actor, ActorKind, VaultPath, VaultService};

    use super::*;
    use crate::sides::tests::opened;

    fn moved(from: &str, to: &str) -> Vec<Moved> {
        vec![Moved {
            from: VaultPath::parse(from).unwrap(),
            to: VaultPath::parse(to).unwrap(),
        }]
    }

    async fn put(service: &VaultService, at: &str, text: &str) {
        let (path, text) = (VaultPath::parse(at).unwrap(), text.to_owned());
        let me = Actor::new("me", ActorKind::Human);
        service
            .run(move |vault| vault.save(&path, text.as_bytes(), None, &me))
            .await
            .unwrap()
            .unwrap();
    }

    async fn text(service: &VaultService, at: &str) -> String {
        let path = VaultPath::parse(at).unwrap();
        let (bytes, _) = service
            .run(move |vault| vault.read(&path))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn server_pages_follow_a_spaces_pages() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        put(&sides.server, "log.md", "[[@team/a]] [[b/c]]\n").await;

        relink(&sides, "team", Relink::Within(moved("a.md", "z/a.md"))).await;
        assert_eq!(
            text(&sides.server, "log.md").await,
            "[[@team/z/a]] [[b/c]]\n"
        );

        // `b` and its sub-pages moved into the space, as `b` there.
        relink(&sides, "team", Relink::Into(moved("b.md", "b.md"))).await;
        let log = text(&sides.server, "log.md").await;
        assert_eq!(log, "[[@team/z/a]] [[@team/b/c]]\n");

        relink(&sides, "team", Relink::Back("team".to_owned())).await;
        let log = text(&sides.server, "log.md").await;
        assert_eq!(log, "[[team/z/a]] [[team/b/c]]\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_the_server_side_closed_the_move_still_stands() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        relink(&sides, "team", Relink::Back("team".to_owned())).await;
        assert!(!sides.server_open().await);
    }
}
