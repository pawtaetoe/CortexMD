// Where Hunspell dictionaries come from, first found first: the app's own `dictionaries`
// folder (the user's choice), then the system's (Linux distributions' packages, and the
// Hunspell folders on macOS), then the en_US one built in. Nothing is ever downloaded.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::SpellError;

// SCOWL's en_US Hunspell dictionary (2020.12.07, as Debian and Ubuntu package it), under
// Kevin Atkinson's permissive licence with the notices in `dictionaries/en_US.COPYRIGHT`.
pub const BUILT_IN: &str = "en_US";
const BUILT_IN_AFF: &str = include_str!("../dictionaries/en_US.aff");
const BUILT_IN_DIC: &str = include_str!("../dictionaries/en_US.dic");

// The folders to look in, the app's own first.
pub fn folders(data_dir: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = vec![data_dir.join("dictionaries")];
    if cfg!(target_os = "linux") {
        out.extend(
            [
                "/usr/share/hunspell",
                "/usr/share/myspell",
                "/usr/share/myspell/dicts",
            ]
            .map(PathBuf::from),
        );
    }
    if cfg!(target_os = "macos") {
        out.extend(home.map(|home| home.join("Library/Spelling")));
        out.push(PathBuf::from("/Library/Spelling"));
    }
    out
}

// A dictionary on disk: its language (the file name, as `en_GB`) and its two files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub language: String,
    pub aff: PathBuf,
    pub dic: PathBuf,
}

// Each language with an `.aff` and a `.dic` in `folders`, the first folder's winning.
pub fn found(folders: &[PathBuf]) -> Vec<Found> {
    let mut by_language = BTreeMap::new();
    for folder in folders {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let aff = entry.path();
            if aff.extension().is_none_or(|ext| ext != "aff") {
                continue;
            }
            let dic = aff.with_extension("dic");
            let Some(stem) = aff.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !dic.is_file() {
                continue;
            }
            let language = stem.replace('-', "_");
            by_language
                .entry(language.clone())
                .or_insert(Found { language, aff, dic });
        }
    }
    by_language.into_values().collect()
}

// Every language there is a dictionary for, sorted; the built-in one always.
pub fn languages(folders: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = found(folders).into_iter().map(|one| one.language).collect();
    if !out.iter().any(|one| one == BUILT_IN) {
        out.push(BUILT_IN.to_owned());
        out.sort();
    }
    out
}

// The language for `locale` (`en_SG.UTF-8`, `de-DE`, `fr`): the same one, else the built-in
// one when it is the same tongue, else the first of that tongue, else the built-in one.
pub fn best_language(available: &[String], locale: &str) -> String {
    let wanted = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('-', "_");
    let tongue = wanted.split('_').next().unwrap_or_default().to_lowercase();
    let same_tongue = |name: &str| {
        name.split('_')
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case(&tongue))
    };
    available
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&wanted))
        .or_else(|| {
            same_tongue(BUILT_IN)
                .then(|| available.iter().find(|name| *name == BUILT_IN))
                .flatten()
        })
        .or_else(|| available.iter().find(|name| same_tongue(name)))
        .cloned()
        .unwrap_or_else(|| BUILT_IN.to_owned())
}

// The `.aff` and `.dic` text of `language`, from the folders or built in.
pub fn read(language: &str, folders: &[PathBuf]) -> Result<(String, String), SpellError> {
    if let Some(one) = found(folders)
        .into_iter()
        .find(|one| one.language == language)
    {
        let aff = fs::read(&one.aff).map_err(|error| SpellError::unreadable(&one.aff, &error))?;
        let dic = fs::read(&one.dic).map_err(|error| SpellError::unreadable(&one.dic, &error))?;
        let latin1 = declared_latin1(&aff);
        return Ok((
            decode(aff, latin1, language)?,
            decode(dic, latin1, language)?,
        ));
    }
    if language == BUILT_IN {
        return Ok((BUILT_IN_AFF.to_owned(), BUILT_IN_DIC.to_owned()));
    }
    Err(SpellError::NoDictionary(language.to_owned()))
}

