// One language's checker: its dictionary, the personal dictionary, and the words ignored
// until the app closes. Shared by the bridge's workers: the word sets sit behind their own
// locks, held only while words are looked up or one is put in, never over file I/O.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{PoisonError, RwLock};

use spellbook::Dictionary;
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::{SpellError, dictionaries, personal, words};

// As many as a menu shows at once.
const MAX_SUGGESTIONS: usize = 6;

pub struct Speller {
    language: Option<String>,
    dictionary: Option<Dictionary>,
    personal_file: PathBuf,
    personal: RwLock<Personal>,
    ignored: RwLock<HashSet<String>>,
}

impl Speller {
    // `language`'s dictionary from `folders` or built in, with the personal dictionary kept
    // in `personal_file`. Slow (about a tenth of a second for en_US), so open it off the UI
    // thread.
    pub fn open(
        language: &str,
        folders: &[PathBuf],
        personal_file: PathBuf,
    ) -> Result<Self, SpellError> {
        let (aff, dic) = dictionaries::read(language, folders)?;
        let dictionary =
            Dictionary::new(&aff, &dic).map_err(|error| SpellError::Invalid(error.to_string()))?;
        Self::with(Some(language.to_owned()), Some(dictionary), personal_file)
    }

    // For phones, whose own spell checker flags the words: no dictionary, only the word
    // rules and the personal dictionary.
    pub fn platform(personal_file: PathBuf) -> Result<Self, SpellError> {
        Self::with(None, None, personal_file)
    }

    fn with(
        language: Option<String>,
        dictionary: Option<Dictionary>,
        personal_file: PathBuf,
    ) -> Result<Self, SpellError> {
        Ok(Self {
            language,
            dictionary,
            personal: RwLock::new(Personal::from(personal::load(&personal_file)?)),
            personal_file,
            ignored: RwLock::new(HashSet::new()),
        })
    }

    // The dictionary's language; None on a phone.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    // Where the misspelled words of `text` stand (UTF-16 units), past the `skip` ranges.
    // Without a dictionary, a word is misspelled when the platform `flagged` its range.
    pub fn check(
        &self,
        text: &str,
        skip: &[Range<usize>],
        flagged: Option<&[Range<usize>]>,
    ) -> Vec<Range<usize>> {
        let found = words(text, skip);
        if found.is_empty() {
            return Vec::new();
        }
        let personal = self.personal.read().unwrap_or_else(PoisonError::into_inner);
        let ignored = self.ignored.read().unwrap_or_else(PoisonError::into_inner);
        found
            .into_iter()
            .filter(|word| {
                let key = key(word.text);
                let known = ignored.contains(key.as_ref()) || personal.knows(&key);
                !known
                    && match (&self.dictionary, flagged) {
                        (Some(dictionary), _) => !dictionary.check(&nfc(word.text)),
                        (None, Some(flagged)) => flagged.contains(&word.range),
                        (None, None) => false,
                    }
            })
            .map(|word| word.range)
            .collect()
    }

    // Likelier words for `word`, best first; none without a dictionary.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let Some(dictionary) = &self.dictionary else {
            return Vec::new();
        };
        let mut out = Vec::new();
        dictionary.suggest(&nfc(word), &mut out);
        out.truncate(MAX_SUGGESTIONS);
        out
    }

    // Adds `word` to the personal dictionary, on disk first, as it was typed.
    pub fn add(&self, word: &str) -> Result<(), SpellError> {
        let word = personal::checked_word(word)?;
        let key = key(word);
        let known = self
            .personal
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .words
            .contains(key.as_ref());
        if known {
            return Ok(());
        }
        personal::append(&self.personal_file, word)?;
        self.personal
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.into_owned());
        Ok(())
    }

    // Stops flagging `word` until the app closes.
    pub fn ignore(&self, word: &str) {
        self.ignored
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key(word.trim()).into_owned());
    }
}

// The personal words as keys, and the same in capitals for words written in all caps.
struct Personal {
    words: HashSet<String>,
    capitals: HashSet<String>,
}

impl Personal {
    fn from(words: HashSet<String>) -> Self {
        let mut personal = Self {
            words: HashSet::new(),
            capitals: HashSet::new(),
        };
        for word in &words {
            personal.insert(key(word).into_owned());
        }
        personal
    }

