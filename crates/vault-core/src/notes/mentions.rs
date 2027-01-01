// Unlinked mentions: a page's name written in another page's text without a link to it
// (docs/03 §4, Mentioned In). Matched as whole words in any case, outside code, links,
// URLs and HTML tags.
use std::ops::Range;

use crate::index::code::{code_free_lines, inline_code_ranges};
use crate::index::index_db::is_cjk;
use crate::index::links::line_links;
use crate::notes::review::snippet_without_marks;

// Shortest name looked for; shorter ones match too many ordinary words.
pub const MIN_NAME_CHARS: usize = 3;
// Chars a mention's sentence keeps before and after the name, before an ellipsis.
const LEAD_CHARS: usize = 60;
const TAIL_CHARS: usize = 100;
const URL_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];
// Markers that open a block, left off the front of a sentence.
const BLOCK_MARKERS: [&str; 7] = ["- [ ] ", "- [x] ", "- [X] ", "> ", "- ", "* ", "+ "];

// One mention in a note's body: `start..end` are byte offsets into the body, `line` is
// 1-based in the body, and the sentence holding it is `before`, `name` (as written), `after`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyMention {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub before: String,
    pub name: String,
    pub after: String,
}

// Whether a page's title can name it in other pages' text: not one too short, without letters,
// numbered ("Topic 1") or a single word in lower case, which ordinary text is full of.
pub fn can_be_mentioned(title: &str) -> bool {
    let has_letters = |word: &str| word.chars().any(char::is_alphabetic);
    let words: Vec<&str> = title
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .collect();
    let is_numbered = words.len() == 2 && words.iter().any(|word| !has_letters(word));
    let is_lower_case_word = is_cased_word(title) && !title.chars().any(char::is_uppercase);
    title.trim().chars().count() >= MIN_NAME_CHARS
        && has_letters(title)
        && !is_numbered
        && !is_lower_case_word
}

// The mentions of `name` in `body` that are meant as a name. A single word is one only with the
// title's capitals, and where they don't just open a sentence, line, list item or heading.
pub fn name_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let mut found = body_mentions(body, name);
    if is_cased_word(name) {
        found.retain(|mention| mention.name == name.trim() && !opens_sentence(&mention.before));
    }
    found
}

// A single word with lower case letters. One in capitals, or a script without case, is not.
fn is_cased_word(name: &str) -> bool {
    !name.trim().contains(char::is_whitespace) && name.chars().any(char::is_lowercase)
}

// Whether `before`, a mention's sentence up to it, holds only list markers and other signs.
fn opens_sentence(before: &str) -> bool {
    let lead = before.trim_start_matches(|c: char| !c.is_alphanumeric());
    let after_number = lead
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .strip_prefix(") ");
    let after_tick = lead
        .strip_prefix(['x', 'X'])
        .and_then(|rest| rest.strip_prefix("] "));
    let words = after_number.or(after_tick).unwrap_or(lead);
    !words.contains(char::is_alphanumeric)
}

// Every unlinked mention of `name` in `body`, in order; none for a name too short to look for.
pub fn body_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let name: Vec<char> = name.trim().chars().collect();
    if name.len() < MIN_NAME_CHARS {
        return Vec::new();
    }
    let exact = is_all_caps(&name);
    let mut found = Vec::new();
    let mut counted = (0, 1);
    for (offset, line) in code_free_lines(body) {
        let skipped = skipped_ranges(line);
        let mut from = 0;
        while let Some(range) = next_match(line, from, &name, exact) {
            from = range.end;
            let overlaps = |span: &Range<usize>| span.start < range.end && range.start < span.end;
            if skipped.iter().any(overlaps) {
                continue;
            }
            counted.1 += body[counted.0..offset].matches('\n').count();
            counted.0 = offset;
            let (before, after) = sentence_around(line, &range);
            found.push(BodyMention {
                start: offset + range.start,
                end: offset + range.end,
                line: counted.1,
                before,
                name: line[range.clone()].to_owned(),
                after,
            });
        }
    }
    found
}

// The first whole-word match of `name` in `line` at or after byte `from`, as written when
// `exact`, otherwise in any case.
fn next_match(line: &str, from: usize, name: &[char], exact: bool) -> Option<Range<usize>> {
    let first = name[0];
    for (at, c) in line[from..].char_indices() {
        let at = from + at;
        if !same_letter(c, first, exact) {
            continue;
        }
        let Some(end) = matched_end(line, at, name, exact) else {
            continue;
        };
        let before = line[..at].chars().next_back();
        let after = line[end..].chars().next();
        let starts_word = is_cjk(first) || before.is_none_or(|c| !is_word_char(c));
        let ends_word = is_cjk(name[name.len() - 1]) || after.is_none_or(|c| !is_word_char(c));
        if starts_word && ends_word {
            return Some(at..end);
        }
    }
    None
}

