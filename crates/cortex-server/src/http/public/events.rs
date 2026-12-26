// `/s/<link>/api/events`: the link's live updates.

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::StreamExt;

use super::{Asking, Linked, Use, for_anyone, linked, session_cookie};
use crate::domain::directory::Directory;
use crate::domain::events::ServerEvent;
use crate::http::events::until_dead;
use crate::http::{AppState, blocking};

// `GET api/events`: `change { paths }` for the subtree, `{}` meaning reload everything.
// Ends when the link stops working or its session ends, checked every `device_recheck`.
pub async fn events(State(state): State<AppState>, asking: Asking) -> Response {
    let linked = match linked(&state, &asking, Use::Quiet).await {
        Ok(linked) => Arc::new(linked),
        Err(answer) => return answer,
    };
    let session = session_cookie(&asking.headers, &linked.link().link_id).map(str::to_owned);
    let live = state.events.listen();
    let (routing, seeing) = (state.clone(), Arc::clone(&linked));
    let changes = live
        .then(move |event| {
            let (state, linked) = (routing.clone(), Arc::clone(&seeing));
            async move { visible(&state, &linked, event).await }
        })
        .filter_map(|paths| async move { paths })
        .map(|paths| {
            let data = match paths {
                Some(paths) => serde_json::json!({ "paths": paths }),
                None => serde_json::json!({}),
            };
            Ok::<_, Infallible>(
                Event::default()
                    .event("change")
                    .json_data(data)
                    .unwrap_or_else(|_| Event::default().event("change")),
            )
        })
        .take_until(ended(&state, linked.link().link_id.clone(), session));
    Sse::new(changes)
        .keep_alive(KeepAlive::default())
        .into_response()
}

// What a link holder is sent for `event` (`None`: events were missed): `Some(None)` to
// reload everything, the visible changed paths, or nothing.
async fn visible(
    state: &AppState,
    linked: &Linked,
    event: Option<ServerEvent>,
) -> Option<Option<Vec<String>>> {
    let Some(event) = event else {
        return Some(None);
    };
    let ServerEvent::Change { vault_id, paths } = event else {
        return None;
    };
    if vault_id != linked.link().vault_id {
        return None;
    }
    let everything = paths.is_empty();
    let seen = linked
        .run(state, move |_, view| {
            Ok(paths
                .iter()
                .filter_map(|path| view.guest_path(path))
                .collect::<Vec<_>>())
        })
        .await
        .ok()?;
    match (everything, seen.is_empty()) {
        (true, _) => Some(None),
        (false, false) => Some(Some(seen)),
        (false, true) => None,
    }
}

// Resolves when the server stops, or the link or its session no longer works.
fn ended(
    state: &AppState,
    link_id: String,
    session: Option<String>,
) -> impl Future<Output = ()> + Send + use<> {
    let closed = state.events.closed();
    let directory = Arc::clone(&state.directory);
    until_dead(closed, state.device_recheck, move || {
        link_is_live(Arc::clone(&directory), link_id.clone(), session.clone())
    })
}

// Whether the link still opens for `session`; `false` when that can't be read.
async fn link_is_live(directory: Arc<Directory>, link_id: String, session: Option<String>) -> bool {
    let live = blocking(move || {
        let Some(link) = directory.live_link(&link_id)? else {
            return Ok(false);
        };
        if !for_anyone(&link) {
            return Ok(false);
        }
        match (link.password_hash, session) {
            (None, _) => Ok(true),
            (Some(_), Some(session)) => Ok(directory.link_session_live(&link_id, &session)?),
            (Some(_), None) => Ok(false),
        }
    })
    .await;
    live.unwrap_or_else(|error| {
        tracing::error!(?error, "Can't check a link's event stream");
        false
    })
}
