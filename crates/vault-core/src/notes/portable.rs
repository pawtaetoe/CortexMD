// Renames pages and folders other apps gave names that break the portable rules
// (docs/03 §2, Portable Filenames), so every device can hold them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use crate::error::{Result, VaultError};
use crate::notes::path::{MAX_PATH_CHARS, VaultPath, fold, is_portable_segment, portable_stem};
use crate::store::journal::{Move, OsName};
use crate::vault::MAX_SLUG_SUFFIX;

const NOTE_EXTENSION: &str = "md";

// A page, or a folder without its own page, renamed to a portable name; paths from the
// vault root, a page's with `.md`, an old name that isn't UTF-8 escaped (`caf\xE9.md`).
// `links_updated` once every link to it was pointed at the new name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Renamed {
    pub from: String,
    pub to: String,
    pub links_updated: bool,
}

// What startup renames tell the window: the pages `renamed`, and those left as they were
// as the folders above leave no room for a name (`too_long`, paths from the root) or for
// another reason (`kept`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Renames {
    pub renamed: Vec<Renamed>,
    pub too_long: Vec<String>,
    pub kept: Vec<Kept>,
}

// A page, or a folder without its own page, that kept a name breaking the portable rules;
// `path` from the root, a name that isn't UTF-8 escaped, as in `Renamed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub path: String,
    pub reason: KeptReason,
}

// Why a page kept its name, for the window to word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeptReason {
    // Another app held it through the retries.
    InUse,
    // Read-only, or its folder can't be changed.
    NoPermission,
    // Every portable name for it is taken.
    NoFreeName,
    // Anything else, as a move refused midway and moved back.
    Failed,
    // A file ending in `.MD` or another case of `.md`, so not a note: renaming it to end in
    // `.md` opens it. Found by the opening scan, not renamed.
    MiscasedExtension,
}

impl KeptReason {
    fn of(error: &VaultError) -> Self {
        match error {
            VaultError::FileInUse(_) => Self::InUse,
            VaultError::ReadOnlyFile(_) => Self::NoPermission,
            VaultError::Io(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
                ) =>
            {
                Self::NoPermission
            }
            VaultError::PathInvalid { .. } => Self::NoFreeName,
            _ => Self::Failed,
        }
    }
}

// A rename as slugs. `exact` when the old name differs from a kept sibling's only in case:
// a link spelled any other way means the kept page.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SlugRename {
    pub from: String,
    pub to: String,
    pub exact: bool,
}

// What one pass did.
// - `renamed`, `slugs`: each rename, alike indexed, in the order made, so later ones see
//   earlier; no slug for a name that isn't UTF-8, as no link can spell it.
// - `skipped`: what kept its name, by path, and why.
// - `too_long`: pages left out as the folders above leave no room to rename them or the
//   folder holding them.
// - `kept`: the rest of the pages in `skipped`, not folders that couldn't be read.
// - `respelled`: whether a folder took its page's capitals. Not in `renamed`, as no page's name
//   changed and links ignore case.
#[derive(Debug, Default)]
pub(crate) struct Pass {
    pub renamed: Vec<Renamed>,
    pub slugs: Vec<Option<SlugRename>>,
    pub skipped: Vec<(String, VaultError)>,
    pub too_long: Vec<String>,
    pub kept: Vec<Kept>,
    pub respelled: bool,
}

impl Pass {
    // Records the page at `path` as kept for `error`.
    fn keep(&mut self, path: String, error: VaultError) {
        self.kept.push(Kept {
            path: path.clone(),
            reason: KeptReason::of(&error),
        });
        self.skipped.push((path, error));
    }
}

// A page and its same-named sub-page folder; either may be missing.
#[derive(Default)]
struct Pair {
    note: Option<OsString>,
    folder: Option<OsString>,
}

// Moves a page and its sub-page folder in one go, with the rename as slugs for its links.
pub(crate) type Rename<'a> = dyn FnMut(&[Move], Option<&SlugRename>) -> Result<()> + 'a;

// Renames every page and folder under `root` whose name isn't portable, or that takes an
// earlier one's name in another case, through `rename`. A folder spelled otherwise than its
// own page only takes the page's spelling. Folders go top-down, so a sub-page
// folder moves with its page and what is inside it is checked under its new name.
pub(crate) fn rename_non_portable(root: &Path, rename: &mut Rename) -> Pass {
    let mut pass = Pass::default();
    let mut pending = vec![String::new()];
    while let Some(slug) = pending.pop() {
        match rename_in(&root.join(&slug), &slug, &mut pass, rename) {
            Ok(folders) => pending.extend(folders.iter().map(|name| joined(&slug, name))),
            Err(error) => pass.skipped.push((slug, error.into())),
        }
    }
    pass
}

