// Spell checking for the editor on desktop, where Flutter has no spell checker: Hunspell
// dictionaries through spellbook, the words of a line worth checking, and the personal
// dictionary. Phones check with their own platform's service and use only the personal
// dictionary and the word rules here.

mod checker;
pub mod dictionaries;
mod personal;
mod words;

use std::fmt;
use std::path::Path;

pub use checker::Speller;
pub use words::{Word, words};

#[derive(Debug)]
pub enum SpellError {
    NoDictionary(String),
    Encoding(String),
    Invalid(String),
    Unreadable(String),
    Unwritable(String),
    BadWord,
}

impl SpellError {
    fn unreadable(path: &Path, error: &std::io::Error) -> Self {
        Self::Unreadable(format!("Couldn’t read {}: {error}.", path.display()))
    }

    fn unwritable(path: &Path, error: &std::io::Error) -> Self {
        Self::Unwritable(format!("Couldn’t write {}: {error}.", path.display()))
    }
}

impl fmt::Display for SpellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDictionary(language) => {
                write!(f, "There’s no dictionary for {language} on this computer.")
            }
            Self::Encoding(language) => write!(
                f,
                "The {language} dictionary isn’t in UTF-8 or ISO 8859-1, so it can’t be read."
            ),
            Self::Invalid(why) => write!(f, "The dictionary couldn’t be read: {why}."),
            Self::Unreadable(words) | Self::Unwritable(words) => f.write_str(words),
            Self::BadWord => f.write_str("Only a single word on one line can be added."),
        }
    }
}

impl std::error::Error for SpellError {}
