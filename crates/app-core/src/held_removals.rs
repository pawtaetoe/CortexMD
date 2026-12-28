// Pages sync leaves here until the user answers, as the server no longer has them (docs/02 §4,
// Asking Before Removing): what the window is asked, and the answer. Spaces and shared pages
// that a server which went back no longer lists wait the same way.

use serde::Serialize;
use vault_core::{Held, HeldAnswer, SyncError, VaultPath, VaultQueue, server_went_back};

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::server_copies::{same_copy, user_folder};
use crate::server_link::{ServerLink, SyncTarget};
use crate::sides::Side;
use crate::sync_runner::{QueuedVault, transport};

// What waits on one side; nothing does once all three counts are 0.
// - `name`: the space's or shared page's, when all of it is `gone` from the server.
// - `pages`, `files`: how many pages and other files the server no longer has.
// - `older`: how many pages the server has only in an older version.
// - `list`: every one of them, for the window to name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldRemovals {
    pub side: Side,
    pub name: Option<String>,
    pub pages: usize,
    pub files: usize,
    pub older: usize,
    pub gone: bool,
    pub list: Vec<HeldFile>,
}

// A file that waits, its path with its side's prefix; `older` when the server has an older
// version of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldFile {
    pub path: String,
    pub older: bool,
}

impl HeldRemovals {
    pub fn none(side: Side) -> Self {
        Self {
            side,
            name: None,
            pages: 0,
            files: 0,
            older: 0,
            gone: false,
            list: Vec::new(),
        }
    }

    pub fn of(side: Side, held: &[Held]) -> Self {
        let (older, removed): (Vec<&Held>, Vec<&Held>) =
            held.iter().partition(|held| held.is_older_there());
        let is_page = |held: &&&Held| is_page(&held.path);
        let pages = removed.iter().filter(is_page).count();
        let list = held.iter().map(|held| HeldFile {
            path: side.qualify(&held.path),
            older: held.is_older_there(),
        });
        Self {
            pages,
            files: removed.len() - pages,
            older: older.len(),
            list: list.collect(),
            ..Self::none(side)
        }
    }

    pub fn count(&self) -> usize {
        self.pages + self.files + self.older
    }

    // All of the root `name`, no longer on the server, with these files here.
    pub fn whole(side: Side, name: String, files: &[VaultPath]) -> Self {
        let pages = files.iter().filter(|path| path.is_note()).count();
        let list = files.iter().map(|path| HeldFile {
            path: side.qualify(path.as_str()),
            older: false,
        });
        Self {
            name: Some(name),
            pages,
            files: files.len() - pages,
            gone: true,
            list: list.collect(),
            ..Self::none(side)
        }
    }
}

fn is_page(path: &str) -> bool {
    VaultPath::parse(path).is_ok_and(|path| path.is_note())
}

// Whether the server went back since the user's own copy last synced, so roots it no longer
// lists may be lost there. Fails while that copy isn't open, as at launch: only it can tell.
pub async fn went_back(
    link: &ServerLink,
    personal: &VaultQueue,
    target: SyncTarget,
) -> Result<bool, SyncError> {
    let root = personal
        .run(|vault| vault.root().to_path_buf())
        .await
        .map_err(|_| SyncError::VaultClosed)?;
    let theirs = user_folder(link.data_dir(), &target.url, &target.user);
    if !same_copy(&root, &theirs) {
        return Err(SyncError::VaultClosed);
    }
    let runtime = tokio::runtime::Handle::current();
    let mut copy = QueuedVault::new(personal.clone(), runtime, root);
    tokio::task::spawn_blocking(move || server_went_back(&mut copy, &transport(&target)?))
        .await
        .unwrap_or(Err(SyncError::VaultClosed))
}

impl App {
    // The user's answer about the `count` files said to wait on `side`: `keep` puts them back on
    // the server, else they are removed here. Kept in the copy itself, so it stands while
    // offline. When others wait by now it changes nothing, as the window asks about those.
    pub async fn answer_removals(&self, side: Side, count: usize, keep: bool) -> CommandResult<()> {
        let answer = match keep {
            true => HeldAnswer::Keep,
            false => HeldAnswer::Remove,
        };
        if self.spaces.answer_gone(&side, count, answer).await? {
            // What was kept is in the user's own pages now.
            self.syncer.request();
            return Ok(());
        }
        let syncer = match &side {
            Side::Server => Some(self.syncer.clone()),
            side => self.spaces.syncer(side),
        };
        match syncer {
            Some(syncer) => syncer
                .answer_held(count, answer)
                .await
                .map_err(CommandError::internal),
            None => Ok(()),
        }
    }
}
