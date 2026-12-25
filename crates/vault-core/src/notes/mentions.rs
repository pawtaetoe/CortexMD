// Unlinked mentions: a page's name written in another page's text without a link to it
// (docs/03 §4, Mentioned In). Matched as whole words in any case, outside code, links,
// URLs and HTML tags.
use std::collections::VecDeque;
use std::ops::Range;

use crate::index::code::{code_free_lines, inline_code_ranges};
use crate::index::index_db::is_cjk;
use crate::index::links::line_links;

// Shortest name looked for; shorter ones match too many ordinary words.
pub const MIN_NAME_CHARS: usize = 3;
// Chars a mention's sentence keeps before and after the name, before an ellipsis.
const LEAD_CHARS: usize = 60;
const TAIL_CHARS: usize = 100;
const URL_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];
// Markers that open a block, left off the front of a sentence.
const BLOCK_MARKERS: [&str; 7] = ["- [ ] ", "- [x] ", "- [X] ", "> ", "- ", "* ", "+ "];

// Where one mention in a note's body is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyMention {
    pub start: usize,
    pub end: usize,
}

// The line a mention is on, 1-based in the body, and its sentence: the text before it, the name
// as written, and the text after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionSentence {
    pub line: usize,
    pub before: String,
    pub name: String,
    pub after: String,
}

impl BodyMention {
    pub fn name<'a>(&self, body: &'a str) -> &'a str {
        &body[self.start..self.end]
    }

    pub fn sentence(&self, body: &str) -> MentionSentence {
        let start = body[..self.start].rfind('\n').map_or(0, |at| at + 1);
        let end = body[self.end..].find('\n');
        let end = end.map_or(body.len(), |at| self.end + at);
        let line = body[start..end].trim_end_matches('\r');
        let (before, after) = sentence_around(line, &(self.start - start..self.end - start));
        MentionSentence {
            line: body[..start].matches('\n').count() + 1,
            before,
            name: self.name(body).to_owned(),
            after,
        }
    }
}

// Every unlinked mention of `name` in `body`, in order; none for a name too short to look for.
pub fn body_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let Some(name) = Name::new(name) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (offset, line) in code_free_lines(body) {
        let matches = name.matches(line);
        if matches.is_empty() {
            continue;
        }
        let mut skipped = skipped_ranges(line).into_iter().peekable();
        for range in matches {
            while skipped.next_if(|span| span.end <= range.start).is_some() {}
            if skipped.peek().is_none_or(|span| span.start >= range.end) {
                found.push(BodyMention {
                    start: offset + range.start,
                    end: offset + range.end,
                });
            }
        }
    }
    found
}

// A name to look for, in time that grows with the text alone, however it repeats itself.
struct Name {
    chars: Vec<char>,
    // For its first 1, 2, ... characters, how many of the last of them it starts with too.
    repeats: Vec<usize>,
    // Matched as written, not in any case.
    exact: bool,
}

impl Name {
    fn new(name: &str) -> Option<Self> {
        let chars: Vec<char> = name.trim().chars().collect();
        if chars.len() < MIN_NAME_CHARS {
            return None;
        }
        let mut name = Self {
            exact: is_all_caps(&chars),
            repeats: vec![0],
            chars,
        };
        for at in 1..name.chars.len() {
            let held = name.held(name.repeats[at - 1], name.chars[at]);
            name.repeats.push(held);
        }
        Some(name)
    }

    // How much of the name a text ends with, `c` its last and `held` that before it.
    fn held(&self, mut held: usize, c: char) -> usize {
        loop {
            let next = self.chars.get(held);
            if next.is_some_and(|next| same_letter(c, *next, self.exact)) {
                return held + 1;
            }
            if held == 0 {
                return 0;
            }
            held = self.repeats[held - 1];
        }
    }

    // Its whole-word matches in `line`, none over another.
    fn matches(&self, line: &str) -> Vec<Range<usize>> {
        let (first, last) = (self.chars[0], self.chars[self.chars.len() - 1]);
        let (starts_alone, ends_alone) = (is_cjk(first), is_cjk(last));
        let mut found: Vec<Range<usize>> = Vec::new();
        // Where each of the last characters starts, and whether it goes on with a word.
        let mut starts = VecDeque::with_capacity(self.chars.len());
        let (mut held, mut in_word) = (0, false);
        let mut chars = line.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            if starts.len() == self.chars.len() {
                starts.pop_front();
            }
            starts.push_back((at, in_word));
            in_word = is_word_char(c);
            held = self.held(held, c);
            if held < self.chars.len() {
                continue;
            }
            let next = chars.peek();
            let end = next.map_or(line.len(), |(at, _)| *at);
            let (start, goes_on) = starts[0];
            let is_word = (starts_alone || !goes_on)
                && (ends_alone || next.is_none_or(|(_, c)| !is_word_char(*c)));
            if is_word && found.last().is_none_or(|last| last.end <= start) {
                found.push(start..end);
            }
        }
        found
    }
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
// and images, bare URLs and HTML tags. In order, none over another.
fn skipped_ranges(line: &str) -> Vec<Range<usize>> {
    let mut found = inline_code_ranges(line);
    found.extend(line_links(line).into_iter().map(|link| link.whole));
    found.extend(markdown_links(line));
    found.extend(urls(line));
    found.extend(tags(line));
    found.sort_by_key(|span| span.start);
    let mut skipped: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for span in found {
        match skipped.last_mut().filter(|last| span.start < last.end) {
            Some(last) => last.end = last.end.max(span.end),
            None => skipped.push(span),
        }
    }
    skipped
}

// `[text](url)` and `![alt](src)`, from the `[` to the `)`.
fn markdown_links(line: &str) -> Vec<Range<usize>> {
    let mut links = Vec::new();
    // The last `[` before the text looked at.
    let (mut open, mut looked) = (None, 0);
    let mut from = 0;
    while let Some(found) = line[from..].find("](") {
        let middle = from + found;
        from = middle + 2;
        open = line[looked..middle]
            .rfind('[')
            .map(|at| looked + at)
            .or(open);
        looked = middle;
        let Some(open) = open else {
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
        let mut end = 0;
        for (start, _) in line.match_indices(scheme) {
            // Those in one address end with it.
            if start < end {
                continue;
            }
            end = line[start..]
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
        if !line[from..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
            continue;
        }
        let Some(close) = line[from..].find('>') else {
            break;
        };
        found.push(open..from + close + 1);
        from += close + 1;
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
    (
        cut_front(lead, LEAD_CHARS),
        cut_back(tail.trim_end(), TAIL_CHARS),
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
            .map(|mention| mention.name(body).to_owned())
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
        assert_eq!(found[0].sentence(body).line, 6);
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
    fn cjk_names_match_inside_sentences() {
        assert_eq!(
            names("我们讨论同步设计的问题\n", "同步设计"),
            vec!["同步设计"]
        );
    }

    #[test]
    fn the_sentence_runs_between_sentence_ends_past_block_markers() {
        let body = "- [ ] First part. Then call Ada about the plan! Later.\n## Ada notes\n";
        let found: Vec<MentionSentence> = body_mentions(body, "ada")
            .iter()
            .map(|mention| mention.sentence(body))
            .collect();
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
    fn long_sentences_are_cut_with_an_ellipsis() {
        let body = format!("{} Ada {}\n", "a".repeat(70), "b".repeat(110));
        let found = body_mentions(&body, "Ada")[0].sentence(&body);
        assert_eq!(found.before, format!("…{} ", "a".repeat(59)));
        assert_eq!(found.after, format!(" {}…", "b".repeat(99)));
    }
}