// Renames what needs it directly inside `dir`, at `slug` ("" for the root); returns the
// portable folders to look in next.
fn rename_in(
    dir: &Path,
    slug: &str,
    pass: &mut Pass,
    rename: &mut Rename,
) -> io::Result<Vec<String>> {
    // Names on disk by their folded form; names that aren't UTF-8 may share one.
    let mut names: HashMap<String, Vec<OsString>> = HashMap::new();
    let mut pairs: BTreeMap<OsString, Pair> = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let folded = fold(&name.to_string_lossy());
        names.entry(folded).or_default().push(name.clone());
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

    let mut folders = Vec::new();
    for (folder, page) in folders_apart(slug, &pairs) {
        // A folder holding no page is left alone, as below.
        if notes_below(&dir.join(&folder)).is_empty() {
            continue;
        }
        let from = joined(slug, &folder);
        pairs.remove(OsStr::new(&folder));
        // Refused, both keep their names: `-2` would part the sub-pages from their page.
        match rename(&[Move::new(&from, &joined(slug, &page))], None) {
            Ok(()) => {
                pass.respelled = true;
                folders.push(page);
            }
            Err(error) => {
                pass.skipped.push((from, error));
                folders.push(folder);
            }
        }
    }

    // Portable names stay, the first of any that differ only in case.
    let mut kept = HashSet::new();
    let mut unfit = Vec::new();
    for (stem, pair) in pairs {
        if let Some(name) = stem.to_str()
            && fits(slug, name, pair.folder.is_some())
            && kept.insert(fold(name))
        {
            if pair.folder.is_some() {
                folders.push(name.to_owned());
            }
            continue;
        }
        let below = match pair.folder {
            Some(_) => notes_below(&dir.join(&stem)),
            None => Vec::new(),
        };
        // A folder holding no page is no part of the vault, so it is left alone.
        if pair.note.is_some() || !below.is_empty() {
            unfit.push((stem, pair, below));
        }
    }

    // Characters left for the name with `.md` or a slash after it.
    let taken = match slug {
        "" => 0,
        slug => slug.chars().count() + 1,
    };
    let room = |after: usize| {
        MAX_PATH_CHARS
            .checked_sub(taken + after)
            .filter(|&room| room > 0)
    };
    for (stem, pair, mut below) in unfit {
        let old = stem.to_string_lossy();
        let shown = joined(slug, &escaped(pair.note.as_ref().unwrap_or(&stem)));
        let own: HashSet<&OsString> = [&pair.note, &pair.folder].into_iter().flatten().collect();
        let free = |candidate: &str| {
            let taken = |name: String| {
                let other = |names: &Vec<OsString>| names.iter().any(|name| !own.contains(name));
                kept.contains(&name) || names.get(&name).is_some_and(other)
            };
            !taken(fold(candidate)) && !taken(fold(&format!("{candidate}.{NOTE_EXTENSION}")))
        };
        let invalid = |reason| VaultError::PathInvalid {
            path: shown.clone(),
            reason,
        };
        // Room for the longest page below as it is, else for the page alone, whose sub-pages
        // are then cut or left out in turn.
        let longest = below.iter().map(|path| path.chars().count() + 1).max();
        let room = longest.and_then(room).or_else(|| {
            pair.note
                .as_ref()
                .and_then(|_| room(NOTE_EXTENSION.len() + 1))
        });
        let Some(room) = room else {
            let folder = joined(slug, &escaped(&stem));
            below.sort();
            pass.too_long
                .extend(pair.note.as_ref().map(|_| shown.clone()));
            pass.too_long
                .extend(below.iter().map(|path| format!("{folder}/{path}")));
            let error = invalid("the folders above it leave no room for its name");
            pass.skipped.push((shown, error));
            continue;
        };
        // Each number gets the name cut to leave room for it.
        let new = (1..=MAX_SLUG_SUFFIX)
            .map(|n| match n {
                1 => String::new(),
                n => format!("-{n}"),
            })
            .filter_map(|suffix| {
                let chars = room.checked_sub(suffix.len()).filter(|&chars| chars > 0)?;
                Some(portable_stem(&old, chars) + &suffix)
            })
            .find(|candidate| fits(slug, candidate, pair.folder.is_some()) && free(candidate));
        let Some(new) = new else {
            let error = invalid("every portable name for it is taken");
            pass.keep(shown, error);
            continue;
        };
        // No link can spell a name that isn't UTF-8.
        let link = stem.to_str().map(|_| SlugRename {
            from: joined(slug, &old),
            to: joined(slug, &new),
            exact: kept.contains(&fold(&old)),
        });
        if let Err(error) = rename(&pair_renames(slug, &pair, &new), link.as_ref()) {
            pass.keep(shown, error);
            continue;
        }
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
            links_updated: link.is_none(),
        });
        pass.slugs.push(link);
    }
    Ok(folders)
}

