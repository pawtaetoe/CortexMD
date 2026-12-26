// Naming conflict copies, and finding the note each was kept from.

use std::collections::HashMap;

use super::{attachment_name, file_stem, slug_of, utf8};
use crate::error::{Result, VaultError};
use crate::notes::envelope::without_page_id;
use crate::notes::path::{MAX_PATH_CHARS, MAX_SEGMENT_BYTES, VIEWS_SUFFIX, VaultPath};
use crate::store::hash::RevHash;

// Path-hash chars appended to shortened conflict-copy names.
const CONFLICT_TAG_LEN: usize = 8;
// Between a conflict copy's note name and device id.
pub(crate) const CONFLICT_MARK: &str = ".conflict-";

// `<note>.conflict-<device_id>.md`, or `.attachments/<id>.conflict-<device_id>.<ext>`.
// Long note names are shortened and tagged with a path hash to stay unique.
pub(crate) fn conflict_copy_path(path: &VaultPath, device_id: &str) -> Result<VaultPath> {
    let invalid = |reason| VaultError::PathInvalid {
        path: device_id.to_owned(),
        reason,
    };
    if device_id.contains('/') {
        return Err(invalid("device id must be one path segment"));
    }
    // A views file's copy sits beside its page's: `<page>.conflict-<device_id>.views.yaml`.
    if let Some(slug) = path.as_str().strip_suffix(VIEWS_SUFFIX) {
        let page = conflict_copy_path(&VaultPath::parse(&format!("{slug}.md"))?, device_id)?;
        return VaultPath::parse(&format!("{}{VIEWS_SUFFIX}", slug_of(&page)));
    }
    if !path.is_note() {
        let name = attachment_name(path);
        let (id, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        let ext = if ext.is_empty() {
            String::new()
        } else {
            format!(".{ext}")
        };
        return VaultPath::parse(&format!(".attachments/{id}{CONFLICT_MARK}{device_id}{ext}"));
    }
    let slug = slug_of(path);
    let (dir, stem) = match slug.rsplit_once('/') {
        Some((dir, stem)) => (format!("{dir}/"), stem),
        None => (String::new(), slug),
    };
    let suffix = format!("{CONFLICT_MARK}{device_id}.md");
    // With its dash.
    let tag_len = CONFLICT_TAG_LEN + 1;
    // Bytes left for the stem after a folder this long, if they hold it or a tag.
    let room_after = |dir_len: usize| {
        MAX_SEGMENT_BYTES
            .min(MAX_PATH_CHARS.saturating_sub(dir_len))
            .checked_sub(suffix.len())
            .filter(|room| stem.len().min(tag_len) <= *room)
    };
    // In bytes first: copies already on disk are named so.
    let room = room_after(dir.len())
        .or_else(|| room_after(dir.chars().count()))
        .ok_or_else(|| match room_after(0) {
            Some(_) => VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "its folder names are too long for a conflict copy beside it",
            },
            None => invalid("device id is too long"),
        })?;
    if stem.len() <= room {
        return VaultPath::parse(&format!("{dir}{stem}{suffix}"));
    }
    let hash = RevHash::of(path.as_str().as_bytes());
    let tag = &hash.as_str()[..CONFLICT_TAG_LEN];
    let cut = (0..=room - tag_len)
        .rev()
        .find(|&i| stem.is_char_boundary(i))
        .unwrap_or(0);
    VaultPath::parse(&format!("{dir}{}-{tag}{suffix}", &stem[..cut]))
}

// The device id in a conflict copy's name, if `path` is named as one.
fn conflict_device(path: &VaultPath) -> Option<&str> {
    // - A name can't start with the mark: hidden names aren't vault paths.
    // - In any case, so a rename changing only that never makes a copy a page.
    let stem = file_stem(path);
    let mark = stem.to_ascii_lowercase().rfind(CONFLICT_MARK)?;
    let device = &stem[mark + CONFLICT_MARK.len()..];
    (!device.is_empty()).then_some(device)
}

// `bytes` as stored at conflict copy `copy`: a note's copy never keeps the page id, so the
// page stays the only one holding it (docs/01 §2, Page Id).
pub(crate) fn conflict_copy_bytes(copy: &VaultPath, bytes: Vec<u8>) -> Vec<u8> {
    match utf8(&bytes) {
        Ok(text) if copy.is_note() => without_page_id(text).into_bytes(),
        _ => bytes,
    }
}

// Whether `path` is named as a conflict copy, `<note>.conflict-<device_id>.md`.
pub fn is_conflict_copy(path: &VaultPath) -> bool {
    conflict_device(path).is_some()
}

// A vault's notes by case-folded path, to find the note each conflict copy was kept from
// without scanning them all per copy.
pub struct ConflictOriginals<'a> {
    notes: Vec<&'a VaultPath>,
    by_key: HashMap<String, Vec<&'a VaultPath>>,
}

