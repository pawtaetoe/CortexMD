// The personal dictionary: words the user added, one per line in a plain text file in the
// app's data folder (never in the vault), so it can be read and edited by hand.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use crate::SpellError;

// Longer "words" are refused: nothing real is this long, and the file stays one per line.
const MAX_WORD: usize = 100;

// The words in `file`; none when it isn't there yet. Blank lines and spaces around words
// are dropped, so a hand edit can't break it.
pub fn load(file: &Path) -> Result<HashSet<String>, SpellError> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(text
            .lines()
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(HashSet::new()),
        Err(error) => Err(SpellError::unreadable(file, &error)),
    }
}

// `word` trimmed, if it can go in the file: one line, not empty, not too long.
pub fn checked_word(word: &str) -> Result<&str, SpellError> {
    let word = word.trim();
    if word.is_empty() || word.chars().count() > MAX_WORD || word.contains(['\n', '\r']) {
        return Err(SpellError::BadWord);
    }
    Ok(word)
}

// Adds `word` as a line at the end of `file`, making it and its folder when new.
pub fn append(file: &Path, word: &str) -> Result<(), SpellError> {
    let failed = |error: io::Error| SpellError::unwritable(file, &error);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut out = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(failed)?;
    // A file edited by hand may not end in a newline.
    let ends_cleanly = fs::read(file)
        .map(|bytes| bytes.last().is_none_or(|last| *last == b'\n'))
        .unwrap_or(true);
    let line = if ends_cleanly {
        format!("{word}\n")
    } else {
        format!("\n{word}\n")
    };
    out.write_all(line.as_bytes()).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_empty_dictionary() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(&dir.path().join("none.txt")).unwrap().is_empty());
    }

    #[test]
    fn words_are_one_per_line_with_blanks_and_spaces_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("personal.txt");
        fs::write(&file, "CortexMD\n\n  Tiptap \r\nfoo").unwrap();
        let words = load(&file).unwrap();
        assert_eq!(words.len(), 3);
        assert!(words.contains("CortexMD") && words.contains("Tiptap") && words.contains("foo"));
    }

    #[test]
    fn appending_makes_the_folder_and_file_and_adds_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("spelling").join("personal.txt");
        append(&file, "CortexMD").unwrap();
        append(&file, "Tiptap").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "CortexMD\nTiptap\n");
    }

    #[test]
    fn appending_after_a_hand_edit_without_a_last_newline_starts_a_new_line() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("personal.txt");
        fs::write(&file, "foo").unwrap();
        append(&file, "bar").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "foo\nbar\n");
    }

    #[test]
    fn a_blank_multi_line_or_overlong_word_is_refused() {
        assert_eq!(checked_word("  Tiptap ").unwrap(), "Tiptap");
        assert!(checked_word("   ").is_err());
        assert!(checked_word("two\nlines").is_err());
        assert!(checked_word(&"a".repeat(MAX_WORD)).is_ok());
        assert!(checked_word(&"a".repeat(MAX_WORD + 1)).is_err());
    }
}
