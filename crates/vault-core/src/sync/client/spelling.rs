// Paths the two sides spell apart only in case. The vault reads those as one name, so the
// file here takes the server's spelling instead of being written beside itself.

use std::collections::{HashMap, HashSet};

use super::{Applied, Remote, Round, ServerSides, SyncError, landed, local};
use crate::error::VaultError;
use crate::notes::actor::Actor;
use crate::notes::path::{VaultPath, fold};
use crate::sync::client_state;
use crate::sync::effects::Base;
use crate::vault::{Vault, slug_of};

impl Round<'_> {
    // Follows the server's spelling where no server move told of it: another app renamed the
    // file there, a full manifest lists no moves, or an edit there met a case rename here.
    // `files` and `bases` are as listed now; returns whether any path here changed.
    pub(super) fn follow_spellings(
        &mut self,
        sides: &ServerSides,
        files: &HashSet<String>,
        bases: &HashMap<String, Base>,
    ) -> Result<bool, SyncError> {
        let mut strays: Vec<&str> = sides
            .live()
            .filter(|path| !files.contains(*path) || !bases.contains_key(*path))
            // Still at its base there, so the rename was made here.
            .filter(|path| match (sides.get(path), bases.get(*path)) {
                (Some(Remote::Live { hash, .. }), Some(base)) => hash != base.hash,
                _ => true,
            })
            .collect();
        if strays.is_empty() {
            return Ok(false);
        }
        // A page comes before its sub-pages, as its folder is renamed with it.
        strays.sort_unstable();
        let mut here: HashMap<String, Vec<&str>> = HashMap::new();
        for path in files.iter().chain(bases.keys()) {
            here.entry(fold(path)).or_default().push(path);
        }
        let mut changed = false;
        for stray in strays {
            let spelled = here.get(&fold(stray)).into_iter().flatten();
            let other = spelled
                .copied()
                .find(|path| *path != stray && self.can_follow(path, sides, bases));
            let Some(other) = other else {
                continue;
            };
            let (Ok(from), Ok(to)) = (VaultPath::parse(other), VaultPath::parse(stray)) else {
                continue;
            };
            self.remove_gone_sub_pages(&from, sides)?;
            let actor = self.actor.clone();
            let applied = self.on_vault(move |vault| take_spelling(vault, &from, &to, &actor))?;
            if matches!(applied, Applied::Moved) {
                let moved = (other.to_owned(), stray.to_owned());
                self.report.moved_here.push(moved);
                changed = true;
            }
        }
        Ok(changed)
    }

    // Whether the server has neither `path` nor a sub-page of it, which would be renamed here
    // with it. Paths this round treats apart are left to that.
    fn can_follow(&self, path: &str, sides: &ServerSides, bases: &HashMap<String, Base>) -> bool {
        let folder = format!("{}/", path.strip_suffix(".md").unwrap_or(path));
        !self.recheck.contains(path)
            && !self.held.contains(path)
            && sides.lacks(path, bases.contains_key(path))
            && bases
                .keys()
                .filter(|based| based.starts_with(&folder))
                .all(|based| sides.lacks(based, true))
    }

    // Removes unedited sub-pages of `page` the server deleted, before their folder is renamed:
    // under its new name they would look like new pages.
    pub(super) fn remove_gone_sub_pages(
        &mut self,
        page: &VaultPath,
        sides: &ServerSides,
    ) -> Result<(), SyncError> {
        let slug = slug_of(page).to_owned();
        let unedited = self.on_vault(move |vault| {
            let mut unedited = Vec::new();
            if !vault.root().join(&slug).is_dir() {
                return Ok(unedited);
            }
            let folder = format!("{slug}/");
            for (path, base) in client_state::bases(vault.writer()?.state().conn())? {
                if !path.starts_with(&folder) {
                    continue;
                }
                let path = VaultPath::parse(&path)?;
                if local(vault, &path)?.is_some_and(|(_, hash)| hash == base.hash) {
                    unedited.push((path, base.hash));
                }
            }
            Ok(unedited)
        })?;
        for (path, hash) in unedited {
            if sides.lacks(path.as_str(), true) && !sides.has_in_any_case(&path) {
                self.remove(&path, hash)?;
            }
        }
        Ok(())
    }
}

// Gives the page at `from` the spelling `to`, its sub-page folder and views file along, and
// moves their bases there. The bases follow in their own step: a crash between leaves the file
// at `to` and the base at `from`, which the next round takes from here.
pub(super) fn take_spelling(
    vault: &mut Vault,
    from: &VaultPath,
    to: &VaultPath,
    actor: &Actor,
) -> Result<Applied, SyncError> {
    match (local(vault, from)?, local(vault, to)?) {
        (None, Some(_)) => {}
        (Some((_, hash)), None) if from.is_note() && to.is_note() => {
            let renamed = match vault.rename_case(from, to, &hash, actor) {
                // Its folder is spelled apart too, or is a symlink.
                Err(VaultError::PathInvalid { .. }) => false,
                result => landed(result)?,
            };
            if !renamed {
                return Ok(Applied::Changed);
            }
        }
        _ => return Ok(Applied::NotHere),
    }
    let conn = vault.writer_mut()?.state_mut().conn_mut();
    if client_state::base(conn, to.as_str())?.is_none() {
        client_state::move_base(conn, from.as_str(), to.as_str())?;
    }
    client_state::respell_bases(conn, from.as_str(), to.as_str())?;
    Ok(Applied::Moved)
}