    fn insert(&mut self, key: String) {
        self.capitals.insert(key.to_uppercase());
        self.words.insert(key);
    }

    // As a dictionary word: "tiptap" passes as "Tiptap" and "TIPTAP"; "Kubernetes" as
    // "KUBERNETES" but not "kubernetes".
    fn knows(&self, key: &str) -> bool {
        self.words.contains(key)
            || self.words.contains(&key.to_lowercase())
            || (is_all_caps(key) && self.capitals.contains(key))
    }
}

fn is_all_caps(word: &str) -> bool {
    word.chars().any(char::is_uppercase) && !word.chars().any(char::is_lowercase)
}

// How a word is kept in and looked up in the word sets:
// - In NFC, so decomposed accents match composed ones.
// - With the curly apostrophe counted as straight, so either may be written.
fn key(word: &str) -> Cow<'_, str> {
    let word = nfc(word);
    if word.contains('\u{2019}') {
        Cow::Owned(word.replace('\u{2019}', "'"))
    } else {
        word
    }
}

// `word` in NFC, as the dictionaries are written.
fn nfc(word: &str) -> Cow<'_, str> {
    if is_nfc(word) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(word.nfc().collect())
    }
}

// Lists of one range are what a line with one skip or one misspelling gives.
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use std::fs;
    use std::sync::LazyLock;

    use super::*;

    // en_US takes a while to parse, so the tests share one; each gets its own word sets.
    static EN_US: LazyLock<Dictionary> = LazyLock::new(|| {
        let (aff, dic) = dictionaries::read(dictionaries::BUILT_IN, &[]).unwrap();
        Dictionary::new(&aff, &dic).unwrap()
    });

    fn english(personal_file: PathBuf) -> Speller {
        Speller::with(Some("en_US".to_owned()), Some(EN_US.clone()), personal_file).unwrap()
    }

    fn misspelled<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|range| &text[range.clone()]).collect()
    }

    #[test]
    fn misspelled_words_are_found_and_correct_ones_pass() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        let text = "The quick brwn fox jumpd over the lazy dog's back.";
        assert_eq!(
            misspelled(text, &speller.check(text, &[], None)),
            ["brwn", "jumpd"]
        );
    }

    #[test]
    fn capitalised_and_curly_apostrophe_words_pass() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        assert!(
            speller
                .check("Hello. It’s fine, isn't it?", &[], None)
                .is_empty()
        );
    }

    #[test]
    fn skipped_ranges_urls_and_words_with_digits_are_not_flagged() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        let text = "Seee https://exmpl.org/wrng and v2beta then `codde` xyzzyq";
        // "Seee" is skipped by the caller (a link).
        assert_eq!(
            misspelled(text, &speller.check(text, &[0..4], None)),
            ["xyzzyq"]
        );
    }

    #[test]
    fn suggestions_offer_the_likely_word_first() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        let suggestions = speller.suggest("helo");
        assert!(!suggestions.is_empty() && suggestions.len() <= MAX_SUGGESTIONS);
        assert!(suggestions.iter().any(|word| word == "hello"));
    }

    #[test]
    fn an_added_word_passes_from_then_on_and_is_kept_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("spelling").join("personal.txt");
        let speller = english(file.clone());
        assert_eq!(speller.check("CortexMD rocks", &[], None), [0..8]);

        speller.add("CortexMD").unwrap();
        speller.add("CortexMD").unwrap();

        assert!(speller.check("CortexMD rocks", &[], None).is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "CortexMD\n");
        // A new checker reads it back.
        assert!(english(file).check("CortexMD", &[], None).is_empty());
    }

    #[test]
    fn a_word_added_in_lower_case_passes_capitalised_too() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        speller.add("tiptap").unwrap();
        assert!(speller.check("Tiptap and tiptap", &[], None).is_empty());
        assert_eq!(speller.check("TIPTAPX", &[], None), [0..7]);
    }

    #[test]
    fn decomposed_accents_check_the_same_as_composed_ones() {
        // en_US has no accented words, so a two-word dictionary written in NFC.
        let dictionary = Dictionary::new("SET UTF-8\n", "2\ncafé\nnaïve\n").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let speller =
            Speller::with(None, Some(dictionary), dir.path().join("personal.txt")).unwrap();
        assert!(speller.check("café naïve", &[], None).is_empty());
        assert!(
            speller
                .check("cafe\u{301} nai\u{308}ve", &[], None)
                .is_empty()
        );
        assert_eq!(speller.check("cafe\u{301}x", &[], None), [0..6]);
        assert!(
            speller
                .suggest("cafe\u{301}x")
                .iter()
                .any(|word| word == "café")
        );
    }

    #[test]
    fn a_personal_word_matches_its_composed_or_decomposed_form() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        speller.add("Zorbé").unwrap();
        speller.add("Quuxe\u{301}").unwrap();
        let text = "Zorbe\u{301} Zorbé Quuxé Quuxe\u{301}";
        assert!(speller.check(text, &[], None).is_empty());
    }

    #[test]
    fn a_capitalised_personal_word_passes_in_all_caps_but_not_lower_case() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        speller.add("Kubernetes").unwrap();
        speller.add("CortexMD").unwrap();
        let text = "Kubernetes KUBERNETES CortexMD CORTEXMD";
        assert!(speller.check(text, &[], None).is_empty());
        // As with dictionary names ("Paris" but not "paris"), lower case stays flagged.
        let text = "kubernetes cortexmd KUBERNETESX";
        assert_eq!(speller.check(text, &[], None), [0..10, 11..19, 20..31]);
        // Dictionary words behave the same way.
        assert!(speller.check("Paris PARIS", &[], None).is_empty());
        assert_eq!(speller.check("paris", &[], None), [0..5]);
    }

    #[test]
    fn an_ignored_word_passes_until_closed_and_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("personal.txt");
        let speller = english(file.clone());
        speller.ignore("Zorblat");
        assert!(speller.check("Zorblat", &[], None).is_empty());
        assert!(!file.exists());
        assert_eq!(english(file).check("Zorblat", &[], None), [0..7]);
    }

    #[test]
    fn a_personal_word_matches_either_apostrophe() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("personal.txt");
        let speller = english(file.clone());
        speller.add("Zorblat's").unwrap();
        speller.add("Zorblat’s").unwrap();
        speller.add("Quuxer’s").unwrap();

        let text = "Zorblat's Zorblat’s Quuxer's Quuxer’s";
        assert!(speller.check(text, &[], None).is_empty());
        // The file keeps the words as typed, once each.
        assert_eq!(fs::read_to_string(&file).unwrap(), "Zorblat's\nQuuxer’s\n");
        // A word written by hand with a curly apostrophe matches the straight one too.
        assert!(english(file).check(text, &[], None).is_empty());
    }

    #[test]
    fn an_ignored_word_matches_either_apostrophe() {
        let dir = tempfile::tempdir().unwrap();
        let speller = english(dir.path().join("personal.txt"));
        speller.ignore("Zorblat’s");
        speller.ignore(" Quuxer's ");
        assert!(
            speller
                .check("Zorblat's Zorblat’s Quuxer's Quuxer’s", &[], None)
                .is_empty()
        );
    }

    #[test]
    fn a_bad_word_is_refused_and_nothing_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("personal.txt");
        let speller = english(file.clone());
        assert!(matches!(speller.add(" \n "), Err(SpellError::BadWord)));
        assert!(!file.exists());
    }

    #[test]
    fn without_a_dictionary_only_flagged_words_worth_checking_count() {
        let dir = tempfile::tempdir().unwrap();
        let speller = Speller::platform(dir.path().join("personal.txt")).unwrap();
        speller.add("Tiptap").unwrap();
        let text = "Tiptap wrng v2 teh";
        // The platform flagged every word; only real, unknown words stay.
        let flagged = [0..6, 7..11, 12..14, 15..18];
        assert_eq!(speller.check(text, &[], Some(&flagged)), [7..11, 15..18]);
        assert!(speller.check(text, &[], None).is_empty());
        assert!(speller.suggest("teh").is_empty());
        assert_eq!(speller.language(), None);
    }
}
