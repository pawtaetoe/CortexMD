// Comment operations on pages in a space or shared with the user (docs/06 §10, Guest
// Comments), sent through the server's comments route in the order they were made. Each is
// kept in the app's data folder until the server has answered it, so one made offline goes
// once the server is back. They never conflict, as they only add to a thread: one the server
// refuses (the page or thread gone, access lost) is dropped, and one it didn't answer stays
// queued, holding back those after it. One made for another server or account waits, in its
// place, until the user is signed in there again.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use vault_core::{ErrorCode, VaultPath};

use crate::account_commands::segment;
use crate::server_api::{ApiError, ApiResult, ServerApi};
use crate::server_link::Session;
use crate::vault_place::write_data;

const QUEUE_FILE: &str = "comment-queue.json";

// One comment operation, serialized as the server's request body `{ op, ... }`; `anchor` is
// the quoted passage a new thread is anchored on, `comment_id` the comment to delete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum CommentOp {
    Start {
        anchor: String,
        text: String,
    },
    Reply {
        thread: String,
        text: String,
    },
    Delete {
        thread: String,
        #[serde(rename = "commentId")]
        comment_id: String,
    },
    Resolve {
        thread: String,
    },
}

// An operation waiting for the server, with the server and user it was made for. `op_id`
// goes with it, so the server applies it once however often it is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Queued {
    id: u64,
    url: String,
    user: String,
    vault_id: String,
    path: String,
    #[serde(default = "new_op_id")]
    op_id: String,
    #[serde(flatten)]
    op: CommentOp,
}

// The request body: the operation and its id.
#[derive(Serialize)]
struct Sending<'a> {
    #[serde(flatten)]
    op: &'a CommentOp,
    #[serde(rename = "opId")]
    op_id: &'a str,
}

fn new_op_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    next: u64,
    ops: Vec<Queued>,
}

// What became of an operation handed to `send`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Delivered,
    // The server didn't answer; it goes when it does.
    Queued,
}

pub struct CommentQueue {
    api: ServerApi,
    data_dir: PathBuf,
    // Held while operations are sent, so they reach the server one at a time, in order.
    kept: Mutex<Kept>,
}

impl CommentQueue {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            api: ServerApi::new(),
            kept: Mutex::new(load(&data_dir)),
            data_dir,
        }
    }

    // Queues `op` on page `path` of vault `vault_id` behind any waiting, then sends what it
    // can. A refusal of `op` itself is its error; others refused meanwhile are dropped.
    pub async fn send(
        &self,
        session: &Session,
        vault_id: &str,
        path: &VaultPath,
        op: CommentOp,
    ) -> ApiResult<Sent> {
        let mut kept = self.kept.lock().await;
        let id = kept.next;
        kept.next += 1;
        kept.ops.push(Queued {
            id,
            url: session.url.clone(),
            user: session.user.clone(),
            vault_id: vault_id.to_owned(),
            path: path.as_str().to_owned(),
            op_id: new_op_id(),
            op,
        });
        self.keep(&kept);
        let answered = self.flush(&mut kept, session).await;
        match answered.into_iter().find(|(done, _)| *done == id) {
            Some((_, Ok(()))) => Ok(Sent::Delivered),
            Some((_, Err(error))) => Err(error),
            None => Ok(Sent::Queued),
        }
    }

    // Sends what is waiting, as when the server is back.
    pub async fn replay(&self, session: &Session) {
        let mut kept = self.kept.lock().await;
        if !kept.ops.is_empty() {
            self.flush(&mut kept, session).await;
        }
    }

    // Sends the operations made for `session` in order until one gets no answer, keeping the
    // file in step after each, so none is sent twice by a later run; what each answered, by
    // id. Those for another server or account stay where they are.
    async fn flush(&self, kept: &mut Kept, session: &Session) -> Vec<(u64, ApiResult<()>)> {
        let mut answered = Vec::new();
        let mut at = 0;
        while let Some(next) = kept.ops.get(at).cloned() {
            if next.url != session.url || next.user != session.user {
                at += 1;
                continue;
            }
            let result = self.post(session, &next).await;
            if result.as_ref().is_err_and(unanswered) {
                break;
            }
            if let Err(error) = &result {
                eprintln!("The server refused a queued comment, so it was dropped: {error:?}");
            }
            answered.push((next.id, result));
            kept.ops.remove(at);
            self.keep(kept);
        }
        answered
    }

    // `POST /api/v1/vaults/<vault_id>/comments?path=<page> { op, ..., opId }`.
    async fn post(&self, session: &Session, queued: &Queued) -> ApiResult<()> {
        let (vault, page) = (segment(&queued.vault_id), segment(&queued.path));
        let route = format!("/api/v1/vaults/{vault}/comments?path={page}");
        let body = Sending {
            op: &queued.op,
            op_id: &queued.op_id,
        };
        self.api.post_done_with(session, &route, &body).await
    }

    fn keep(&self, kept: &Kept) {
        let saved = serde_json::to_string(kept)
            .map_err(io::Error::other)
            .and_then(|text| write_data(&self.data_dir, QUEUE_FILE, &text));
        if let Err(error) = saved {
            eprintln!(
                "Couldn't keep the queued comments; they go only while the app runs: {error}"
            );
        }
    }
}

