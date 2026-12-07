// `GET /api/v1/events`: Server-Sent Events for the user's vaults (docs/02 §1): `change`
// when notes change, and backup warnings (`backup_failing`, `backup_ok`). Standing
// warnings are sent first. A listener that fell behind gets a `change` with no paths per
// vault, meaning "pull everything". The stream ends within 30 s of the device's revocation.

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::domain::directory::DeviceSession;
use crate::domain::events::ServerEvent;
use crate::http::{AppState, blocking};

pub async fn stream(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let vault_ids: Vec<String> = state
        .directory
        .vaults_of(&session.user)
        .into_iter()
        .map(|access| access.vault_id)
        .collect();
    // Subscribed before the warnings are read, so none falls between them.
    let receiver = state.events.subscribe();
    let standing = state.events.warnings_for(&vault_ids);
    let missed_all: Vec<ServerEvent> = vault_ids
        .iter()
        .map(|vault_id| ServerEvent::Change {
            vault_id: vault_id.clone(),
            paths: Vec::new(),
        })
        .collect();
    let live = stream::unfold(receiver, move |mut receiver| {
        let missed_all = missed_all.clone();
        async move {
            match receiver.recv().await {
                Ok(event) => Some((vec![event], receiver)),
                Err(RecvError::Lagged(_)) => Some((missed_all, receiver)),
                Err(RecvError::Closed) => None,
            }
        }
    })
    .flat_map(stream::iter);
    let events = stream::iter(standing)
        .chain(live)
        .filter(move |event| {
            let mine = vault_ids.iter().any(|id| id == event.vault_id());
            async move { mine }
        })
        .map(|event| Ok(to_sse(&event)))
        .take_until(ended(&state, session.device_id));
    Sse::new(events).keep_alive(KeepAlive::default())
}

// Resolves when the server stops or the device is found revoked, checked every
// `device_recheck` (a CLI revoke writes `server.db` from another process).
fn ended(state: &AppState, device_id: String) -> impl Future<Output = ()> + Send + use<> {
    let closed = state.events.closed();
    let directory = Arc::clone(&state.directory);
    let mut checks = tokio::time::interval(state.device_recheck);
    let revoked = async move {
        // The first tick is immediate, and the token was just checked.
        checks.tick().await;
        loop {
            checks.tick().await;
            let directory = Arc::clone(&directory);
            let device_id = device_id.clone();
            match blocking(move || Ok(directory.device_is_live(&device_id)?)).await {
                Ok(true) => {}
                Ok(false) => return,
                // Ended rather than left open unchecked; the client reconnects.
                Err(error) => {
                    tracing::error!(?error, "Can't check an event stream's device");
                    return;
                }
            }
        }
    };
    async move {
        tokio::select! {
            () = closed => {}
            () = revoked => {}
        }
    }
}

fn to_sse(event: &ServerEvent) -> Event {
    Event::default()
        .event(event.name())
        .json_data(event)
        .unwrap_or_else(|_| Event::default().event(event.name()))
}
