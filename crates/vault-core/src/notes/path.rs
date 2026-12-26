use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::error::{Result, VaultError};

pub(crate) const MAX_SEGMENT_BYTES: usize = 120;
pub(crate) const MAX_PATH_CHARS: usize = 240;
macro_rules! attachments_dir {
    () => {
        ".attachments"
    };
}
// The vault's attachments folder, and the prefix of every path in it.
pub const ATTACHMENTS_DIR: &str = attachments_dir!();
pub const ATTACHMENTS_PREFIX: &str = concat!(attachments_dir!(), "/");
// A page's saved views sit beside it: `projects.md` keeps them in `projects.views.yaml`.
pub const VIEWS_SUFFIX: &str = ".views.yaml";
const NOTE_SUFFIX: &str = ".md";
// The longest numbering and extension a renamed note may get.
const NUMBERED_NOTE_SUFFIX: &str = "-100.md";
const FORBIDDEN_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*', '\\'];
const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

// A validated, portable, NFC-normalized path relative to a vault root (docs/03 §2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VaultPath(String);

impl VaultPath {
    pub fn parse(input: &str) -> Result<Self> {
        let normalized: String = input.nfc().collect();
        let invalid = |reason| VaultError::PathInvalid {
            path: input.to_owned(),
            reason,
        };

        if normalized.is_empty() {
            return Err(invalid("path is empty"));
        }
        if normalized.starts_with('/') {
            return Err(invalid("path must be relative"));
        }
        if normalized.chars().count() > MAX_PATH_CHARS {
            return Err(invalid("path is longer than 240 characters"));
        }

        let segments: Vec<&str> = normalized.split('/').collect();
        for segment in &segments {
            check_segment(segment).map_err(invalid)?;
        }
        check_location(&segments).map_err(invalid)?;
        Ok(Self(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    pub fn is_note(&self) -> bool {
        !self.is_attachment() && !self.is_views()
    }

    pub fn is_attachment(&self) -> bool {
        self.0.starts_with(ATTACHMENTS_DIR)
    }

    // A page's saved views file (`<page>.views.yaml`).
    pub fn is_views(&self) -> bool {
        !self.is_attachment() && self.0.ends_with(VIEWS_SUFFIX)
    }

    // The saved views file of note `self`; None for an attachment or a views file.
    pub fn views_file(&self) -> Option<VaultPath> {
        let slug = self
            .0
            .strip_suffix(NOTE_SUFFIX)
            .filter(|_| self.is_note())?;
        Self::parse(&format!("{slug}{VIEWS_SUFFIX}")).ok()
    }

    // Comparison key for case-insensitive filesystems.
    pub fn fold_key(&self) -> String {
        fold(&self.0)
    }

    pub fn to_fs_path(&self, root: &Path) -> PathBuf {
        self.segments()
            .fold(root.to_path_buf(), |path, segment| path.join(segment))
    }
}

pub(crate) fn fold(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

fn check_segment(segment: &str) -> std::result::Result<(), &'static str> {
    if segment.is_empty() {
        return Err("empty path segment");
    }
    if segment == "." || segment == ".." {
        return Err("relative segments are not allowed");
    }
    if segment.len() > MAX_SEGMENT_BYTES {
        return Err("path segment is longer than 120 bytes");
    }
    if segment
        .chars()
        .any(|c| c.is_control() || FORBIDDEN_CHARS.contains(&c))
    {
        return Err("path contains a character that is invalid on Windows");
    }
    if segment.ends_with('.') || segment.ends_with(' ') {
        return Err("path segment ends with a dot or space");
    }
    if is_reserved(segment) {
        return Err("path uses a name reserved on Windows");
    }
    Ok(())
}

// Whether a file or folder may be called `name` on every platform.
pub(crate) fn is_portable_segment(name: &str) -> bool {
    check_segment(name).is_ok()
}

// Whether the name before the first dot is a Windows device name (`CON`, `COM1.notes`).
fn is_reserved(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or_default();
    RESERVED_NAMES.contains(&stem.to_ascii_uppercase().as_str())
}

// `name` made portable, for a note's stem or a folder: NFC, forbidden and control
// characters as `-`, no trailing dot or space, `_` after a reserved name, at most `chars`
// characters (at least 1), and room left for `-100.md` in the segment. Never empty.
pub(crate) fn portable_stem(name: &str, chars: usize) -> String {
    let mut stem: String = name
        .nfc()
        .map(|c| match c.is_control() || FORBIDDEN_CHARS.contains(&c) {
            true => '-',
            false => c,
        })
        .collect();
    let trim_end = |stem: &mut String| stem.truncate(stem.trim_end_matches(['.', ' ']).len());
    trim_end(&mut stem);
    if is_reserved(&stem) {
        let at = stem.find('.').unwrap_or(stem.len());
        stem.insert(at, '_');
    }
    let cut = |stem: &mut String| {
        let room = stem
            .char_indices()
            .nth(chars)
            .map_or(stem.len(), |(at, _)| at)
            .min(MAX_SEGMENT_BYTES - NUMBERED_NOTE_SUFFIX.len());
        let at = (0..=room).rev().find(|&i| stem.is_char_boundary(i));
        stem.truncate(at.unwrap_or(0));
        trim_end(stem);
    };
    cut(&mut stem);
    if stem.is_empty() {
        stem = "untitled".to_owned();
        cut(&mut stem);
    }
    stem
}

// Whether the file `name` ends in `.md` in another case (`README.MD`, `a.Md`): only a
// lowercase `.md` makes a note, so the scan lists these as left out instead.
pub(crate) fn is_miscased_note(name: &str) -> bool {
    let at = name.len().saturating_sub(NOTE_SUFFIX.len());
    let suffix = name.get(at..).unwrap_or_default();
    at > 0 && suffix != NOTE_SUFFIX && suffix.eq_ignore_ascii_case(NOTE_SUFFIX)
}

// Notes are `.md` files outside hidden folders, each page's saved views a `.views.yaml`
// file beside it; attachments sit flat in `.attachments/`.
fn check_location(segments: &[&str]) -> std::result::Result<(), &'static str> {
    if segments[0] == ATTACHMENTS_DIR {
        return match segments.len() {
            2 => Ok(()),
            _ => Err("attachments must sit directly inside .attachments/"),
        };
    }
    if segments.iter().any(|segment| segment.starts_with('.')) {
        return Err("hidden files and folders are not part of the vault");
    }
    match segments.last() {
        Some(name) if name.ends_with(NOTE_SUFFIX) && name.len() > NOTE_SUFFIX.len() => Ok(()),
        Some(name) if name.ends_with(VIEWS_SUFFIX) && name.len() > VIEWS_SUFFIX.len() => Ok(()),
        _ => Err("notes must be .md files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_portable_paths() {
        for input in [
            "AGENTS.md",
            "projects/cortexmd.md",
            "projects/cortexmd/architecture.md",
            ".attachments/9f86d081884c.pdf",
            "entities/café notes.md",
        ] {
            assert_eq!(VaultPath::parse(input).unwrap().as_str(), input);
        }
    }

    // Only a lowercase `.md` makes a note: accepting `.MD` would change what
    // counts as a note, and on a disk that ignores case `a.md` and `a.MD` would collide.
    #[test]
    fn only_a_lowercase_md_ending_makes_a_note() {
        for input in ["README.MD", "notes/Plan.Md", "a.mD"] {
            assert!(VaultPath::parse(input).is_err(), "accepted {input:?}");
            let name = input.rsplit('/').next().unwrap();
            assert!(is_miscased_note(name), "{name:?} not seen as miscased");
        }
        for name in [
            "a.md",
            ".MD",
            "MD",
            "a.txt",
            "a.views.yaml",
            "a.MDX",
            "é.MD",
        ] {
            assert_eq!(is_miscased_note(name), name == "é.MD", "{name:?}");
        }
    }

    #[test]
    fn normalizes_to_nfc() {
        let decomposed = "entities/cafe\u{301}.md";
        assert_eq!(
            VaultPath::parse(decomposed).unwrap().as_str(),
            "entities/caf\u{e9}.md",
        );
    }

    #[test]
    fn rejects_unsafe_or_non_portable_paths() {
        let long_segment = format!("{}.md", "a".repeat(118));
        for input in [
            "",
            "/etc/passwd.md",
            "../outside.md",
            "projects/../../outside.md",
            "projects//x.md",
            ".cortex/state.db",
            ".git/config",
            ".obsidian/x.md",
            "projects/x.txt",
            "projects/x.yaml",
            ".views.yaml",
            ".obsidian/x.views.yaml",
            ".md",
            ".attachments/nested/x.pdf",
            "a:b.md",
            "back\\slash.md",
            "trailing /x.md",
            "dot./x.md",
            "con.md",
            "projects/COM1.notes.md",
            "tab\there.md",
            long_segment.as_str(),
        ] {
            assert!(VaultPath::parse(input).is_err(), "accepted {input:?}");
        }
    }

    #[test]
    fn portable_stems_fix_only_what_breaks_the_rules() {
        let long = "é".repeat(70);
        for (input, expected) in [
            ("Plan: Q3", "Plan- Q3"),
            ("a<b>c\"d|e?f*g\\h", "a-b-c-d-e-f-g-h"),
            ("tab\there", "tab-here"),
            ("trailing. . ", "trailing"),
            ("con", "con_"),
            ("COM1.notes", "COM1_.notes"),
            ("CON ", "CON_"),
            ("...", "untitled"),
            ("cafe\u{301}", "caf\u{e9}"),
            ("Already fine", "Already fine"),
            // 140 bytes cut to the 113 that leave room for `-100.md`, on a char boundary.
            (long.as_str(), "é".repeat(56).as_str()),
        ] {
            let stem = portable_stem(input, MAX_PATH_CHARS);
            assert_eq!(stem, expected, "for {input:?}");
            assert!(
                is_portable_segment(&format!("{stem}-100.md")),
                "for {input:?}"
            );
        }
    }

    #[test]
    fn portable_stems_are_cut_to_the_characters_given() {
        // 32 characters, here 64 bytes.
        let long = "é".repeat(70);
        assert_eq!(portable_stem(&long, 32), "é".repeat(32));
        // A cut ending in a dot or space loses it too.
        assert_eq!(portable_stem("ab. cd", 4), "ab");
        assert_eq!(portable_stem("...", 4), "unti");
        assert_eq!(portable_stem("Plan", 1), "P");
        assert_eq!(portable_stem("x?", 2), "x-");
    }

    #[test]
    fn a_pages_views_file_sits_beside_it_and_is_neither_note_nor_attachment() {
        let page = VaultPath::parse("work/projects.md").unwrap();
        let views = page.views_file().unwrap();
        assert_eq!(views.as_str(), "work/projects.views.yaml");
        assert!(views.is_views() && !views.is_note() && !views.is_attachment());
        assert!(views.views_file().is_none());
        let attachment = VaultPath::parse(".attachments/a.views.yaml").unwrap();
        assert!(attachment.is_attachment() && !attachment.is_views());
        assert!(attachment.views_file().is_none());
    }

    #[test]
    fn fold_key_ignores_case() {
        let upper = VaultPath::parse("Projects/Foo.md").unwrap();
        let lower = VaultPath::parse("projects/foo.md").unwrap();
        assert_eq!(upper.fold_key(), lower.fold_key());
    }
}