impl<'a> ConflictOriginals<'a> {
    pub fn new(notes: impl IntoIterator<Item = &'a VaultPath>) -> Self {
        let notes: Vec<_> = notes.into_iter().collect();
        let mut by_key: HashMap<String, Vec<_>> = HashMap::new();
        for note in &notes {
            by_key.entry(note.fold_key()).or_default().push(*note);
        }
        Self { notes, by_key }
    }

    // The note whose conflict copy is at `copy`, else one whose copy's name differs only in
    // case, as case-insensitive filesystems see them; `None` if `copy` isn't a copy or no such
    // note is beside it. A shortened copy name matches only its note's exact path, as its tag
    // hashes that.
    pub fn of(&self, copy: &VaultPath) -> Option<&'a VaultPath> {
        let device = conflict_device(copy)?;
        let slug = slug_of(copy);
        let named = &slug[..slug.len() - CONFLICT_MARK.len() - device.len()];
        let mut candidates: Vec<&VaultPath> = VaultPath::parse(&format!("{named}.md"))
            .ok()
            .and_then(|note| self.by_key.get(&note.fold_key()))
            .cloned()
            .unwrap_or_default();
        // A shortened name ends in `-<tag>`, so its note is only found by trying those beside.
        let tagged = named.rsplit_once('-').is_some_and(|(_, tag)| {
            tag.len() == CONFLICT_TAG_LEN && tag.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        if tagged {
            fn dir(path: &VaultPath) -> Option<&str> {
                path.as_str().rsplit_once('/').map(|(dir, _)| dir)
            }
            candidates.extend(
                self.notes
                    .iter()
                    .copied()
                    .filter(|note| *note != copy && dir(note) == dir(copy)),
            );
        }
        let made: Vec<_> = candidates
            .into_iter()
            .filter_map(|note| Some((note, conflict_copy_path(note, device).ok()?)))
            .collect();
        let key = copy.fold_key();
        made.iter()
            .find(|(_, made)| made == copy)
            .or_else(|| made.iter().find(|(_, made)| made.fold_key() == key))
            .map(|(note, _)| *note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    #[test]
    fn conflict_copy_of_a_long_name_is_shortened_and_tagged() {
        let at_limit = format!("notes/{}.md", "x".repeat(95));
        let copy = conflict_copy_path(&note(&at_limit), "alice-laptop").unwrap();
        assert_eq!(
            copy.as_str(),
            format!("notes/{}.conflict-alice-laptop.md", "x".repeat(95))
        );

        let long = note(&format!("notes/{}.md", "x".repeat(110)));
        let copy = conflict_copy_path(&long, "alice-laptop").unwrap();
        let name = copy.as_str().strip_prefix("notes/").unwrap();
        assert_eq!(name.len(), 120);
        let hash = RevHash::of(long.as_str().as_bytes());
        let tag = &hash.as_str()[..CONFLICT_TAG_LEN];
        assert!(name.ends_with(&format!("-{tag}.conflict-alice-laptop.md")));

        let too_long_device = "d".repeat(120);
        let refused = conflict_copy_path(&long, &too_long_device).unwrap_err();
        assert!(refused.to_string().ends_with("device id is too long"));
    }

    #[test]
    fn a_conflict_copys_folder_counts_in_characters_once_bytes_leave_no_room() {
        // 81 characters, 241 bytes.
        let folder = format!("{0}/{0}", "ก".repeat(40));
        let page = note(&format!("{folder}/plan.md"));
        let copy = conflict_copy_path(&page, "me").unwrap();
        assert_eq!(copy.as_str(), format!("{folder}/plan.conflict-me.md"));
        assert_eq!(ConflictOriginals::new([&page]).of(&copy), Some(&page));

        // 61 characters, 181 bytes: a name shortened to fit 240 bytes stays as it was.
        let page = note(&format!("{0}/{0}/{1}.md", "ก".repeat(30), "x".repeat(60)));
        let copy = conflict_copy_path(&page, "me").unwrap();
        assert_eq!(copy.as_str().len(), 240);
        assert_eq!(ConflictOriginals::new([&page]).of(&copy), Some(&page));
    }

    #[test]
    fn a_conflict_copy_needs_room_after_its_folder() {
        // With "me" as the device, the copy's name adds 15 characters to `plan`.
        let page = |last: usize| note(&format!("{}/{}/plan.md", "x".repeat(110), "y".repeat(last)));
        let copy = conflict_copy_path(&page(109), "me").unwrap();
        assert_eq!(copy.as_str().len(), 240);
        let refused = conflict_copy_path(&page(110), "me").unwrap_err();
        assert!(refused.to_string().contains("folder names are too long"));
    }

    #[test]
    fn a_views_files_conflict_copy_sits_beside_the_pages() {
        let views = VaultPath::parse("notes/a.views.yaml").unwrap();
        let copy = conflict_copy_path(&views, "me-laptop").unwrap();
        assert_eq!(copy.as_str(), "notes/a.conflict-me-laptop.views.yaml");
        assert!(copy.is_views());
    }
}
