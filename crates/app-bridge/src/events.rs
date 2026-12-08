// app-core's events on their way to Dart. Those sent before Dart listens wait, up to a
// bound, so none from the launch is lost.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use app_core::EventSink;

use crate::api::app::AppEvent;
use crate::frb_generated::StreamSink;

// Launch sends a handful; past this the oldest go, as later ones supersede them.
const MAX_WAITING: usize = 256;

#[derive(Default)]
pub(crate) struct DartEvents(Mutex<Listener>);

#[derive(Default)]
struct Listener {
    sink: Option<Arc<StreamSink<AppEvent>>>,
    waiting: VecDeque<AppEvent>,
}

impl DartEvents {
    fn lock(&self) -> MutexGuard<'_, Listener> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Sends what waited, then every event from now on, to `sink`. The waiting ones go under
    // the lock, so none overtakes them; a send only posts to Dart's port.
    pub(crate) fn listen(&self, sink: StreamSink<AppEvent>) {
        let mut listener = self.lock();
        for event in std::mem::take(&mut listener.waiting) {
            send(&sink, event);
        }
        listener.sink = Some(Arc::new(sink));
    }
}

fn send(sink: &StreamSink<AppEvent>, event: AppEvent) {
    let name = event.name.clone();
    if let Err(error) = sink.add(event) {
        eprintln!("Couldn't send the {name} event to the window: {error:?}");
    }
}

impl EventSink for DartEvents {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let event = AppEvent {
            name: event.to_owned(),
            payload: payload.to_string(),
        };
        let mut listener = self.lock();
        let Some(sink) = listener.sink.clone() else {
            if listener.waiting.len() == MAX_WAITING {
                listener.waiting.pop_front();
            }
            listener.waiting.push_back(event);
            return;
        };
        drop(listener);
        send(&sink, event);
    }
}
