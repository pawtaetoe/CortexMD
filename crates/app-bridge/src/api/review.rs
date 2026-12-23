// Review threads on a page (docs/01 §4, docs/06 §8 and §10) and what the user may do there.
// A thread's passage is `<mark data-c="cN">` in the body; its comments sit in the review block
// closing the file. On a space or shared page threads go through the server as comment
// operations, so someone who may comment but not edit still can; on the user's own pages
// they are the agents' review comments, answered in the file.

use std::sync::Arc;

use app_core::sides::Side;
use app_core::vault_core::PAGE_THREAD_TITLE;
use flutter_rust_bridge::frb;
use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::page::{PageDoc, page_doc};
use crate::core_calls::{NoteBody, on_runtime, typed};

// What the page lets the user do with its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAccess {
    Edit,
    // Read with commenting on (Can comment).
    Comment,
    Read,
}

// `starts_threads`: a passage can take a new thread here (a space or shared page the user may
// comment on); the user's own pages take only agents' threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRights {
    pub access: EditAccess,
    pub starts_threads: bool,
}

// The passage as quoted and the text an agent proposes in its place.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProposedChange {
    pub old: String,
    pub new: String,
}

// One comment; `id` names it to `delete_thread_comment`, and `writer` is `Agent`, `User` (the vault's owner) or a person's name.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ThreadComment {
    pub id: String,
    pub writer: String,
    pub text: String,
}

// An open thread: `title` quotes its passage, `change` is set for an agent's suggestion.
// `on_page`: a thread on the whole page, marking no passage (started with a blank anchor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewThread {
    pub id: String,
    pub title: String,
    pub change: Option<ProposedChange>,
    pub comments: Vec<ThreadComment>,
    pub on_page: bool,
}

// What a thread operation left: the page as this device has it now, and whether the
// operation waits for the server (offline).
pub struct ThreadAnswer {
    pub queued: bool,
    pub page: PageDoc,
}

#[derive(Deserialize)]
struct Card {
    id: String,
    title: String,
    suggestion: Option<ProposedChange>,
    comments: Vec<ThreadComment>,
}

#[derive(Deserialize)]
struct Sent {
    queued: bool,
    note: NoteBody,
}

// The open threads of a review block (a note's `review` part), in file order.
#[frb(sync)]
pub fn review_threads(review: String) -> Vec<ReviewThread> {
    let cards: Vec<Card> = typed(app_core::commands::review_cards(&review)).unwrap_or_default();
    cards
        .into_iter()
        .map(|card| ReviewThread {
            on_page: card.title == PAGE_THREAD_TITLE,
            id: card.id,
            title: card.title,
            change: card.suggestion,
            comments: card.comments,
        })
        .collect()
}

fn rights(side: &Side, writable: Option<bool>, level: Option<&str>) -> PageRights {
    match side {
        Side::Local | Side::Server => PageRights {
            access: EditAccess::Edit,
            starts_threads: false,
        },
        Side::Space(_) => {
            let edits = writable == Some(true);
            PageRights {
                access: if edits {
                    EditAccess::Edit
                } else {
                    EditAccess::Read
                },
                starts_threads: edits,
            }
        }
        Side::Shared(_) => {
            let access = match level {
                Some("edit") => EditAccess::Edit,
                Some("comment") => EditAccess::Comment,
                _ => EditAccess::Read,
            };
            PageRights {
                access,
                starts_threads: access != EditAccess::Read,
            }
        }
    }
}

impl CortexApp {
    // The rights the page at `path` gives from its space role or share level: viewers and
    // archived spaces read; Can comment reads and comments.
    #[frb(sync)]
    pub fn page_rights(&self, path: String) -> PageRights {
        let (side, _) = Side::of(&path);
        let (writable, level) = match &side {
            Side::Space(slug) => {
                let mut spaces = self.app.list_spaces().into_iter();
                let space = spaces.find(|space| space.slug == *slug);
                (space.map(|space| space.writable()), None)
            }
            Side::Shared(slug) => {
                let mut roots = self.app.shared_roots().into_iter();
                let root = roots.find(|root| root.slug == *slug);
                (None, root.map(|root| root.level))
            }
            Side::Local | Side::Server => (None, None),
        };
        rights(&side, writable, level.as_deref())
    }

