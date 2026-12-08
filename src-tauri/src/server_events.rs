// The server's event stream (docs/02 §1, docs/06 §8), followed best effort while this device
// is paired: a `change` starts a round on the vault it names, the Server side's or a space's,
// and each connect starts one on every root, for what was missed meanwhile, and sends the
// comments queued offline; `presence` events go to `Presence`. Reconnects with backoff.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::comment_queue::CommentQueue;
use crate::presence::{Presence, PresenceEvent};
use crate::server_link::ServerLink;
use crate::spaces::SpaceManager;
use crate::sync_runner::Syncer;

// The stream reconnects after this, doubling to the most.
const RECONNECT_FIRST: Duration = Duration::from_secs(2);
const RECONNECT_MOST: Duration = Duration::from_secs(300);

// One event off the stream that something here acts on.
#[derive(Debug, PartialEq)]
enum StreamEvent {
    // A vault changed; None when the event didn't say which.
    Change(Option<String>),
    Presence(PresenceEvent),
}

#[derive(Deserialize)]
struct ChangeData {
    vault_id: String,
}

pub struct ServerEvents {
    link: Arc<ServerLink>,
    personal: Arc<Syncer>,
    spaces: Arc<SpaceManager>,
    presence: Arc<Presence>,
    comments: Arc<CommentQueue>,
    relink: Notify,
    stop: CancellationToken,
}

impl ServerEvents {
    pub fn new(
        link: Arc<ServerLink>,
        personal: Arc<Syncer>,
        spaces: Arc<SpaceManager>,
        presence: Arc<Presence>,
        comments: Arc<CommentQueue>,
    ) -> Arc<Self> {
        Arc::new(Self {
            link,
            personal,
            spaces,
            presence,
            comments,
            relink: Notify::new(),
            stop: CancellationToken::new(),
        })
    }

    pub fn start(self: &Arc<Self>, runtime: &tokio::runtime::Handle) {
        runtime.spawn(Arc::clone(self).follow());
    }

    #[cfg(test)]
    pub fn stop(&self) {
        self.stop.cancel();
    }

    // The server was turned on or off, or paired again: the stream reconnects.
    pub fn relinked(&self) {
        self.relink.notify_one();
    }

    async fn follow(self: Arc<Self>) {
        let mut wait = RECONNECT_FIRST;
        loop {
            if let Some(Ok(session)) = self.link.session().await
                && let Ok(response) = self.link.events(&session).await
            {
                wait = RECONNECT_FIRST;
                self.catch_up();
                // Comments queued while offline go while the stream is read.
                let following = async {
                    tokio::join!(self.comments.replay(&session), self.read(response));
                };
                tokio::select! {
                    () = self.stop.cancelled() => return,
                    () = self.relink.notified() => continue,
                    () = following => {}
                }
            }
            tokio::select! {
                () = self.stop.cancelled() => return,
                () = self.relink.notified() => wait = RECONNECT_FIRST,
                () = tokio::time::sleep(wait) => wait = (wait * 2).min(RECONNECT_MOST),
            }
        }
    }

    // Every root syncs, and the spaces are listed again.
    fn catch_up(&self) {
        self.personal.request();
        self.spaces.request_all();
        self.spaces.refresh_soon();
    }

    async fn read(&self, mut response: reqwest::Response) {
        let mut buffer = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            buffer.extend_from_slice(&chunk);
            for event in take_events(&mut buffer) {
                self.dispatch(event).await;
            }
        }
    }

    async fn dispatch(&self, event: StreamEvent) {
        match event {
            StreamEvent::Change(Some(vault_id)) => match self.spaces.syncer_for_vault(&vault_id) {
                Some(space) => {
                    space.request();
                }
                None => {
                    self.personal.request();
                }
            },
            // It might be any root's: sync them all, to be safe.
            StreamEvent::Change(None) => {
                self.personal.request();
                self.spaces.request_all();
            }
            StreamEvent::Presence(event) => self.presence.heard(event).await,
        }
    }
}

