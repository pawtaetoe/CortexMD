// Spell checking for the editor (docs/agent/phase8-native-ui-plan.md, Spell check): one
// language's checker over the spell-check crate, opened and asked on bridge workers, off the
// UI thread. Offsets are UTF-16 units, as the editor's lines count them. The personal
// dictionary is `spelling/personal.txt` in the app's data folder, never in the vault.

use std::path::{Path, PathBuf};

use flutter_rust_bridge::frb;
use spell_check::{SpellError, Speller, dictionaries};

use crate::api::app::BridgeError;

pub struct SpellRange {
    pub start: u32,
    pub end: u32,
}

// A line to check: its `id` in the editor, its text, the ranges to leave out (inline code,
// links), and on a phone the ranges its own spell checker flagged.
pub struct SpellLine {
    pub id: i64,
    pub text: String,
    pub skip: Vec<SpellRange>,
    pub flagged: Option<Vec<SpellRange>>,
}

pub struct LineMisspellings {
    pub id: i64,
    pub ranges: Vec<SpellRange>,
}

// The languages with a dictionary on this device (`en_GB`), and the one `locale` picks.
pub struct SpellLanguages {
    pub available: Vec<String>,
    pub system: String,
}

pub fn spell_languages(data_dir: String, home: Option<String>, locale: String) -> SpellLanguages {
    let available = dictionaries::languages(&folders(&data_dir, home.as_deref()));
    let system = dictionaries::best_language(&available, &locale);
    SpellLanguages { available, system }
}

fn folders(data_dir: &str, home: Option<&str>) -> Vec<PathBuf> {
    dictionaries::folders(Path::new(data_dir), home.map(Path::new))
}

fn personal_file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("spelling").join("personal.txt")
}

fn spell_error(error: SpellError) -> BridgeError {
    BridgeError {
        code: "SPELL_FAILED".to_owned(),
        message: error.to_string(),
    }
}

fn ranges(list: &[SpellRange]) -> Vec<std::ops::Range<usize>> {
    list.iter()
        .map(|range| range.start as usize..range.end as usize)
        .collect()
}

#[frb(opaque)]
pub struct SpellChecker {
    speller: Speller,
}

impl SpellChecker {
    // `language`'s dictionary, from the app's or the system's folders or built in.
    pub fn open(
        data_dir: String,
        home: Option<String>,
        language: String,
    ) -> Result<SpellChecker, BridgeError> {
        let speller = Speller::open(
            &language,
            &folders(&data_dir, home.as_deref()),
            personal_file(&data_dir),
        )
        .map_err(spell_error)?;
        Ok(SpellChecker { speller })
    }

    // A phone's: its platform flags words, this keeps those worth flagging.
    pub fn platform(data_dir: String) -> Result<SpellChecker, BridgeError> {
        let speller = Speller::platform(personal_file(&data_dir)).map_err(spell_error)?;
        Ok(SpellChecker { speller })
    }

    #[frb(sync)]
    pub fn language(&self) -> Option<String> {
        self.speller.language().map(str::to_owned)
    }

    // Each line's misspelled words, in the order asked.
    pub fn check_lines(&self, lines: Vec<SpellLine>) -> Vec<LineMisspellings> {
        lines
            .into_iter()
            .map(|line| {
                let flagged = line.flagged.as_deref().map(ranges);
                let found = self
                    .speller
                    .check(&line.text, &ranges(&line.skip), flagged.as_deref());
                LineMisspellings {
                    id: line.id,
                    ranges: found
                        .into_iter()
                        .map(|range| SpellRange {
                            start: range.start as u32,
                            end: range.end as u32,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    pub fn suggest(&self, word: String) -> Vec<String> {
        self.speller.suggest(&word)
    }

    // Adds `word` to the personal dictionary.
    pub fn add_word(&self, word: String) -> Result<(), BridgeError> {
        self.speller.add(&word).map_err(spell_error)
    }

    // Stops flagging `word` until the app closes.
    #[frb(sync)]
    pub fn ignore_word(&self, word: String) {
        self.speller.ignore(&word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i64, text: &str, skip: &[(u32, u32)]) -> SpellLine {
        SpellLine {
            id,
            text: text.to_owned(),
            skip: skip
                .iter()
                .map(|&(start, end)| SpellRange { start, end })
                .collect(),
            flagged: None,
        }
    }

    fn pairs(found: &LineMisspellings) -> Vec<(u32, u32)> {
        found
            .ranges
            .iter()
            .map(|range| (range.start, range.end))
            .collect()
    }

    #[test]
    fn lines_are_checked_in_order_with_their_skips() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().display().to_string();
        let checker = SpellChecker::open(data, None, "en_US".to_owned()).unwrap();
        let found = checker.check_lines(vec![
            line(7, "A sentense here", &[]),
            line(9, "Linkk and codde", &[(0, 5)]),
        ]);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].id, pairs(&found[0])), (7, vec![(2, 10)]));
        assert_eq!((found[1].id, pairs(&found[1])), (9, vec![(10, 15)]));
        assert!(
            checker
                .suggest("sentense".to_owned())
                .contains(&"sentence".to_owned())
        );
    }

    #[test]
    fn an_added_word_lands_in_the_data_folder_not_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().display().to_string();
        let checker = SpellChecker::open(data, None, "en_US".to_owned()).unwrap();
        checker.add_word("Zorblat".to_owned()).unwrap();
        assert!(
            checker.check_lines(vec![line(1, "Zorblat", &[])])[0]
                .ranges
                .is_empty()
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("spelling/personal.txt")).unwrap(),
            "Zorblat\n"
        );
        assert_eq!(
            checker.add_word("\n".to_owned()).unwrap_err().code,
            "SPELL_FAILED"
        );
    }

    #[test]
    fn the_built_in_language_is_always_offered_and_picked_for_english() {
        let dir = tempfile::tempdir().unwrap();
        let languages = spell_languages(
            dir.path().display().to_string(),
            None,
            "en_SG.UTF-8".to_owned(),
        );
        assert!(languages.available.contains(&"en_US".to_owned()));
        assert_eq!(languages.system, "en_US");
    }

    #[test]
    fn a_missing_language_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let error = SpellChecker::open(dir.path().display().to_string(), None, "xx".to_owned())
            .err()
            .unwrap();
        assert_eq!(error.code, "SPELL_FAILED");
        assert_eq!(
            error.message,
            "There’s no dictionary for xx on this computer."
        );
    }
}
