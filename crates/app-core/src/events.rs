// What the app tells its window: named events with JSON payloads, and the folders whose
// files the window may load.

use std::path::Path;

use serde::Serialize;

// The event the window hears with the Server side's sync status.
pub const SYNC_STATUS: &str = "sync-status";
// The event the window hears with the pages of one side that stay unsynced until changed.
pub const UNSAVED_PAGES: &str = "unsaved-pages";
// The event the window hears with what waits on one side for the user to keep or remove.
pub const HELD_REMOVALS: &str = "held-removals";
// The event the window hears with the note paths changed outside its own saves.
pub const VAULT_CHANGED: &str = "vault-changed";
// The events the window hears with the GitHub mirror's status, and when the mirror changed.
pub const GITHUB_STATUS: &str = "github-status";
pub const GITHUB_CHANGED: &str = "github-changed";
// The events the window hears when the spaces are listed anew, when one is removed, and
// when someone else starts or stops editing a space or shared page.
pub const SPACES_CHANGED: &str = "spaces-changed";
pub const SPACE_REMOVED: &str = "space-removed";
pub const PRESENCE: &str = "presence";
// The events the window hears when the pages shared with the user are listed anew, when
// one is no longer shared with them, and when the user's own shared pages change.
pub const SHARED_CHANGED: &str = "shared-changed";
pub const SHARED_REMOVED: &str = "shared-removed";
pub const SHARED_PAGES_CHANGED: &str = "shared-pages-changed";

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: serde_json::Value);

    // Lets the window load the embeds under `root`'s `.attachments` (docs/03 §4); a no-op
    // where the window reads files directly.
    fn allow_attachments(&self, _root: &Path) {}
}

// Sends `payload` as `event`; a payload that won't serialize is logged, not sent.
pub fn emit(sink: &dyn EventSink, event: &str, payload: impl Serialize) {
    match serde_json::to_value(payload) {
        Ok(value) => sink.emit(event, value),
        Err(error) => eprintln!("Couldn't send the {event} event: {error}"),
    }
}