// Takes the whole events from `buffer` (Server-Sent Events, blank-line separated), leaving a
// partial one: each `change`, with the vault it names when readable, and each readable
// `presence`. Others are dropped.
fn take_events(buffer: &mut Vec<u8>) -> Vec<StreamEvent> {
    let mut events = Vec::new();
    while let Some(end) = buffer.windows(2).position(|pair| pair == b"\n\n") {
        let block: Vec<u8> = buffer.drain(..end + 2).collect();
        let text = String::from_utf8_lossy(&block);
        let mut event = "message";
        let mut data = String::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("event:") {
                event = name.trim();
            } else if let Some(more) = line.strip_prefix("data:") {
                data.push_str(more.trim());
            }
        }
        match event {
            "change" => {
                let named = serde_json::from_str::<ChangeData>(&data).ok();
                events.push(StreamEvent::Change(named.map(|data| data.vault_id)));
            }
            "presence" => {
                if let Ok(presence) = serde_json::from_str(&data) {
                    events.push(StreamEvent::Presence(presence));
                }
            }
            _ => {}
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orphans::Orphans;
    use crate::presence::PresenceUser;
    use crate::sides::SyncedRoots;
    use crate::spaces::SpaceSetup;
    use crate::sync_runner::tests::{eventually, paired, put, text};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_change_on_the_server_reaches_the_copy_through_its_events() {
        let paired = paired().await;
        let runtime = tokio::runtime::Handle::current();
        let data_dir = paired.dir.path().to_path_buf();
        let spaces = SpaceManager::new(SpaceSetup {
            link: Arc::clone(&paired.link),
            roots: Arc::new(SyncedRoots::default()),
            orphans: Arc::new(Orphans::new(paired.copy.queue(), data_dir.clone())),
            index_cache: data_dir.join("cache"),
            data_dir,
            device_id: "dev1".to_owned(),
            runtime: runtime.clone(),
            notify: Arc::new(|_| {}),
        });
        let presence = Presence::new(
            Arc::clone(&paired.link),
            Arc::clone(&spaces),
            Arc::new(|_| {}),
        );
        let comments = Arc::new(CommentQueue::new(paired.dir.path().to_path_buf()));
        let events = ServerEvents::new(
            Arc::clone(&paired.link),
            Arc::clone(&paired.syncer),
            spaces,
            presence,
            comments,
        );
        events.start(&runtime);
        // The stream's first connect syncs once; then only its events do.
        eventually("the first round", async || {
            paired.syncer.status().last_synced.is_some()
        })
        .await;
        put(paired.on_server(), "trip.md", "# Trip\n").await;
        eventually("the change reaching the copy", async || {
            text(&paired.copy, "trip.md").await.is_some()
        })
        .await;
        events.stop();
        paired.syncer.stop();
    }

    #[test]
    fn whole_change_events_name_their_vault() {
        let mut buffer = b"event: change\ndata: {\"type\":\"change\",\"vault_id\":\"v1\",\"paths\":[]}\n\nevent: chan"
            .to_vec();
        assert_eq!(
            take_events(&mut buffer),
            [StreamEvent::Change(Some("v1".to_owned()))]
        );
        assert_eq!(buffer, b"event: chan");
        let mut other =
            b"event: change\ndata: {\"vault_id\":\"s-team\"}\n\n:keep-alive\n\n".to_vec();
        assert_eq!(
            take_events(&mut other),
            [StreamEvent::Change(Some("s-team".to_owned()))]
        );
        assert!(other.is_empty());
        let mut warning = b"event: backup_failing\ndata: {\"vault_id\":\"v1\"}\n\n".to_vec();
        assert!(take_events(&mut warning).is_empty());
        // An unreadable change might be any root's.
        let mut odd = b"event: change\ndata: ?\n\n".to_vec();
        assert_eq!(take_events(&mut odd), [StreamEvent::Change(None)]);
    }

    #[test]
    fn presence_events_say_who_is_editing_where() {
        let mut buffer = b"event: presence\ndata: {\"vault_id\":\"s-team\",\"path\":\"plan.md\",\"users\":[{\"user\":\"bea\",\"name\":\"Bea\"}]}\n\nevent: presence\ndata: nonsense\n\n"
            .to_vec();
        let expected = PresenceEvent {
            vault_id: "s-team".to_owned(),
            path: Some("plan.md".to_owned()),
            users: vec![PresenceUser {
                user: "bea".to_owned(),
                name: "Bea".to_owned(),
            }],
        };
        assert_eq!(take_events(&mut buffer), [StreamEvent::Presence(expected)]);
    }
}