// Whether the `.aff` says its files are ISO 8859-1 or -15 (`SET ISO8859-1`), which older
// dictionaries still are; spellbook reads only UTF-8.
fn declared_latin1(aff: &[u8]) -> bool {
    aff.split(|byte| *byte == b'\n').take(50).any(|line| {
        let line = String::from_utf8_lossy(line);
        let mut parts = line.split_whitespace();
        parts.next() == Some("SET")
            && parts.next().is_some_and(|set| {
                set.eq_ignore_ascii_case("ISO8859-1") || set.eq_ignore_ascii_case("ISO8859-15")
            })
    })
}

fn decode(bytes: Vec<u8>, latin1: bool, language: &str) -> Result<String, SpellError> {
    if latin1 {
        // Each byte is the code point of the same value (exact for -1, close for -15).
        return Ok(bytes.into_iter().map(char::from).collect());
    }
    String::from_utf8(bytes).map_err(|_| SpellError::Encoding(language.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn write_dictionary(folder: &Path, name: &str, aff: &[u8], dic: &[u8]) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(format!("{name}.aff")), aff).unwrap();
        fs::write(folder.join(format!("{name}.dic")), dic).unwrap();
    }

    #[test]
    fn the_locale_picks_its_own_dictionary_first() {
        let available = names(&["de_DE", "en_GB", "en_US"]);
        assert_eq!(best_language(&available, "en_GB.UTF-8"), "en_GB");
        assert_eq!(best_language(&available, "de-DE"), "de_DE");
    }

    #[test]
    fn another_region_of_the_built_in_tongue_takes_the_built_in_dictionary() {
        let available = names(&["en_AU", "en_GB", "en_US"]);
        assert_eq!(best_language(&available, "en_SG.UTF-8"), "en_US");
    }

    #[test]
    fn another_region_of_another_tongue_takes_that_tongue() {
        let available = names(&["de_AT", "en_US"]);
        assert_eq!(best_language(&available, "de_CH"), "de_AT");
        assert_eq!(best_language(&available, "de"), "de_AT");
    }

    #[test]
    fn a_tongue_with_no_dictionary_falls_back_to_the_built_in_one() {
        assert_eq!(best_language(&names(&["en_US"]), "fr_FR"), "en_US");
        assert_eq!(best_language(&names(&["en_US"]), ""), "en_US");
        assert_eq!(best_language(&[], "C"), "en_US");
    }

    #[test]
    fn dictionaries_need_both_files_and_the_first_folder_wins() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let system = dir.path().join("system");
        write_dictionary(&own, "de_DE", b"SET UTF-8\n", b"1\nHaus\n");
        write_dictionary(&system, "de_DE", b"SET UTF-8\n", b"1\nBaum\n");
        write_dictionary(&system, "en-GB", b"SET UTF-8\n", b"1\ncolour\n");
        fs::write(system.join("fr_FR.aff"), "SET UTF-8\n").unwrap();
        let folders = [own.clone(), system, dir.path().join("missing")];

        let all = found(&folders);

        assert_eq!(
            all.iter()
                .map(|one| one.language.as_str())
                .collect::<Vec<_>>(),
            ["de_DE", "en_GB"]
        );
        assert_eq!(all[0].aff, own.join("de_DE.aff"));
        assert_eq!(languages(&folders), ["de_DE", "en_GB", "en_US"]);
    }

    #[test]
    fn the_built_in_dictionary_reads_without_any_folder() {
        let (aff, dic) = read(BUILT_IN, &[]).unwrap();
        assert!(aff.starts_with("SET UTF-8"));
        assert!(dic.lines().count() > 40_000);
    }

    #[test]
    fn a_latin1_dictionary_is_decoded_and_another_encoding_refused() {
        let dir = tempfile::tempdir().unwrap();
        write_dictionary(dir.path(), "fr_FR", b"SET ISO8859-1\n", b"1\ncaf\xe9\n");
        write_dictionary(dir.path(), "ru_RU", b"SET KOI8-R\n", b"1\n\xd0\xd2\n");
        let folders = [dir.path().to_path_buf()];

        let (_, dic) = read("fr_FR", &folders).unwrap();
        assert_eq!(dic, "1\ncafé\n");
        assert!(matches!(
            read("ru_RU", &folders),
            Err(SpellError::Encoding(language)) if language == "ru_RU"
        ));
    }

    #[test]
    fn a_language_with_no_dictionary_is_refused_in_words() {
        let error = read("xx_XX", &[]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "There’s no dictionary for xx_XX on this computer."
        );
    }
}
