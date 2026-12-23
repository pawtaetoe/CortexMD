// The words of a line worth checking. Offsets are UTF-16 code units, as Flutter counts
// them, so ranges go straight to the line's text. Left out:
// - Ranges the caller skips (inline code, links, math).
// - Inline code in backticks and `[[wikilinks]]` written out as text.
// - URLs and email addresses.
// - Words with digits or underscores (versions, identifiers).
// - CJK text, which has no spaces between words to check by.

use std::ops::Range;

use unicode_normalization::char::is_combining_mark;

// One word to check: its text and where it stands in the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word<'a> {
    pub text: &'a str,
    pub range: Range<usize>,
}

struct Char {
    byte: usize,
    unit: usize,
    ch: char,
}

pub fn words<'a>(text: &'a str, skip: &[Range<usize>]) -> Vec<Word<'a>> {
    let mut chars = Vec::with_capacity(text.len());
    let mut unit = 0;
    for (byte, ch) in text.char_indices() {
        chars.push(Char { byte, unit, ch });
        unit += ch.len_utf16();
    }
    let mut hidden: Vec<bool> = chars
        .iter()
        .map(|at| skip.iter().any(|range| range.contains(&at.unit)))
        .collect();
    hide_between(&chars, &mut hidden, "`", "`");
    hide_between(&chars, &mut hidden, "[[", "]]");
    hide_addresses(text, &chars, &mut hidden);

    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if hidden[at] || !is_word_char(chars[at].ch) {
            at += 1;
            continue;
        }
        let start = at;
        while at < chars.len() && !hidden[at] && joins_word(&chars, at) {
            at += 1;
        }
        let run = &chars[start..at];
        if run
            .iter()
            .all(|c| c.ch.is_alphabetic() || is_combining_mark(c.ch) || is_apostrophe(c.ch))
        {
            let end_byte = chars.get(at).map_or(text.len(), |c| c.byte);
            let end_unit = chars.get(at).map_or(unit, |c| c.unit);
            out.push(Word {
                text: &text[run[0].byte..end_byte],
                range: run[0].unit..end_unit,
            });
        }
    }
    out
}

// Letters, digits and underscores make a run; digits and underscores keep it from being
// checked.
fn is_word_char(ch: char) -> bool {
    (ch.is_alphanumeric() || ch == '_') && !is_cjk(ch)
}

fn is_apostrophe(ch: char) -> bool {
    ch == '\'' || ch == '\u{2019}'
}

// Whether the char at `at` belongs to the word run:
// - A word char.
// - A combining mark (NFD accents, Indic vowel signs); a run only starts on a word char.
// - An apostrophe between two word chars (`don't`, `it’s`).
fn joins_word(chars: &[Char], at: usize) -> bool {
    let ch = chars[at].ch;
    if is_word_char(ch) || is_combining_mark(ch) {
        return true;
    }
    is_apostrophe(ch)
        && at > 0
        && is_word_char(chars[at - 1].ch)
        && chars.get(at + 1).is_some_and(|next| is_word_char(next.ch))
}

// Han, kana, Hangul, and CJK punctuation and full-width forms.
fn is_cjk(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x11FF
        | 0x2E80..=0x2FDF
        | 0x3000..=0x30FF
        | 0x3130..=0x318F
        | 0x31F0..=0x31FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF
        | 0x20000..=0x2FA1F)
}

// Hides each `open` … `close` span, the markers included; an unclosed `open` hides nothing.
fn hide_between(chars: &[Char], hidden: &mut [bool], open: &str, close: &str) {
    let text: Vec<char> = chars.iter().map(|c| c.ch).collect();
    let open: Vec<char> = open.chars().collect();
    let close: Vec<char> = close.chars().collect();
    let mut at = 0;
    while at + open.len() <= text.len() {
        if text[at..].starts_with(&open) {
            let inner = at + open.len();
            let end = (inner..=text.len().saturating_sub(close.len()))
                .find(|&from| text[from..].starts_with(&close));
            if let Some(end) = end {
                let stop = end + close.len();
                hidden[at..stop].iter_mut().for_each(|one| *one = true);
                at = stop;
                continue;
            }
        }
        at += 1;
    }
}

// Hides each space-separated chunk that is a URL or an email address.
fn hide_addresses(text: &str, chars: &[Char], hidden: &mut [bool]) {
    let mut at = 0;
    while at < chars.len() {
        if chars[at].ch.is_whitespace() {
            at += 1;
            continue;
        }
        let start = at;
        while at < chars.len() && !chars[at].ch.is_whitespace() {
            at += 1;
        }
        let end_byte = chars.get(at).map_or(text.len(), |c| c.byte);
        let chunk = &text[chars[start].byte..end_byte];
        if is_url(chunk) || is_email(chunk) {
            hidden[start..at].iter_mut().for_each(|one| *one = true);
        }
    }
}

