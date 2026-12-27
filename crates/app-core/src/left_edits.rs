// Unsynced edits in spaces and shared pages, which stop showing once someone else signs in or
// the server changes, as this device keeps one copy of each. The user is asked first: the
// change waits here for the answer.

use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use vault_core::{VaultError, unsent_files};

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::lock;
use crate::server_commands::{ServerInfo, WRONG_PASSWORD, info, open_server_side, sign_in_failed};
use crate::server_copies::root_folder;
use crate::server_link::Paired;
use crate::space_record::SpaceRecord;
use crate::space_sync::synced_paths;

// What the question names.
// - `user`, `url`: whose edits they are, and the server they are for.
// - `places`: the spaces and shared pages holding them, by name.
// - `pages`: how many pages, 0 when that couldn't be read.
// - `next_url`, `next_user`: what comes instead; no user when only the address changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftEdits {
    pub user: String,
    pub url: String,
    pub places: Vec<String>,
    pub pages: usize,
    pub next_url: String,
    pub next_user: Option<String>,
}

impl LeftEdits {
    // The unsynced edits in the copies `record` lists, left for `next_user` at `next_url`; None
    // without any. Pages the server may have lost count too, as these may be the only copies, and
    // so does a copy that can't be read, as it may hold some. Blocking.
    pub(crate) fn find(
        record: &SpaceRecord,
        data_dir: &Path,
        next_url: &str,
        next_user: Option<&str>,
    ) -> Option<Self> {
        let mut places = Vec::new();
        let mut pages = 0;
        for place in record.places() {
            let folder = root_folder(data_dir, &place.folder);
            if !folder.exists() {
                continue;
            }
            let files = match record.gone.contains(&place.vault_id) {
                true => synced_paths(&folder).map_err(VaultError::from),
                false => unsent_files(&folder),
            };
            match files {
                Ok(files) if files.is_empty() => continue,
                Ok(files) => {
                    let notes = files.iter().filter(|path| path.is_note()).count();
                    // A changed view or attachment alone still belongs to a page.
                    pages += notes.max(1);
                }
                Err(error) => eprintln!("Couldn't check {} for edits: {error}", place.side),
            }
            places.push(place.name);
        }
        (!places.is_empty()).then(|| Self {
            user: record.user.clone(),
            url: record.url.clone(),
            places,
            pages,
            next_url: next_url.to_owned(),
            next_user: next_user.map(str::to_owned),
        })
    }
}

// What waits for the answer. Not `Debug`, as a sign-in holds its token.
pub(crate) enum Change {
    Address { enabled: bool, url: String },
    SignIn { url: String, paired: Paired },
}

// - `waiting`: the change last asked about.
// - `agreed`: the address the user agreed to switch to, so signing in there asks no more.
#[derive(Default)]
pub(crate) struct Leaving {
    waiting: Mutex<Option<Change>>,
    agreed: Mutex<Option<String>>,
}

impl App {
    // Makes `change`, or keeps it waiting when it leaves unsynced edits behind; the answer to
    // `leave_edits` then makes or drops it.
    pub(crate) async fn change_or_ask(&self, change: Change) -> CommandResult<ServerInfo> {
        let left = match &change {
            Change::Address { url, .. } => self.spaces.left_edits(url, None).await,
            Change::SignIn { url, .. } if lock(&self.leaving.agreed).as_ref() == Some(url) => None,
            Change::SignIn { url, paired } => self.spaces.left_edits(url, Some(&paired.user)).await,
        };
        if left.is_none() {
            return self.make_change(change).await;
        }
        *lock(&self.leaving.waiting) = Some(change);
        let mut asking = info(self).await;
        asking.left_edits = left;
        Ok(asking)
    }

    // The answer to the question: `go_on` makes the waiting change, else nothing changes here
    // and a waiting sign-in is taken back from its server.
    pub async fn leave_edits(&self, go_on: bool) -> CommandResult<ServerInfo> {
        let waiting = lock(&self.leaving.waiting).take();
        match waiting {
            Some(change) if go_on => {
                if let Change::Address { url, .. } = &change {
                    *lock(&self.leaving.agreed) = Some(url.clone());
                }
                self.make_change(change).await
            }
            Some(Change::SignIn { url, paired }) => {
                self.server.drop_sign_in(&url, paired).await;
                Ok(info(self).await)
            }
            Some(Change::Address { .. }) | None => Ok(info(self).await),
        }
    }

    async fn make_change(&self, change: Change) -> CommandResult<ServerInfo> {
        let settings = match change {
            Change::Address { enabled, url } => self
                .server
                .set(enabled, Some(url))
                .await
                .map_err(CommandError::internal)?,
            Change::SignIn { url, paired } => {
                let kept = self.server.keep_sign_in(&url, paired).await;
                let settings = kept.map_err(|error| sign_in_failed(error, WRONG_PASSWORD))?;
                *lock(&self.leaving.agreed) = None;
                settings
            }
        };
        open_server_side(self, &settings).await?;
        Ok(info(self).await)
    }
}
