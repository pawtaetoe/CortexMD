// Pages sync would remove from this device but leaves until the user answers (docs/02 §4,
// Asking Before Removing), and how a round tells that the server went back: restored from a
// backup, or set up again.

use std::collections::{HashMap, HashSet};

use super::{
    Remote, RemoteError, Round, ServerSides, SyncError, SyncTransport, SyncVault, found,
    remove_synced,
};
use crate::error::ErrorCode;
use crate::notes::actor::Actor;
use crate::notes::path::{VaultPath, fold};
use crate::store::hash::RevHash;
use crate::sync::client_state::{self, Cursor, CursorRow};
use crate::sync::effects::Base;
use crate::sync::protocol::{Manifest, ManifestEntry, SYNC_VERSION, version_at_least};
use crate::vault::Vault;

// This many pages gone at once wait for an answer, whatever took them. After the server went
// back, one file does, as no one deleted it.
pub const MANY_PAGES: usize = 10;
// The versions a manifest asks after. The newest alone could be alike in a restored log, where
// two devices wrote the same text, as a daily page's; the request stays short.
const NEWEST_ASKED: usize = 16;

// A file left as it is here until the user answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub path: String,
    // The version here, as last synced.
    hash: RevHash,
    // The older version a server that went back has; None when it has no such file.
    server: Option<Base>,
}

impl Held {
    pub(super) fn new(path: &VaultPath, hash: RevHash, server: Option<Base>) -> Self {
        Self {
            path: path.as_str().to_owned(),
            hash,
            server,
        }
    }

    // Whether the server has an older version of it, rather than none.
    pub fn is_older_there(&self) -> bool {
        self.server.is_some()
    }
}

// What to do with files sync held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldAnswer {
    // The next round sends them to the server again.
    Keep,
    // They are removed here, and the next round takes the server's older versions.
    Remove,
}

impl Vault {
    // Carries out the user's answer about the files a round held. A file changed since stays,
    // and syncs as an edit. The answer is kept in the vault, so it holds over a restart.
    pub fn answer_held(
        &mut self,
        held: &[Held],
        answer: HeldAnswer,
        actor: &Actor,
    ) -> Result<(), SyncError> {
        if answer == HeldAnswer::Keep {
            let conn = self.writer_mut()?.state_mut().conn_mut();
            return Ok(client_state::rebase(
                conn,
                held.iter()
                    .map(|held| (&*held.path, &held.hash, held.server.as_ref())),
            )?);
        }
        for held in held.iter().filter(|held| !held.is_older_there()) {
            if let Ok(path) = VaultPath::parse(&held.path) {
                remove_synced(self, path, held.hash.clone(), actor)?;
            }
        }
        let conn = self.writer()?.state().conn();
        client_state::set_held(conn, &[])?;
        Ok(client_state::set_went_back(conn, false)?)
    }

    // The app has dealt with what else the server lacks since it went back (`server_went_back`).
    pub fn went_back_handled(&mut self) -> Result<(), SyncError> {
        let conn = self.writer()?.state().conn();
        Ok(client_state::set_went_back_unhandled(conn, false)?)
    }
}

// Whether the server went back since this copy last synced and `went_back_handled` hasn't been
// called since, so what it no longer lists may be lost there rather than taken away.
pub fn server_went_back(
    vault: &mut dyn SyncVault,
    transport: &dyn SyncTransport,
) -> Result<bool, SyncError> {
    latest(vault, transport)?;
    on_vault(vault, |vault| {
        let conn = vault.writer()?.state().conn();
        Ok(client_state::went_back_unhandled(conn)?)
    })
}

// What a round starts from.
pub(super) struct Latest {
    pub manifest: Manifest,
    pub cursor: Cursor,
    // The server went back, and what that takes from this device isn't settled yet.
    pub went_back: bool,
}