fn is_url(chunk: &str) -> bool {
    let lower = chunk
        .trim_start_matches(|ch: char| !ch.is_alphanumeric())
        .to_ascii_lowercase();
    chunk.contains("://") || lower.starts_with("www.") || lower.starts_with("mailto:")
}

// `name@host.tld`: something before the @, and a dot with something on each side after it.
fn is_email(chunk: &str) -> bool {
    let Some((name, host)) = chunk.split_once('@') else {
        return false;
    };
    let host = host.trim_end_matches(|ch: char| !ch.is_alphanumeric());
    !name.is_empty()
        && host
            .split_once('.')
            .is_some_and(|(left, right)| !left.is_empty() && !right.is_empty())
}

// Lists of one range are what a line with one skip or one misspelling gives.
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn texts(text: &str, skip: &[Range<usize>]) -> Vec<String> {
        words(text, skip)
            .into_iter()
            .map(|word| word.text.to_owned())
            .collect()
    }

    #[test]
    fn plain_words_split_on_spaces_punctuation_and_hyphens() {
        assert_eq!(
            texts("Hello, world! Well-known (words).", &[]),
            ["Hello", "world", "Well", "known", "words"]
        );
    }

    #[test]
    fn an_apostrophe_inside_a_word_keeps_it_whole_but_quotes_around_it_do_not() {
        assert_eq!(
            texts("don't it’s 'quoted' rock'n", &[]),
            ["don't", "it’s", "quoted", "rock'n"]
        );
    }

    #[test]
    fn ranges_count_utf16_units_past_wide_characters() {
        let found = words("😀 café naïve", &[]);
        // The emoji is two units, then a space.
        assert_eq!(found[0].range, 3..7);
        assert_eq!(found[1].text, "naïve");
        assert_eq!(found[1].range, 8..13);
    }

    #[test]
    fn combining_marks_stay_in_their_word_like_the_composed_form() {
        // NFD "naïve" and "café", as macOS pastes them.
        let found = words("nai\u{308}ve cafe\u{301}!", &[]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].text, "nai\u{308}ve");
        assert_eq!(found[0].range, 0..6);
        assert_eq!(found[1].text, "cafe\u{301}");
        assert_eq!(found[1].range, 7..12);
        // Devanagari vowel signs and virama: "हिन्दी" is one word.
        assert_eq!(texts("हिन्दी भाषा", &[]), ["हिन्दी", "भाषा"]);
    }

    #[test]
    fn a_combining_mark_with_no_letter_before_it_is_not_a_word() {
        assert_eq!(texts("\u{301}ok \u{301} - \u{308}", &[]), ["ok"]);
    }

    #[test]
    fn words_with_digits_or_underscores_are_left_out() {
        assert_eq!(texts("v2 beta 3rd snake_case 2026 ok", &[]), ["beta", "ok"]);
    }

    #[test]
    fn urls_and_emails_are_left_out_whole() {
        assert_eq!(
            texts(
                "See https://exmaple.com/pth?q=wrod and www.foo.bar, mail ann@exmaple.org.",
                &[]
            ),
            ["See", "and", "mail"]
        );
        assert_eq!(texts("mailto:ann@x.io ok", &[]), ["ok"]);
    }

    #[test]
    fn an_at_sign_without_a_host_is_not_an_email() {
        assert_eq!(
            texts("meet @ noon, @mention", &[]),
            ["meet", "noon", "mention"]
        );
    }

    #[test]
    fn inline_code_and_written_wikilinks_are_left_out() {
        assert_eq!(
            texts("Run `fooo barr` then [[Some Pagge]] now", &[]),
            ["Run", "then", "now"]
        );
    }

    #[test]
    fn an_unclosed_backtick_or_wikilink_hides_nothing() {
        assert_eq!(texts("a `b and [[c", &[]), ["a", "b", "and", "c"]);
    }

    #[test]
    fn skipped_ranges_are_left_out_and_cut_words_at_their_edges() {
        // "brokn" is a link (6..11) and "xyz" inline code (16..19).
        assert_eq!(
            texts("Click brokn and xyz here", &[6..11, 16..19]),
            ["Click", "and", "here"]
        );
        assert_eq!(texts("halfway", &[0..4]), ["way"]);
    }

    #[test]
    fn cjk_text_is_left_out_and_splits_words_around_it() {
        assert_eq!(
            texts("你好 world 日本語のテキスト한국어 end", &[]),
            ["world", "end"]
        );
        assert_eq!(texts("abc中文def", &[]), ["abc", "def"]);
    }

    #[test]
    fn atom_characters_split_words() {
        // U+FFFC stands for an inline atom (a page link, inline math).
        let found = words("see\u{FFFC}more", &[]);
        assert_eq!(found[0].range, 0..3);
        assert_eq!(found[1].range, 4..8);
    }

    #[test]
    fn empty_and_blank_lines_have_no_words() {
        assert!(words("", &[]).is_empty());
        assert!(words("   \t ", &[]).is_empty());
        assert!(words("—…!?", &[]).is_empty());
    }
}