// Where `name` ends when `line` holds it from `at`.
fn matched_end(line: &str, at: usize, name: &[char], exact: bool) -> Option<usize> {
    let mut chars = line[at..].char_indices();
    for want in name {
        let (_, c) = chars.next()?;
        if !same_letter(c, *want, exact) {
            return None;
        }
    }
    Some(chars.next().map_or(line.len(), |(index, _)| at + index))
}

fn same_letter(a: char, b: char, exact: bool) -> bool {
    a == b || (!exact && a.to_lowercase().eq(b.to_lowercase()))
}

// An acronym like "SIT" names itself only in capitals; in lower case it is an ordinary word.
fn is_all_caps(name: &[char]) -> bool {
    name.iter().any(|c| c.is_uppercase()) && !name.iter().any(|c| c.is_lowercase())
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// What in a line is never a mention: inline code, `[[links]]` and embeds, Markdown links
// and images, bare URLs and HTML tags.
fn skipped_ranges(line: &str) -> Vec<Range<usize>> {
    let mut skipped = inline_code_ranges(line);
    skipped.extend(line_links(line).into_iter().map(|link| link.whole));
    skipped.extend(markdown_links(line));
    skipped.extend(urls(line));
    skipped.extend(tags(line));
    skipped
}

// `[text](url)` and `![alt](src)`, from the `[` to the `)`.
fn markdown_links(line: &str) -> Vec<Range<usize>> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(found) = line[from..].find("](") {
        let middle = from + found;
        from = middle + 2;
        let Some(open) = line[..middle].rfind('[') else {
            continue;
        };
        let Some(close) = line[from..].find(')') else {
            break;
        };
        let start = if line[..open].ends_with('!') {
            open - 1
        } else {
            open
        };
        links.push(start..from + close + 1);
        from += close + 1;
    }
    links
}

fn urls(line: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for scheme in URL_SCHEMES {
        for (start, _) in line.match_indices(scheme) {
            let end = line[start..]
                .find(char::is_whitespace)
                .map_or(line.len(), |space| start + space);
            found.push(start..end);
        }
    }
    found
}

