// `GET /api/v1/events`: Server-Sent Events for the user's vaults (docs/02 §1): `change`
// when notes change, and backup warnings (`backup_failing`, `backup_ok`). Standing
// warnings are sent first. A listener that fell behind gets a `change` with no paths per
// vault, meaning "pull everything".

use std::convert::Infallible;

use axum::extract::{Extension, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::domain::directory::DeviceSession;
use crate::domain::events::ServerEvent;
use crate::http::AppState;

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
        .take_until(state.events.closed());
    Sse::new(events).keep_alive(KeepAlive::default())
}

fn to_sse(event: &ServerEvent) -> Event {
    Event::default()
        .event(event.name())
        .json_data(event)
        .unwrap_or_else(|_| Event::default().event(event.name()))
}
