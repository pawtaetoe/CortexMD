// Events for `GET /api/v1/events` (docs/02 §1): vault changes, which make open clients
// pull at once, and backup warnings, kept until a push succeeds (docs/02 §5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::stream::{self, Stream};
use serde::Serialize;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};

// Events a slow listener may fall behind by before it misses some (and is told to pull).
const BACKLOG: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    // Notes or attachments in the vault changed.
    Change {
        vault_id: String,
        paths: Vec<String>,
    },
    // Pushing the vault to its backup remote failed; the next try is in `retry_in_secs`.
    BackupFailing {
        vault_id: String,
        retry_in_secs: u64,
    },
    // A push succeeded after failing, so the warning is over.
    BackupOk {
        vault_id: String,
    },
    // Who is editing `path` now (docs/06 §8); an empty list means no one.
    Presence {
        vault_id: String,
        path: String,
        users: Vec<PresenceUser>,
    },
}

// A member editing a page: their user name and the name people see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PresenceUser {
    pub user: String,
    pub name: String,
}

impl ServerEvent {
    pub fn vault_id(&self) -> &str {
        match self {
            Self::Change { vault_id, .. }
            | Self::BackupFailing { vault_id, .. }
            | Self::BackupOk { vault_id }
            | Self::Presence { vault_id, .. } => vault_id,
        }
    }

    // The SSE event name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Change { .. } => "change",
            Self::BackupFailing { .. } => "backup_failing",
            Self::BackupOk { .. } => "backup_ok",
            Self::Presence { .. } => "presence",
        }
    }

    // The event as `user` is sent it: presence never lists the listener themself.
    pub fn for_listener(mut self, user: &str) -> Self {
        if let Self::Presence { users, .. } = &mut self {
            users.retain(|editing| editing.user != user);
        }
        self
    }
}

#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<ServerEvent>,
    // Each failing vault's latest warning, sent to listeners as they connect.
    warnings: Arc<Mutex<HashMap<String, ServerEvent>>>,
    // Set once the server stops, ending every stream.
    closed: Arc<watch::Sender<bool>>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self {
            sender: broadcast::channel(BACKLOG).0,
            warnings: Arc::default(),
            closed: Arc::new(watch::channel(false).0),
        }
    }
}

impl EventBus {
    // Ends every listener's stream, as the server stops.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    // Resolves once `close` is called.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + use<> {
        let mut closed = self.closed.subscribe();
        async move {
            let _ = closed.wait_for(|closed| *closed).await;
        }
    }

    // Never blocks; with no listener the event is dropped.
    pub fn publish(&self, event: ServerEvent) {
        {
            let mut warnings = self.warnings.lock().unwrap_or_else(PoisonError::into_inner);
            match &event {
                ServerEvent::BackupFailing { vault_id, .. } => {
                    warnings.insert(vault_id.clone(), event.clone());
                }
                ServerEvent::BackupOk { vault_id } => {
                    warnings.remove(vault_id);
                }
                ServerEvent::Change { .. } | ServerEvent::Presence { .. } => {}
            }
        }
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.sender.subscribe()
    }

    // Events from this call on; `None` stands for ones a slow listener missed.
    pub fn listen(&self) -> impl Stream<Item = Option<ServerEvent>> + Send + use<> {
        stream::unfold(self.subscribe(), |mut receiver| async move {
            match receiver.recv().await {
                Ok(event) => Some((Some(event), receiver)),
                Err(RecvError::Lagged(_)) => Some((None, receiver)),
                Err(RecvError::Closed) => None,
            }
        })
    }

    // The standing backup warnings for `vault_ids`.
    pub fn warnings_for(&self, vault_ids: &[String]) -> Vec<ServerEvent> {
        let warnings = self.warnings.lock().unwrap_or_else(PoisonError::into_inner);
        vault_ids
            .iter()
            .filter_map(|vault_id| warnings.get(vault_id).cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    #[tokio::test]
    async fn a_listener_that_fell_behind_is_told_it_missed_events() {
        let bus = EventBus::default();
        let listener = bus.listen();
        let event = ServerEvent::BackupOk {
            vault_id: "v1".to_owned(),
        };
        for _ in 0..=BACKLOG {
            bus.publish(event.clone());
        }
        drop(bus);
        let heard: Vec<_> = listener.collect().await;
        assert_eq!(heard.len(), BACKLOG + 1);
        assert_eq!(heard[0], None);
        assert_eq!(heard[1], Some(event));
    }

    #[test]
    fn a_backup_warning_stands_until_a_push_succeeds() {
        let bus = EventBus::default();
        let ids = vec!["v1".to_owned(), "v2".to_owned()];
        let failing = ServerEvent::BackupFailing {
            vault_id: "v1".to_owned(),
            retry_in_secs: 60,
        };
        bus.publish(failing.clone());
        assert_eq!(bus.warnings_for(&ids), vec![failing]);
        assert!(bus.warnings_for(&["v2".to_owned()]).is_empty());
        bus.publish(ServerEvent::BackupOk {
            vault_id: "v1".to_owned(),
        });
        assert!(bus.warnings_for(&ids).is_empty());
    }

    #[test]
    fn events_serialize_with_their_type() {
        let event = ServerEvent::Change {
            vault_id: "v1".to_owned(),
            paths: vec!["a.md".to_owned()],
        };
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            r#"{"type":"change","vault_id":"v1","paths":["a.md"]}"#,
        );
    }
}
