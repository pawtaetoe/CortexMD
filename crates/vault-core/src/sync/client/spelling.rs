// Paths the two sides spell apart only in case. The vault reads those as one name, so the
// file here takes the server's spelling instead of being written beside itself.

use std::collections::{HashMap, HashSet};

use super::{Applied, Remote, Round, ServerSides, SyncError, landed, local};
use crate::error::VaultError;
use crate::notes::actor::Actor;
use crate::notes::path::{VaultPath, fold};
use crate::store::hash::RevHash;
use crate::sync::client_state;
use crate::sync::effects::Base;
use crate::vault::Vault;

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
            let Some(other) = other.filter(|path| may_respell(path, stray, sides, files, bases))
            else {
                continue;
            };
            let (Ok(from), Ok(to)) = (VaultPath::parse(other), VaultPath::parse(stray)) else {
                continue;
            };
            let whole = self.folder_goes_along(other, sides, bases);
            let actor = self.actor.clone();
            let applied =
                self.on_vault(move |vault| take_spelling(vault, &from, &to, whole, &actor))?;
            match applied {
                Applied::Moved => {
                    let moved = (other.to_owned(), stray.to_owned());
                    self.report.moved_here.push(moved);
                    changed = true;
                }
                // A folder on the way may have been renamed.
                Applied::Changed => changed = true,
                Applied::NotHere => {}
            }
        }
        Ok(changed)
    }

    // Whether the server has no file at `path`. Paths this round treats apart are left to that.
    fn can_follow(&self, path: &str, sides: &ServerSides, bases: &HashMap<String, Base>) -> bool {
        !self.recheck.contains(path)
            && !self.held.contains(path)
            && sides.lacks(path, bases.contains_key(path))
    }

    // Whether the server has no sub-page of `path` in its folder as spelled here, so the folder
    // takes the page's new name with it. Else the server keeps that folder's name.
    fn folder_goes_along(
        &self,
        path: &str,
        sides: &ServerSides,
        bases: &HashMap<String, Base>,
    ) -> bool {
        let folder = format!("{}/", path.strip_suffix(".md").unwrap_or(path));
        bases
            .keys()
            .filter(|based| based.starts_with(&folder))
            .all(|based| sides.lacks(based, true))
    }
}

// Whether every folder `to` spells otherwise than `from` may take that name alone. Not one
// whose own page here has the folder's name and isn't on the server so: that page's move or
// push settles the folder's name there, and this side keeps it.
fn may_respell(
    from: &str,
    to: &str,
    sides: &ServerSides,
    files: &HashSet<String>,
    bases: &HashMap<String, Base>,
) -> bool {
    let (mut here, mut there) = (String::new(), String::new());
    let (mut ours, mut theirs) = (from.split('/').peekable(), to.split('/'));
    while let (Some(our), Some(their)) = (ours.next(), theirs.next()) {
        // The last part is the file's own name.
        if ours.peek().is_none() {
            break;
        }
        here.push_str(our);
        there.push_str(their);
        let page = format!("{here}.md");
        let kept =
            here != there && files.contains(&page) && sides.lacks(&page, bases.contains_key(&page));
        if kept {
            return false;
        }
        here.push('/');
        there.push('/');
    }
    true
}

// Gives the file at `from` the spelling `to`, one part of the path at a time, and moves the
// bases there:
// - Each folder on the way, alone and whole.
// - Then a page's own name, its views file along, and with `whole` its sub-page folder.
// Nothing is replaced: a name another entry holds is left, and the file stays at `from`.
// The bases follow in their own step: a crash between leaves the file at `to` and the base at
// `from`, which the next round takes from here.
pub(super) fn take_spelling(
    vault: &mut Vault,
    from: &VaultPath,
    to: &VaultPath,
    whole: bool,
    actor: &Actor,
) -> Result<Applied, SyncError> {
    let mut here = from.clone();
    match (local(vault, from)?, local(vault, to)?) {
        (None, Some(_)) => {}
        (Some((_, hash)), None) => {
            if !take_folder_spellings(vault, to, actor)? {
                return Ok(Applied::Changed);
            }
            here = vault.in_folders_here(from)?;
            if here != *to && !take_name(vault, &here, to, &hash, whole, actor)? {
                return Ok(Applied::Changed);
            }
        }
        _ => return Ok(Applied::NotHere),
    }
    let conn = vault.writer_mut()?.state_mut().conn_mut();
    if client_state::base(conn, to.as_str())?.is_none() {
        client_state::move_base(conn, here.as_str(), to.as_str())?;
    }
    match whole {
        true => client_state::respell_bases(conn, here.as_str(), to.as_str())?,
        false => client_state::respell_views_base(conn, here.as_str(), to.as_str())?,
    }
    Ok(Applied::Moved)
}

// Gives each folder on the way to `to` the spelling `to` has for it, with the bases of all in
// it. `false` when one can't take it: another entry holds that name, or the folder changed.
fn take_folder_spellings(
    vault: &mut Vault,
    to: &VaultPath,
    actor: &Actor,
) -> Result<bool, SyncError> {
    for (at, _) in to.as_str().match_indices('/') {
        let slug = &to.as_str()[..at];
        let old = match vault.respell_folder(slug, actor) {
            Ok(Some(old)) => old,
            Ok(None) => continue,
            Err(VaultError::PathInvalid { .. }) => return Ok(false),
            Err(error) => return landed::<()>(Err(error)),
        };
        let conn = vault.writer_mut()?.state_mut().conn_mut();
        client_state::respell_folder_bases(conn, &old, slug)?;
    }
    Ok(true)
}

// Gives the page at `here` its name in `to`, which differs only in case. `false` when it can't
// take it: its folders are still spelled apart, it isn't a note, or it changed meanwhile.
fn take_name(
    vault: &mut Vault,
    here: &VaultPath,
    to: &VaultPath,
    hash: &RevHash,
    whole: bool,
    actor: &Actor,
) -> Result<bool, SyncError> {
    if !here.is_note() || !to.is_note() {
        return Ok(false);
    }
    let renamed = match whole {
        true => vault.rename_case(here, to, hash, actor),
        false => vault.rename_case_alone(here, to, hash, actor),
    };
    match renamed {
        // Its folder is spelled apart too, or is a symlink.
        Err(VaultError::PathInvalid { .. }) => Ok(false),
        result => landed(result),
    }
}