// The server's changes since the last round, or everything it has after RESYNC_REQUIRED or
// once it went back, which is noted in the vault before anything else changes there.
pub(super) fn latest(
    vault: &mut dyn SyncVault,
    transport: &dyn SyncTransport,
) -> Result<Latest, SyncError> {
    let synced = on_vault(vault, Synced::read)?;
    let since = synced.asks_from();
    let newest = synced.newest_bases();
    let mut manifest = match transport.manifest(since, synced.cursor.epoch.as_deref(), &newest) {
        Err(RemoteError::Refused {
            code: ErrorCode::ResyncRequired,
            ..
        }) => transport.manifest(0, None, &newest)?,
        result => result?,
    };
    if !version_at_least(SYNC_VERSION, &manifest.min_client_version) {
        return Err(SyncError::UpdateRequired {
            min_client_version: manifest.min_client_version,
        });
    }
    if !synced.is_ahead_of(&manifest, since) {
        return Ok(Latest {
            manifest,
            went_back: synced.went_back,
            cursor: synced.cursor,
        });
    }
    if !manifest.full {
        manifest = transport.manifest(0, None, &[])?;
    }
    let cursor = Cursor {
        since: 0,
        epoch: Some(manifest.epoch.clone()),
        row: None,
    };
    let (before, after) = (synced.cursor, cursor.clone());
    on_vault(vault, move |vault| {
        let conn = vault.writer_mut()?.state_mut().conn_mut();
        Ok(client_state::note_went_back(conn, &before, &after)?)
    })?;
    Ok(Latest {
        manifest,
        cursor,
        went_back: true,
    })
}

// How far this copy synced.
struct Synced {
    cursor: Cursor,
    bases: HashMap<String, Base>,
    // Targets of moves still queued, where the server may have another file.
    moving: HashSet<String>,
    went_back: bool,
}

impl Synced {
    fn read(vault: &mut Vault) -> Result<Self, SyncError> {
        let conn = vault.writer()?.state().conn();
        let moves = client_state::pending_moves(conn)?;
        Ok(Self {
            cursor: client_state::cursor(conn)?,
            bases: client_state::bases(conn)?,
            moving: moves.into_iter().map(|moved| moved.to).collect(),
            went_back: client_state::went_back(conn)?,
        })
    }

    // Where the next manifest starts. The cursor's own row, where it is known, is asked for
    // again, so a server that went back and has caught up since shows another in its place.
    fn asks_from(&self) -> i64 {
        let since = self.cursor.since;
        if self.cursor.epoch.is_none() {
            return 0;
        }
        // A copy last synced by an app from before `row` may still know it by a file.
        let known = self.cursor.row.is_some() || self.bases.values().any(|base| base.seq == since);
        // 0 would ask for everything.
        match since > 1 && known {
            true => since - 1,
            false => since,
        }
    }

    // The bases from the newest rows of the server's log known here:
    // - A log that never went back has them all, whatever changed on the same pages since.
    // - One that did lacks the newest first. A loss before them stays hidden only if the restored
    //   log got all of these again, each at its old place or as that row's next version.
    fn newest_bases(&self) -> Vec<Base> {
        // 0: not from the server's log.
        let logged = self.bases.values().filter(|base| base.seq > 0);
        let mut newest: Vec<&Base> = logged.collect();
        newest.sort_unstable_by_key(|base| std::cmp::Reverse(base.seq));
        newest.into_iter().take(NEWEST_ASKED).cloned().collect()
    }

    // Whether the server's log has another row at the cursor than `row`, which came from there,
    // or none though nothing newer replaced it. Not told from a full manifest, which may leave
    // the row out and shows a guest's pages as they are to them now.
    fn lost_row(&self, row: &CursorRow, manifest: &Manifest, since: i64) -> bool {
        let at = self.cursor.since;
        if manifest.full || since >= at {
            return false;
        }
        match manifest.entries.iter().find(|entry| entry.seq == at) {
            Some(entry) => entry.path != row.path || entry.hash != row.hash,
            None => manifest.entries.iter().all(|entry| entry.path != row.path),
        }
    }

