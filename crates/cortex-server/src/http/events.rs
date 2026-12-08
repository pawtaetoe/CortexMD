// `GET /api/v1/events`: Server-Sent Events for the user's vaults (docs/02 §1): `change`
// when notes change, backup warnings (`backup_failing`, `backup_ok`), and `presence` with
// who else is editing a page (docs/06 §8). Standing warnings and presence are sent first.
// Share roots are read afresh per event, so roots added or ended mid-stream apply at once.
// A listener that fell behind gets a `change` with no paths per vault, meaning "pull
// everything". The stream ends within 30 s of the device's revocation.

use std::collections::HashSet;
use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::db::users::UserRow;
use crate::domain::directory::DeviceSession;
use crate::domain::events::ServerEvent;
use crate::domain::shares::{self, is_share_root};
use crate::http::share_root;
use crate::http::vaults::vaults_of;
use crate::http::{ApiError, AppState, blocking};

pub async fn stream(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let own: Arc<HashSet<String>> = Arc::new(
        vaults_of(&state, &session)
            .await?
            .into_iter()
            .map(|access| access.vault_id)
            .collect(),
    );
    // Subscribed before the standing events are read, so none falls between them.
    let receiver = state.events.subscribe();
    let mut vault_ids: Vec<String> = own.iter().cloned().collect();
    vault_ids.extend(share_root_ids(&state, &session.user).await?);
    let mut standing = state.events.warnings_for(&vault_ids);
    standing.extend(state.presence.standing(&vault_ids));
    let user = session.user.name.clone();
    // `None` stands for events missed while the listener fell behind.
    let live = stream::unfold(receiver, |mut receiver| async move {
        match receiver.recv().await {
            Ok(event) => Some((Some(event), receiver)),
            Err(RecvError::Lagged(_)) => Some((None, receiver)),
            Err(RecvError::Closed) => None,
        }
    });
    let (routing, listener) = (state.clone(), session.user.clone());
    let live = live
        .then(move |event| {
            let (state, listener, own) = (routing.clone(), listener.clone(), Arc::clone(&own));
            async move { route(&state, &listener, &own, event).await }
        })
        .flat_map(stream::iter);
    let events = stream::iter(standing)
        .chain(live)
        .map(move |event| Ok(to_sse(&event.for_listener(&user))))
        .take_until(ended(&state, session.device_id));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

// The share roots `user` has now, by vault id.
async fn share_root_ids(state: &AppState, user: &UserRow) -> Result<Vec<String>, ApiError> {
    let roots = shares::roots_of(&state.directory, &state.vaults, user).await?;
    Ok(roots
        .iter()
        .map(|root| root.grant.share_vault_id())
        .collect())
}

// What `listener` is sent for `event` (`None`: events were missed). Their own vaults' events
// pass; share roots are checked afresh on each event, so a share added while the stream is
// open starts delivering and an ended one stops at once.
async fn route(
    state: &AppState,
    listener: &UserRow,
    own: &HashSet<String>,
    event: Option<ServerEvent>,
) -> Vec<ServerEvent> {
    let Some(event) = event else {
        let mut vault_ids: Vec<String> = own.iter().cloned().collect();
        match share_root_ids(state, listener).await {
            Ok(roots) => vault_ids.extend(roots),
            Err(error) => tracing::error!(?error, "Couldn't read a listener's shares"),
        }
        return vault_ids
            .into_iter()
            .map(|vault_id| ServerEvent::Change {
                vault_id,
                paths: Vec::new(),
            })
            .collect();
    };
    let vault_id = event.vault_id();
    if own.contains(vault_id) {
        return vec![event];
    }
    if is_share_root(vault_id) {
        let directory = Arc::clone(&state.directory);
        let (asking, id) = (listener.clone(), vault_id.to_owned());
        let shared = blocking(move || Ok(directory.grant(&asking, &id)?)).await;
        return match shared {
            Ok(Some(grant)) if grant.active => vec![event],
            Ok(_) => Vec::new(),
            Err(error) => {
                tracing::error!(?error, "Couldn't read a listener's share");
                Vec::new()
            }
        };
    }
    share_root::translate(state, listener, &event).await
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