// Each folder without a page that differs only in case from the one page beside it, which has
// no folder, with that page's name: they are one page, its sub-pages out of its reach.
fn folders_apart(slug: &str, pairs: &BTreeMap<OsString, Pair>) -> Vec<(String, String)> {
    let mut alike: BTreeMap<String, Vec<(&str, &Pair)>> = BTreeMap::new();
    for (stem, pair) in pairs {
        if let Some(name) = stem.to_str() {
            alike.entry(fold(name)).or_default().push((name, pair));
        }
    }
    alike
        .into_values()
        .filter_map(|mut alike| {
            alike.sort_by_key(|(_, pair)| pair.note.is_some());
            let [(folder, bare), (page, paged)] = alike[..] else {
                return None;
            };
            let apart = bare.note.is_none() && paged.note.is_some() && paged.folder.is_none();
            (apart && fits(slug, page, true)).then(|| (folder.to_owned(), page.to_owned()))
        })
        .collect()
}

// The page's and its folder's moves to `new`, at `slug`; a name that isn't UTF-8 goes in
// the journal byte for byte.
fn pair_renames(slug: &str, pair: &Pair, new: &str) -> Vec<Move> {
    let note = pair
        .note
        .as_ref()
        .map(|old| (old, format!("{new}.{NOTE_EXTENSION}")));
    let folder = pair.folder.as_ref().map(|old| (old, new.to_owned()));
    note.into_iter()
        .chain(folder)
        .map(|(old, new)| Move {
            from: joined(slug, &old.to_string_lossy()),
            to: joined(slug, &new),
            from_name: old.to_str().is_none().then(|| OsName::new(old)),
        })
        .collect()
}

// Whether `stem` names a portable page at `slug`, and a portable folder if it has one.
fn fits(slug: &str, stem: &str, folder: bool) -> bool {
    let note = format!("{}.{NOTE_EXTENSION}", joined(slug, stem));
    let parsed = VaultPath::parse(&note).is_ok_and(|path| path.as_str() == note);
    parsed && (!folder || is_portable_segment(stem))
}

// Paths from `dir` of the pages in it or below it, outside hidden folders.
fn notes_below(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|entry| {
            let name = entry.file_name();
            let shown = escaped(&name);
            match entry.file_type() {
                Ok(kind) if is_hidden(&name) || kind.is_symlink() => Vec::new(),
                Ok(kind) if kind.is_dir() => notes_below(&entry.path())
                    .into_iter()
                    .map(|path| format!("{shown}/{path}"))
                    .collect(),
                Ok(_) if note_stem(&name).is_some() => vec![shown],
                _ => Vec::new(),
            }
        })
        .collect()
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

// `name` as text, each bad byte as `\xE9` (a lone surrogate on Windows as `\u{D800}`), so a
// name that isn't UTF-8 never shows as a page's path; `\` is never in one.
fn escaped(name: &OsStr) -> String {
    #[cfg(unix)]
    let text = {
        use std::os::unix::ffi::OsStrExt;
        name.as_bytes()
            .utf8_chunks()
            .flat_map(|chunk| {
                let bad = chunk.invalid().iter().map(|byte| format!("\\x{byte:02X}"));
                [chunk.valid().to_owned()].into_iter().chain(bad)
            })
            .collect()
    };
    #[cfg(windows)]
    let text = {
        use std::os::windows::ffi::OsStrExt;
        char::decode_utf16(name.encode_wide())
            .map(|unit| match unit {
                Ok(letter) => letter.to_string(),
                Err(bad) => format!("\\u{{{:04X}}}", bad.unpaired_surrogate()),
            })
            .collect()
    };
    text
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
    fn each_failure_keeps_a_page_for_its_reason() {
        let io = |kind| VaultError::Io(io::Error::from(kind));
        let cases = [
            (VaultError::FileInUse("a.md".into()), KeptReason::InUse),
            (
                VaultError::ReadOnlyFile("a.md".into()),
                KeptReason::NoPermission,
            ),
            (
                io(io::ErrorKind::PermissionDenied),
                KeptReason::NoPermission,
            ),
            (
                io(io::ErrorKind::ReadOnlyFilesystem),
                KeptReason::NoPermission,
            ),
            (
                VaultError::PathInvalid {
                    path: "a:b.md".into(),
                    reason: "every portable name for it is taken",
                },
                KeptReason::NoFreeName,
            ),
            // A move refused after its commit point, then moved back.
            (io(io::ErrorKind::AlreadyExists), KeptReason::Failed),
            (VaultError::NotFound("a.md".into()), KeptReason::Failed),
        ];
        for (error, reason) in cases {
            assert_eq!(KeptReason::of(&error), reason, "{error}");
        }
    }

    #[test]
    fn kept_pages_serialize_for_the_window() {
        let kept = Kept {
            path: "caf\\xE9.md".to_owned(),
            reason: KeptReason::NoFreeName,
        };
        let json = serde_json::to_string(&kept).unwrap();
        assert_eq!(json, r#"{"path":"caf\\xE9.md","reason":"noFreeName"}"#);
    }
}
