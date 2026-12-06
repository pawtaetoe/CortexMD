// Renames pages and folders other apps gave names that break the portable rules
// (docs/03 §2, Portable Filenames), so every device can hold them.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use crate::atomic_fs::rename_new;
use crate::error::VaultError;
use crate::path::{VaultPath, fold, is_portable_segment, portable_stem};
use crate::vault::numbered_paths;

const NOTE_EXTENSION: &str = "md";
// Prefix of the stop-over name when only Unicode normalization changes.
const STOPOVER_PREFIX: &str = "renaming-";

// A page, or a folder without its own page, renamed to a portable name; paths from the
// vault root, a page's with `.md`. `links_updated` once every link to it was pointed at
// the new name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Renamed {
    pub from: String,
    pub to: String,
    pub links_updated: bool,
}

// A rename as slugs. `exact` when the old name differs from a kept sibling's only in case:
// a link spelled any other way means the kept page.
#[derive(Debug)]
pub(crate) struct SlugRename {
    pub from: String,
    pub to: String,
    pub exact: bool,
}

// What one pass did.
// - `renamed`, `slugs`: each rename, alike indexed, in the order made, so later ones see
//   earlier.
// - `skipped`: what kept its name, by path, and why.
#[derive(Debug, Default)]
pub(crate) struct Pass {
    pub renamed: Vec<Renamed>,
    pub slugs: Vec<SlugRename>,
    pub skipped: Vec<(String, VaultError)>,
}

// A page and its same-named sub-page folder; either may be missing.
#[derive(Default)]
struct Pair {
    note: Option<OsString>,
    folder: Option<OsString>,
}

// Renames every page and folder under `root` whose name isn't portable, or that takes an
// earlier one's name in another case. Folders go top-down, so a sub-page folder moves with
// its page and what is inside it is checked under its new name.
pub(crate) fn rename_non_portable(root: &Path) -> Pass {
    let mut pass = Pass::default();
    let mut pending = vec![String::new()];
    while let Some(slug) = pending.pop() {
        match rename_in(&root.join(&slug), &slug, &mut pass) {
            Ok(folders) => pending.extend(folders.iter().map(|name| joined(&slug, name))),
            Err(error) => pass.skipped.push((slug, error.into())),
        }
    }
    pass
}

// Renames what needs it directly inside `dir`, at `slug` ("" for the root); returns the
// portable folders to look in next.
fn rename_in(dir: &Path, slug: &str, pass: &mut Pass) -> io::Result<Vec<String>> {
    let mut names = HashSet::new();
    let mut pairs: BTreeMap<OsString, Pair> = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        names.insert(fold(&name.to_string_lossy()));
        let kind = entry.file_type()?;
        if is_hidden(&name) || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            let pair = pairs.entry(name.clone()).or_default();
            pair.folder = Some(name);
        } else if let Some(stem) = note_stem(&name).map(OsStr::to_owned) {
            pairs.entry(stem).or_default().note = Some(name);
        }
    }

    // Portable names stay, the first of any that differ only in case.
    let mut kept = HashSet::new();
    let mut folders = Vec::new();
    let mut unfit = Vec::new();
    for (stem, pair) in pairs {
        match stem.to_str() {
            Some(stem) if fits(slug, stem, pair.folder.is_some()) && kept.insert(fold(stem)) => {
                if pair.folder.is_some() {
                    folders.push(stem.to_owned());
                }
            }
            // A folder holding no page is no part of the vault, so it is left alone.
            _ if pair.note.is_some() || holds_notes(&dir.join(&stem)) => unfit.push((stem, pair)),
            _ => {}
        }
    }

    for (stem, pair) in unfit {
        let old = stem.to_string_lossy();
        let shown = joined(slug, &pair.note.as_ref().unwrap_or(&stem).to_string_lossy());
        let own: HashSet<String> = [&pair.note, &pair.folder]
            .into_iter()
            .flatten()
            .map(|name| fold(&name.to_string_lossy()))
            .collect();
        let free = |candidate: &str| {
            let taken = |name: String| {
                kept.contains(&name) || (names.contains(&name) && !own.contains(&name))
            };
            !taken(fold(candidate)) && !taken(fold(&format!("{candidate}.{NOTE_EXTENSION}")))
        };
        let new = numbered_paths(slug, portable_stem(&old))
            .filter_map(|path| path.ok())
            .map(|path| note_stem_of(&path))
            .find(|candidate| {
                (pair.folder.is_none() || is_portable_segment(candidate)) && free(candidate)
            });
        let Some(new) = new else {
            let reason = "every portable name for it is taken or makes the path too long";
            let path = shown.clone();
            pass.skipped
                .push((shown, VaultError::PathInvalid { path, reason }));
            continue;
        };
        if let Err(error) = rename_pair(dir, &pair, &new) {
            pass.skipped.push((shown, error.into()));
            continue;
        }
        let exact = kept.contains(&fold(&old));
        kept.insert(fold(&new));
        if pair.folder.is_some() {
            folders.push(new.clone());
        }
        let to = match pair.note {
            Some(_) => format!("{}.{NOTE_EXTENSION}", joined(slug, &new)),
            None => joined(slug, &new),
        };
        pass.renamed.push(Renamed {
            from: shown,
            to,
            links_updated: false,
        });
        pass.slugs.push(SlugRename {
            from: joined(slug, &old),
            to: joined(slug, &new),
            exact,
        });
    }
    Ok(folders)
}