// Whether the server never answered `error`, so trying again later may work: no network, a
// token to pair again, too many tries, or a failure on the server's side.
fn unanswered(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Offline
            | ApiError::Refused
            | ApiError::RateLimited(_)
            | ApiError::Code(ErrorCode::Internal, _),
    )
}

// A file that can't be parsed or read is set aside, so the next save can't overwrite it:
// - `<QUEUE_FILE>.damaged` when it isn't a queue (bad JSON or bytes).
// - `<QUEUE_FILE>.unreadable` when reading it fails.
fn load(data_dir: &std::path::Path) -> Kept {
    let path = data_dir.join(QUEUE_FILE);
    match fs::read(&path) {
        Ok(bytes) => parse(&bytes).unwrap_or_else(|error| {
            set_aside(data_dir, "damaged", &error);
            Kept::default()
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Kept::default(),
        Err(error) => {
            set_aside(data_dir, "unreadable", &error);
            Kept::default()
        }
    }
}

// A delete queued by a version from before comments had ids names a place in the thread, which
// may be another comment's by now, so it is dropped and the comment stays.
fn parse(bytes: &[u8]) -> serde_json::Result<Kept> {
    let mut file: Value = serde_json::from_slice(bytes)?;
    if let Some(ops) = file.get_mut("ops").and_then(Value::as_array_mut) {
        let queued = ops.len();
        ops.retain(|op| op["op"] != "delete" || op.get("commentId").is_some());
        if ops.len() < queued {
            eprintln!(
                "Dropped {} comment deletes queued by an older version, which don't say which comment.",
                queued - ops.len(),
            );
        }
    }
    serde_json::from_value(file)
}

fn set_aside(data_dir: &std::path::Path, why: &str, error: &dyn std::fmt::Display) {
    let aside = data_dir.join(format!("{QUEUE_FILE}.{why}"));
    match fs::rename(data_dir.join(QUEUE_FILE), &aside) {
        Ok(()) => eprintln!(
            "The queued comments are {why}, so they were set aside in {}: {error}",
            aside.display(),
        ),
        Err(moved) => {
            eprintln!("The queued comments are {why} and couldn't be set aside: {error}; {moved}")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::Router;
    use axum::extract::{Path, RawQuery};
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::post;
    use serde_json::json;

    use super::*;
    use crate::lock;
    use crate::server_api::tests::{serve, session};

    type Heard = Arc<std::sync::Mutex<Vec<(String, String, Value)>>>;

    // A stand-in server: down while `down` is set, refusing everything on `p-gone`.
    async fn fake(down: Arc<AtomicBool>) -> (String, Heard) {
        let heard: Heard = Arc::default();
        let into = Arc::clone(&heard);
        let comments = post(
            move |Path(vault): Path<String>,
                  RawQuery(query): RawQuery,
                  axum::Json(body): axum::Json<Value>| {
                let down = down.load(Ordering::SeqCst);
                if !down {
                    lock(&into).push((vault.clone(), query.unwrap_or_default(), body));
                }
                async move {
                    if down {
                        return StatusCode::BAD_GATEWAY.into_response();
                    }
                    if vault == "p-gone" {
                        let body = json!({ "code": "NOT_FOUND" });
                        return (StatusCode::NOT_FOUND, axum::Json(body)).into_response();
                    }
                    axum::Json(json!({ "id": "c1", "comments": [] })).into_response()
                }
            },
        );
        let app = Router::new().route("/api/v1/vaults/{vault}/comments", comments);
        (serve(app).await.0, heard)
    }

    fn page(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn start(text: &str) -> CommentOp {
        CommentOp::Start {
            anchor: "the plan".to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn operations_read_as_the_servers_request_bodies() {
        let bodies = [
            (
                start("Why?"),
                json!({ "op": "start", "anchor": "the plan", "text": "Why?" }),
            ),
            (
                CommentOp::Delete {
                    thread: "c1".to_owned(),
                    comment_id: "9f".to_owned(),
                },
                json!({ "op": "delete", "thread": "c1", "commentId": "9f" }),
            ),
            (
                CommentOp::Resolve {
                    thread: "c1".to_owned(),
                },
                json!({ "op": "resolve", "thread": "c1" }),
            ),
        ];
        for (op, body) in bodies {
            assert_eq!(serde_json::to_value(&op).unwrap(), body);
        }
    }

    #[tokio::test]
    async fn an_answered_operation_goes_at_once() {
        let (url, heard) = fake(Arc::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let sent = queue
            .send(
                &session(&url),
                "p-0123456789ab",
                &page("acme/plan.md"),
                start("Why?"),
            )
            .await;
        assert_eq!(sent, Ok(Sent::Delivered));
        let (vault, query, mut body) = lock(&heard)[0].clone();
        assert_eq!(vault, "p-0123456789ab");
        assert_eq!(query, "path=acme%2Fplan%2Emd");
        let op_id = body["opId"].take();
        let op_id = op_id.as_str().unwrap();
        assert!(op_id.len() == 32 && op_id.bytes().all(|byte| byte.is_ascii_hexdigit()));
        body.as_object_mut().unwrap().remove("opId");
        assert_eq!(
            body,
            json!({ "op": "start", "anchor": "the plan", "text": "Why?" })
        );
        assert!(load(dir.path()).ops.is_empty());
    }

    #[tokio::test]
    async fn an_operation_keeps_its_id_until_the_server_answers() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let at = session(&url);
        let queue = CommentQueue::new(dir.path().to_path_buf());
        for text in ["first", "second"] {
            queue
                .send(&at, "s-team", &page("plan.md"), start(text))
                .await
                .unwrap();
        }
        let kept: Vec<String> = load(dir.path())
            .ops
            .into_iter()
            .map(|op| op.op_id)
            .collect();
        assert_ne!(kept[0], kept[1]);
        down.store(false, Ordering::SeqCst);
        CommentQueue::new(dir.path().to_path_buf())
            .replay(&at)
            .await;
        let sent: Vec<Value> = lock(&heard)
            .iter()
            .map(|(_, _, body)| body["opId"].clone())
            .collect();
        assert_eq!(sent, [json!(kept[0]), json!(kept[1])]);
    }

    #[tokio::test]
    async fn operations_made_offline_are_kept_and_go_in_order_once_the_server_is_back() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let at = session(&url);
        {
            let queue = CommentQueue::new(dir.path().to_path_buf());
            for text in ["first", "second"] {
                let sent = queue
                    .send(&at, "s-team", &page("plan.md"), start(text))
                    .await;
                assert_eq!(sent, Ok(Sent::Queued));
            }
        }
        assert_eq!(load(dir.path()).ops.len(), 2);

        // Another launch finds them and sends them once the server answers.
        down.store(false, Ordering::SeqCst);
        let queue = CommentQueue::new(dir.path().to_path_buf());
        queue.replay(&at).await;
        let texts: Vec<Value> = lock(&heard)
            .iter()
            .map(|(_, _, body)| body["text"].clone())
            .collect();
        assert_eq!(texts, [json!("first"), json!("second")]);
        assert!(load(dir.path()).ops.is_empty());
    }

    #[tokio::test]
    async fn a_new_operation_waits_behind_those_queued_before_it() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let at = session(&url);
        queue
            .send(&at, "s-team", &page("plan.md"), start("first"))
            .await
            .unwrap();
        down.store(false, Ordering::SeqCst);
        let sent = queue
            .send(&at, "s-team", &page("plan.md"), start("second"))
            .await;
        assert_eq!(sent, Ok(Sent::Delivered));
        let texts: Vec<Value> = lock(&heard)
            .iter()
            .map(|(_, _, body)| body["text"].clone())
            .collect();
        assert_eq!(texts, [json!("first"), json!("second")]);
    }

    #[tokio::test]
    async fn a_refused_operation_is_dropped_and_never_holds_back_the_rest() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let at = session(&url);
        queue
            .send(&at, "p-gone", &page("old.md"), start("lost"))
            .await
            .unwrap();
        queue
            .send(&at, "s-team", &page("plan.md"), start("kept"))
            .await
            .unwrap();
        down.store(false, Ordering::SeqCst);
        queue.replay(&at).await;
        let vaults: Vec<String> = lock(&heard)
            .iter()
            .map(|(vault, _, _)| vault.clone())
            .collect();
        assert_eq!(vaults, ["p-gone", "s-team"]);
        assert!(load(dir.path()).ops.is_empty());

        // Refused when sent now, it says why.
        let refused = queue
            .send(&at, "p-gone", &page("old.md"), start("again"))
            .await;
        assert_eq!(refused, Err(ApiError::Code(ErrorCode::NotFound, None)));
        assert!(load(dir.path()).ops.is_empty());
    }

    #[tokio::test]
    async fn an_operation_for_another_account_is_never_sent_as_this_one() {
        let (url, heard) = fake(Arc::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let sent = queue
            .send(&session(&gone), "s-team", &page("plan.md"), start("x"))
            .await;
        assert_eq!(sent, Ok(Sent::Queued));
        let mut bob = session(&url);
        bob.user = "bob".to_owned();
        queue.replay(&bob).await;
        assert!(lock(&heard).is_empty());
        assert_eq!(load(dir.path()).ops.len(), 1);
    }

    fn texts(heard: &Heard) -> Vec<Value> {
        lock(heard)
            .iter()
            .map(|(_, _, body)| body["text"].clone())
            .collect()
    }

    #[tokio::test]
    async fn a_comment_for_another_account_waits_for_that_account() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let alice = session(&url);
        let mut bob = session(&url);
        bob.user = "bob".to_owned();
        queue
            .send(&alice, "s-team", &page("plan.md"), start("from alice"))
            .await
            .unwrap();
        down.store(false, Ordering::SeqCst);

        queue.replay(&bob).await;
        assert!(texts(&heard).is_empty());
        assert_eq!(load(dir.path()).ops.len(), 1);

        // Back as alice, it goes once and leaves the queue.
        queue.replay(&alice).await;
        queue.replay(&alice).await;
        assert_eq!(texts(&heard), [json!("from alice")]);
        assert!(load(dir.path()).ops.is_empty());
    }

    #[tokio::test]
    async fn other_accounts_comments_keep_their_place_in_the_queue() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, heard) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        let alice = session(&url);
        let mut bob = session(&url);
        bob.user = "bob".to_owned();
        for (at, text) in [
            (&alice, "alice 1"),
            (&bob, "bob 1"),
            (&alice, "alice 2"),
            (&bob, "bob 2"),
        ] {
            queue
                .send(at, "s-team", &page("plan.md"), start(text))
                .await
                .unwrap();
        }
        down.store(false, Ordering::SeqCst);

        queue.replay(&alice).await;
        assert_eq!(texts(&heard), [json!("alice 1"), json!("alice 2")]);
        let waiting: Vec<String> = load(dir.path()).ops.into_iter().map(|op| op.user).collect();
        assert_eq!(waiting, ["bob", "bob"]);

        // Bob's new comment goes behind his queued ones.
        let sent = queue
            .send(&bob, "s-team", &page("plan.md"), start("bob 3"))
            .await;
        assert_eq!(sent, Ok(Sent::Delivered));
        assert_eq!(
            texts(&heard),
            [
                json!("alice 1"),
                json!("alice 2"),
                json!("bob 1"),
                json!("bob 2"),
                json!("bob 3"),
            ],
        );
        assert!(load(dir.path()).ops.is_empty());
    }

    #[tokio::test]
    async fn a_damaged_queue_file_is_set_aside_not_overwritten() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, _) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(QUEUE_FILE), "{ not json").unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        queue
            .send(&session(&url), "s-team", &page("plan.md"), start("new"))
            .await
            .unwrap();
        let aside = fs::read_to_string(dir.path().join(format!("{QUEUE_FILE}.damaged"))).unwrap();
        assert_eq!(aside, "{ not json");
        assert_eq!(load(dir.path()).ops.len(), 1);
    }

    #[tokio::test]
    async fn an_unreadable_queue_file_is_set_aside_not_overwritten() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, _) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"{\"next\":1,\"ops\":[\"\xff\"]}";
        fs::write(dir.path().join(QUEUE_FILE), bytes).unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        queue
            .send(&session(&url), "s-team", &page("plan.md"), start("new"))
            .await
            .unwrap();
        let aside = fs::read(dir.path().join(format!("{QUEUE_FILE}.damaged"))).unwrap();
        assert_eq!(aside, bytes);
        assert_eq!(load(dir.path()).ops.len(), 1);
    }

    #[tokio::test]
    async fn a_queue_file_that_cant_be_read_is_set_aside_not_overwritten() {
        let down = Arc::new(AtomicBool::new(true));
        let (url, _) = fake(Arc::clone(&down)).await;
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join(QUEUE_FILE);
        fs::create_dir(&blocked).unwrap();
        fs::write(blocked.join("kept"), "old").unwrap();
        let queue = CommentQueue::new(dir.path().to_path_buf());
        queue
            .send(&session(&url), "s-team", &page("plan.md"), start("new"))
            .await
            .unwrap();
        let aside = dir.path().join(format!("{QUEUE_FILE}.unreadable"));
        assert_eq!(fs::read_to_string(aside.join("kept")).unwrap(), "old");
        assert_eq!(load(dir.path()).ops.len(), 1);
    }

    #[tokio::test]
    async fn an_old_queued_delete_by_place_is_dropped_and_the_rest_still_go() {
        let (url, heard) = fake(Arc::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let at = session(&url);
        let queued = |id: u64, op: Value| {
            let mut queued = json!({
                "id": id, "url": at.url, "user": at.user, "vaultId": "s-team",
                "path": "plan.md", "opId": format!("op-{id}"),
            });
            let fields = queued.as_object_mut().unwrap();
            fields.extend(op.as_object().unwrap().clone());
            queued
        };
        let file = json!({ "next": 3, "ops": [
            queued(0, json!({ "op": "reply", "thread": "c1", "text": "before" })),
            queued(1, json!({ "op": "delete", "thread": "c1", "comment": 0 })),
            queued(2, json!({ "op": "delete", "thread": "c1", "commentId": "9f" })),
        ] });
        fs::write(dir.path().join(QUEUE_FILE), file.to_string()).unwrap();
        CommentQueue::new(dir.path().to_path_buf())
            .replay(&at)
            .await;
        let sent: Vec<Value> = lock(&heard)
            .iter()
            .map(|(_, _, body)| body["opId"].clone())
            .collect();
        assert_eq!(sent, [json!("op-0"), json!("op-2")]);
        assert!(load(dir.path()).ops.is_empty());
        let aside = dir.path().join(format!("{QUEUE_FILE}.damaged"));
        assert!(!aside.exists());
    }
}