    // Whether the server's log has another row where one of `bases` came from. Not told from a
    // full manifest, as a guest's hashes change with what they may see.
    fn lost_base<'a>(
        mut bases: impl Iterator<Item = (&'a String, &'a Base)>,
        manifest: &Manifest,
    ) -> bool {
        if manifest.full {
            return false;
        }
        let entries = manifest.entries.iter();
        let rows: HashMap<i64, &ManifestEntry> = entries.map(|entry| (entry.seq, entry)).collect();
        bases.any(|(path, base)| {
            rows.get(&base.seq).is_some_and(|row| {
                fold(&row.path) != fold(path) || row.hash.as_deref() != Some(base.hash.as_str())
            })
        })
    }

    // Whether this copy synced something the server's log no longer has:
    // - The server says so of its `newest_bases`. The rest is for servers up to 0.5.1, which
    //   don't, and shared pages.
    // - Another epoch, or a cursor or file past its end.
    // - The cursor's own row (`lost_row`), or a file's (`lost_base`).
    // - A file whose row the manifest should list, or a newer one of it, but doesn't.
    fn is_ahead_of(&self, manifest: &Manifest, since: i64) -> bool {
        if manifest.base_lost {
            return true;
        }
        let known = self.cursor.epoch.as_ref();
        if known.is_some_and(|epoch| *epoch != manifest.epoch) || self.cursor.since > manifest.seq {
            return true;
        }
        let row = self.cursor.row.as_ref();
        if row.is_some_and(|row| self.lost_row(row, manifest, since)) {
            return true;
        }
        let mut newest: HashMap<String, i64> = HashMap::new();
        for entry in &manifest.entries {
            let seq = newest.entry(fold(&entry.path)).or_default();
            *seq = entry.seq.max(*seq);
        }
        // 0: not from the server's log.
        let logged = |(path, base): &(&String, &Base)| base.seq > 0 && !self.moving.contains(*path);
        if Self::lost_base(self.bases.iter().filter(logged), manifest) {
            return true;
        }
        self.bases
            .iter()
            .filter(logged)
            .any(|(path, base)| match newest.get(&fold(path)) {
                Some(seq) => *seq < base.seq,
                // A full manifest leaves out deletions past retention.
                None => base.seq > manifest.seq || (!manifest.full && base.seq > since),
            })
    }
}

impl Round<'_> {
    // Whether to ask before removing anything this round. `files` and `bases` as listed now.
    pub(super) fn must_ask(
        &mut self,
        sides: &ServerSides,
        files: &HashSet<String>,
        bases: &HashMap<String, Base>,
    ) -> Result<bool, SyncError> {
        if self.report.went_back {
            return Ok(true);
        }
        let gone = |path: &str| {
            matches!(sides.get(path), Some(Remote::Gone { .. })) || sides.gone_as_spelled(path)
        };
        let due: Vec<(VaultPath, RevHash)> = bases
            .iter()
            .filter(|(path, _)| files.contains(*path) && gone(path))
            .filter_map(|(path, base)| Some((VaultPath::parse(path).ok()?, base.hash.clone())))
            .filter(|(path, _)| path.is_note())
            .collect();
        if due.len() < MANY_PAGES {
            return Ok(false);
        }
        // Edited pages aren't removed, as the edit wins.
        self.on_vault(move |vault| {
            let mut unedited = 0;
            for (path, base) in due {
                if found(vault, &path)?.is_some_and(|(_, hash)| hash == base) {
                    unedited += 1;
                }
            }
            Ok(unedited >= MANY_PAGES)
        })
    }
}

// Runs `work` as one step on the device's vault and hands back its result.
pub(super) fn on_vault<T: Send + 'static>(
    vault: &mut dyn SyncVault,
    work: impl FnOnce(&mut Vault) -> Result<T, SyncError> + Send + 'static,
) -> Result<T, SyncError> {
    let (send, result) = std::sync::mpsc::sync_channel(1);
    vault.step(Box::new(move |vault| {
        let _ = send.send(work(vault));
    }))?;
    result.recv().map_err(|_| SyncError::VaultClosed)?
}