// Renames the page, then its folder; if the folder can't move, the page goes back, so the
// two never part.
fn rename_pair(dir: &Path, pair: &Pair, new: &str) -> io::Result<()> {
    let note = dir.join(format!("{new}.{NOTE_EXTENSION}"));
    if let Some(old) = &pair.note {
        move_entry(&dir.join(old), &note)?;
    }
    let Some(folder) = &pair.folder else {
        return Ok(());
    };
    move_entry(&dir.join(folder), &dir.join(new)).inspect_err(|_| {
        if let Some(old) = &pair.note {
            // Failing too leaves both files in place under some name; nothing is lost.
            let _ = move_entry(&note, &dir.join(old));
        }
    })
}

// A name differing only in normalization is the same name on APFS, so it moves by way of a
// free stop-over name, a visible one so a crash in between leaves nothing hidden.
fn move_entry(from: &Path, to: &Path) -> io::Result<()> {
    if fold(&from.to_string_lossy()) != fold(&to.to_string_lossy()) {
        return rename_new(from, to);
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let stopover = to.with_file_name(format!("{STOPOVER_PREFIX}{name}"));
    rename_new(from, &stopover)?;
    rename_new(&stopover, to).inspect_err(|_| {
        let _ = rename_new(&stopover, from);
    })
}

// Whether `stem` names a portable page at `slug`, and a portable folder if it has one.
fn fits(slug: &str, stem: &str, folder: bool) -> bool {
    let note = format!("{}.{NOTE_EXTENSION}", joined(slug, stem));
    let parsed = VaultPath::parse(&note).is_ok_and(|path| path.as_str() == note);
    parsed && (!folder || is_portable_segment(stem))
}

// Whether a page sits in `dir` or below it, outside hidden folders.
fn holds_notes(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        match entry.file_type() {
            Ok(kind) if is_hidden(&name) || kind.is_symlink() => false,
            Ok(kind) if kind.is_dir() => holds_notes(&entry.path()),
            Ok(_) => note_stem(&name).is_some(),
            Err(_) => false,
        }
    })
}

fn is_hidden(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

// The name without `.md`, for a page's file.
fn note_stem(name: &OsStr) -> Option<&OsStr> {
    let path = Path::new(name);
    (path.extension() == Some(OsStr::new(NOTE_EXTENSION)))
        .then(|| path.file_stem())
        .flatten()
}

fn note_stem_of(path: &VaultPath) -> String {
    let name = path.segments().last().unwrap_or_default();
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

fn joined(slug: &str, name: &str) -> String {
    match slug {
        "" => name.to_owned(),
        slug => format!("{slug}/{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopover_rename_lands_on_the_new_name() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (
            dir.path().join("cafe\u{301}.md"),
            dir.path().join("caf\u{e9}.md"),
        );
        fs::write(&from, "Text\n").unwrap();
        move_entry(&from, &to).unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(names.len(), 1);
        assert_eq!(fs::read_to_string(&to).unwrap(), "Text\n");
    }
}