    // Starts a thread with `text` on `anchor`, a passage found once in one paragraph of the
    // space or shared page at `path`; a blank `anchor` starts one on the whole page.
    pub async fn start_thread(
        &self,
        path: String,
        anchor: String,
        text: String,
    ) -> Result<ThreadAnswer, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let sent: Sent = typed(app.start_comment(path.clone(), anchor, text).await?)?;
            Ok(ThreadAnswer {
                queued: sent.queued,
                page: page_doc(path, sent.note),
            })
        })
        .await
    }

    // Replies `text` on thread `id` of the page at `path`, loaded at `rev`.
    pub async fn reply_thread(
        &self,
        path: String,
        rev: String,
        id: String,
        text: String,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.reply_review(path.clone(), rev, id, text).await?)?;
            Ok(page_doc(path, note))
        })
        .await
    }

    // Resolves thread `id`: its passage stays as plain text.
    pub async fn resolve_thread(
        &self,
        path: String,
        rev: String,
        id: String,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.dismiss_review(path.clone(), rev, id).await?)?;
            Ok(page_doc(path, note))
        })
        .await
    }

    // Accepts the change thread `id` proposes: its passage becomes the suggested text.
    pub async fn accept_change(
        &self,
        path: String,
        rev: String,
        id: String,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.accept_review(path.clone(), rev, id).await?)?;
            Ok(page_doc(path, note))
        })
        .await
    }

    // Deletes the user's own comment `comment` (its id) of thread `id` on a space or shared page.
    pub async fn delete_thread_comment(
        &self,
        path: String,
        id: String,
        comment: String,
    ) -> Result<ThreadAnswer, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let sent: Sent = typed(app.delete_comment(path.clone(), id, comment).await?)?;
            Ok(ThreadAnswer {
                queued: sent.queued,
                page: page_doc(path, sent.note),
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVIEWED: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: suggest` · `status: open`)\n> **Agent:** Shorter.\n```diff\n- x\n+ y\n```\n> **User:** Sure.\n\n### [c2] “one” (`mode: comment_only` · `status: open`)\n> **alice:** Why?\n<!-- cortex-review:end -->\n";

    #[test]
    fn threads_carry_their_change_and_every_comment_with_its_writer() {
        let threads = review_threads(REVIEWED.to_owned());
        let said = |at: usize| -> Vec<(String, String)> {
            let comments = threads[at].comments.iter();
            comments
                .map(|c| (c.writer.clone(), c.text.clone()))
                .collect()
        };
        assert_eq!(threads.len(), 2);
        assert_eq!(
            threads[0].change,
            Some(ProposedChange {
                old: "x".to_owned(),
                new: "y".to_owned()
            })
        );
        assert_eq!(
            said(0),
            [
                ("Agent".to_owned(), "Shorter.".to_owned()),
                ("User".to_owned(), "Sure.".to_owned())
            ]
        );
        assert_eq!(threads[1].change, None);
        assert_eq!(said(1), [("alice".to_owned(), "Why?".to_owned())]);
        assert!(!threads[0].on_page && !threads[1].on_page);
        let ids: std::collections::HashSet<&str> = threads
            .iter()
            .flat_map(|thread| &thread.comments)
            .map(|comment| comment.id.as_str())
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(review_threads(String::new()).is_empty());
    }

    #[test]
    fn a_thread_marking_no_passage_is_on_the_page() {
        let review = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] On the page (`mode: comment_only` · `status: open`)\n> **bob:** Friday?\n<!-- cortex-review:end -->\n";
        let threads = review_threads(review.to_owned());
        assert_eq!(threads.len(), 1);
        assert!(threads[0].on_page);
        assert_eq!(threads[0].comments[0].text, "Friday?");
    }

    #[test]
    fn rights_follow_the_side_role_and_share_level() {
        let space = Side::Space("ops".to_owned());
        let shared = Side::Shared("plan".to_owned());
        let of = |side: &Side, writable, level| {
            let rights = rights(side, writable, level);
            (rights.access, rights.starts_threads)
        };
        assert_eq!(of(&Side::Local, None, None), (EditAccess::Edit, false));
        assert_eq!(of(&Side::Server, None, None), (EditAccess::Edit, false));
        assert_eq!(of(&space, Some(true), None), (EditAccess::Edit, true));
        assert_eq!(of(&space, Some(false), None), (EditAccess::Read, false));
        assert_eq!(of(&space, None, None), (EditAccess::Read, false));
        assert_eq!(of(&shared, None, Some("edit")), (EditAccess::Edit, true));
        assert_eq!(
            of(&shared, None, Some("comment")),
            (EditAccess::Comment, true)
        );
        assert_eq!(of(&shared, None, Some("view")), (EditAccess::Read, false));
        assert_eq!(of(&shared, None, None), (EditAccess::Read, false));
    }
}