// `<tag …>` and `</tag>`: a `<` followed by a letter or `/`, to the next `>`.
fn tags(line: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = line[from..].find('<').map(|at| from + at) {
        from = open + 1;
        let opens_tag = line[from..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        if let (true, Some(close)) = (opens_tag, line[from..].find('>')) {
            found.push(open..from + close + 1);
            from += close + 1;
        }
    }
    found
}

// The sentence holding `range` in `line`, as the text before and after it: from the last
// sentence end before it (or the line's start, past any block marker) to the next one after
// it, cut to LEAD_CHARS before and TAIL_CHARS after with an ellipsis.
fn sentence_around(line: &str, range: &Range<usize>) -> (String, String) {
    let start = sentence_start(&line[..range.start]);
    let lead = &line[start..range.start];
    let lead = BLOCK_MARKERS
        .iter()
        .find_map(|marker| lead.strip_prefix(marker))
        .unwrap_or(lead)
        .trim_start_matches(['#', ' ']);
    let rest = &line[range.end..];
    let tail = &rest[..sentence_end(rest)];
    // Comment tags go before the cuts, so no cut lands in one.
    (
        cut_front(&snippet_without_marks(lead), LEAD_CHARS),
        cut_back(snippet_without_marks(tail).trim_end(), TAIL_CHARS),
    )
}

// Where the sentence ending in `text` starts: after the last `.`, `!` or `?` and a space.
fn sentence_start(text: &str) -> usize {
    let bytes = text.as_bytes();
    (1..bytes.len())
        .rev()
        .find(|&at| bytes[at] == b' ' && matches!(bytes[at - 1], b'.' | b'!' | b'?'))
        .map_or(0, |at| at + 1)
}

// Where the sentence `text` continues ends: after the first `.`, `!` or `?` that ends the
// text or comes before a space.
fn sentence_end(text: &str) -> usize {
    let bytes = text.as_bytes();
    (0..bytes.len())
        .find(|&at| {
            matches!(bytes[at], b'.' | b'!' | b'?') && bytes.get(at + 1).is_none_or(|&b| b == b' ')
        })
        .map_or(text.len(), |at| at + 1)
}

fn cut_front(text: &str, keep: usize) -> String {
    let count = text.chars().count();
    if count <= keep {
        return text.to_owned();
    }
    let kept: String = text.chars().skip(count - keep).collect();
    format!("…{}", kept.trim_start())
}

fn cut_back(text: &str, keep: usize) -> String {
    if text.chars().count() <= keep {
        return text.to_owned();
    }
    let kept: String = text.chars().take(keep).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(body: &str, name: &str) -> Vec<String> {
        body_mentions(body, name)
            .into_iter()
            .map(|mention| mention.name)
            .collect()
    }

    #[test]
    fn whole_words_match_in_any_case() {
        let body =
            "Sync Design is next. Also sync design, SYNC DESIGN! Not syncdesign or sync designs.\n";
        assert_eq!(
            names(body, "sync design"),
            vec!["Sync Design", "sync design", "SYNC DESIGN"]
        );
    }

    #[test]
    fn code_links_urls_and_tags_are_skipped() {
        let body = "`Roadmap` and [[roadmap]] and [[x|Roadmap]] and ![[roadmap#Goals]]
[Roadmap](https://x.y) and https://x.y/roadmap and <a title=\"roadmap\">
```
Roadmap in a fence
```
Plain roadmap here.
";
        let found = body_mentions(body, "Roadmap");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].line, found[0].name.as_str()), (6, "roadmap"));
        assert_eq!(&body[found[0].start..found[0].end], "roadmap");
    }

    #[test]
    fn names_shorter_than_three_chars_are_not_looked_for() {
        assert!(body_mentions("Go is fun. go go.\n", "Go").is_empty());
        assert_eq!(names("The app is fun.\n", "App"), vec!["app"]);
        assert_eq!(
            names("ÜNÏCODE ünïcode\n", "Ünïcode"),
            vec!["ÜNÏCODE", "ünïcode"]
        );
    }

    #[test]
    fn all_caps_names_match_only_in_capitals() {
        let body = "SIT term starts. A sit-down lunch, Sit tight, SIT.\n";
        assert_eq!(names(body, "SIT"), vec!["SIT", "SIT"]);
        assert_eq!(names("CSC1106 and csc1106\n", "CSC1106"), vec!["CSC1106"]);
    }

    #[test]
    fn names_without_letters_match_as_written() {
        assert_eq!(
            names("Due 2026-12 and 2026\n", "2026"),
            vec!["2026", "2026"]
        );
    }

    #[test]
    fn titles_that_ordinary_text_is_full_of_cannot_be_mentioned() {
        for title in [
            "",
            "Go",
            "2025",
            "2026-12",
            "Topic 1",
            "Lecture 3",
            "Week - 2",
            "log",
            "follow-up",
        ] {
            assert!(!can_be_mentioned(title), "{title}");
        }
        for title in [
            "Ada",
            "SIT",
            "CSC1106",
            "Topic One",
            "Lecture 3 notes",
            "sync design",
            "iPhone",
            "同步设计",
        ] {
            assert!(can_be_mentioned(title), "{title}");
        }
    }

    // How many mentions of `name` in `body` are meant as a name.
    fn named(body: &str, name: &str) -> usize {
        name_mentions(body, name).len()
    }

    #[test]
    fn a_single_word_is_a_name_only_with_its_capitals_inside_a_sentence() {
        assert_eq!(named("Fly to Glasgow. On 7/11 Glasgow.\n", "Glasgow"), 2);
        assert_eq!(named("See **Table** and (Table).\n", "Table"), 2);
        assert_eq!(named("The table and the TABLE.\n", "Table"), 0);
        for opening in [
            "Table one.",
            "Done. Table one.",
            "Done! Table one.",
            "- Table",
            "  - Table",
            "- [ ] Table",
            "  - [x] Table",
            "1. Table",
            "2) Table",
            "## Table",
            "> Table",
            "**Table** one",
            "| Table | x |",
        ] {
            assert_eq!(named(opening, "Table"), 0, "{opening}");
        }
    }

    #[test]
    fn capitals_scripts_without_case_and_several_words_are_names_anywhere() {
        assert_eq!(named("SIT starts. SIT, sit, Sit.\n", "SIT"), 2);
        assert_eq!(named("同步设计开始了\n", "同步设计"), 1);
        assert_eq!(named("Sync design. A sync design.\n", "Sync design"), 2);
    }

    #[test]
    fn cjk_names_match_inside_sentences() {
        assert_eq!(
            names("我们讨论同步设计的问题\n", "同步设计"),
            vec!["同步设计"]
        );
    }

    #[test]
    fn the_sentence_runs_between_sentence_ends_past_block_markers() {
        let body = "- [ ] First part. Then call Ada about the plan! Later.\n## Ada notes\n";
        let found = body_mentions(body, "ada");
        let parts: Vec<(&str, &str, &str)> = found
            .iter()
            .map(|m| (m.before.as_str(), m.name.as_str(), m.after.as_str()))
            .collect();
        assert_eq!(
            parts,
            vec![
                ("Then call ", "Ada", " about the plan!"),
                ("", "Ada", " notes")
            ]
        );
    }

    #[test]
    fn sentences_leave_out_comment_tags_and_offsets_keep_to_the_file() {
        let body = "<mark data-c=\"c1\">Ask Ada</mark> about <mark data-c=\"c2\">it</mark>.\n";
        let found = &body_mentions(body, "Ada")[0];
        assert_eq!(found.before, "Ask ");
        assert_eq!(found.after, " about it.");
        assert_eq!(&body[found.start..found.end], "Ada");
    }

    #[test]
    fn long_sentences_are_cut_with_an_ellipsis() {
        let body = format!("{} Ada {}\n", "a".repeat(70), "b".repeat(110));
        let found = &body_mentions(&body, "Ada")[0];
        assert_eq!(found.before, format!("…{} ", "a".repeat(59)));
        assert_eq!(found.after, format!(" {}…", "b".repeat(99)));
    }
}
