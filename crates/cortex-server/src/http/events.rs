// `GET /api/v1/events`: Server-Sent Events for the user's vaults (docs/02 §1): `change`
// when notes change, backup warnings (`backup_failing`, `backup_ok`), and `presence` with
// who else is editing a page (docs/06 §8). Standing warnings and presence are sent first.
// Access is read afresh per event: a space joined or left, or a share root added or ended,
// mid-stream applies at once, and a revoked device gets nothing more.
// A listener that fell behind gets a `change` with no paths per vault, meaning "pull
// everything". The stream ends within 30 s of the device's revocation.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Extension, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};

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
    // Subscribed before the standing events are read, so none falls between them.
    let live = state.events.listen();
    let vault_ids = listened_ids(&state, &session).await?;
    let mut standing = state.events.warnings_for(&vault_ids);
    standing.extend(state.presence.standing(&vault_ids));
    let user = session.user.name.clone();
    let (routing, listener) = (state.clone(), session.clone());
    let live = live
        .then(move |event| {
            let (state, listener) = (routing.clone(), listener.clone());
            async move { route(&state, &listener, event).await }
        })
        .flat_map(stream::iter);
    let events = stream::iter(standing)
        .chain(live)
        .map(move |event| Ok(to_sse(&event.for_listener(&user))))
        .take_until(ended(&state, session.device_id));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

// The vaults `session`'s user may hear about now: their own vaults and spaces, then share roots.
async fn listened_ids(state: &AppState, session: &DeviceSession) -> Result<Vec<String>, ApiError> {
    let mut vault_ids: Vec<String> = vaults_of(state, session)
        .await?
        .into_iter()
        .map(|access| access.vault_id)
        .collect();
    let roots = shares::roots_of(&state.directory, &state.vaults, &session.user).await?;
    vault_ids.extend(roots.iter().map(|root| root.grant.share_vault_id()));
    Ok(vault_ids)
}

// What `listener` is sent for `event` (`None`: events were missed). A revoked device, or
// a removed user's, gets nothing even before `ended` notices.
async fn route(
    state: &AppState,
    listener: &DeviceSession,
    event: Option<ServerEvent>,
) -> Vec<ServerEvent> {
    let events = match event {
        Some(event) => heard(state, &listener.user, event).await,
        None => pull_everything(state, listener).await,
    };
    if events.is_empty() || device_is_live(state, &listener.device_id).await {
        events
    } else {
        Vec::new()
    }
}

// A pathless `change` for every vault `listener` may hear about now.
async fn pull_everything(state: &AppState, listener: &DeviceSession) -> Vec<ServerEvent> {
    match listened_ids(state, listener).await {
        Ok(vault_ids) => vault_ids
            .into_iter()
            .map(|vault_id| ServerEvent::Change {
                vault_id,
                paths: Vec::new(),
            })
            .collect(),
        Err(error) => {
            tracing::error!(?error, "Couldn't read a listener's vaults");
            Vec::new()
        }
    }
}

// `event` as `listener` may hear it now. Their personal vault's events pass; a space's pass
// while they're still a member, and a share root's while the share is active.
async fn heard(state: &AppState, listener: &UserRow, event: ServerEvent) -> Vec<ServerEvent> {
    let vault_id = event.vault_id();
    if listener.vault() == Some(vault_id) {
        return vec![event];
    }
    let directory = Arc::clone(&state.directory);
    let (asking, id) = (listener.clone(), vault_id.to_owned());
    if is_share_root(vault_id) {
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
    match blocking(move || Ok(directory.access(&asking, &id)?)).await {
        Ok(Some(_)) => vec![event],
        Ok(None) => share_root::translate(state, listener, &event).await,
        Err(error) => {
            tracing::error!(?error, "Couldn't read a listener's access");
            Vec::new()
        }
    }
}

// Whether `device_id` is unrevoked; `false` when that can't be read.
async fn device_is_live(state: &AppState, device_id: &str) -> bool {
    let directory = Arc::clone(&state.directory);
    let device_id = device_id.to_owned();
    match blocking(move || Ok(directory.device_is_live(&device_id)?)).await {
        Ok(live) => live,
        Err(error) => {
            tracing::error!(?error, "Can't check an event stream's device");
            false
        }
    }
}

// Resolves when the server stops or the device is found revoked, checked every
// `device_recheck` (a CLI revoke writes `server.db` from another process).
fn ended(state: &AppState, device_id: String) -> impl Future<Output = ()> + Send + use<> {
    let closed = state.events.closed();
    let state = state.clone();
    let every = state.device_recheck;
    // An unreadable device ends the stream rather than leaving it unchecked.
    until_dead(closed, every, move || {
        let (state, device_id) = (state.clone(), device_id.clone());
        async move { device_is_live(&state, &device_id).await }
    })
}

// Resolves when `closed` does, or `live` answers `false` to a check made `every` so often.
pub(crate) fn until_dead<F: Future<Output = bool> + Send>(
    closed: impl Future<Output = ()> + Send,
    every: Duration,
    mut live: impl FnMut() -> F + Send,
) -> impl Future<Output = ()> + Send {
    let mut checks = tokio::time::interval(every);
    let dead = async move {
        // The first tick is immediate, and access was just checked.
        checks.tick().await;
        loop {
            checks.tick().await;
            if !live().await {
                return;
            }
        }
    };
    async move {
        tokio::select! {
            () = closed => {}
            () = dead => {}
        }
    }
}

fn to_sse(event: &ServerEvent) -> Event {
    Event::default()
        .event(event.name())
        .json_data(event)
        .unwrap_or_else(|_| Event::default().event(event.name()))
}
