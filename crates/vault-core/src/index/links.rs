use std::ops::Range;

const OPEN: &str = "[[";
const CLOSE: &str = "]]";
const FENCE: &str = "```";
// Longest link snippet, in chars, before the ellipses a cut adds.
const SNIPPET_CHARS: usize = 160;
// Chars a cut snippet keeps before its link.
const SNIPPET_LEAD_CHARS: usize = 60;

// A `[[slug#heading|alias]]` link to a note; `target` covers only `slug`.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteLink<'a> {
    pub target: Range<usize>,
    pub slug: &'a str,
}

// Note links outside fenced and inline code, skipping embeds, escapes, `gh:`, and `@space`.
pub fn note_links(text: &str) -> Vec<NoteLink<'_>> {
    let mut links = Vec::new();
    for (offset, line) in code_free_lines(text) {
        let code = inline_code_ranges(line);
        let mut from = 0;
        while let Some(found) = line[from..].find(OPEN) {
            let open = from + found;
            let inner_start = open + OPEN.len();
            let Some(close) = line[inner_start..].find(CLOSE) else {
                break;
            };
            let inner_end = inner_start + close;
            from = inner_end + CLOSE.len();

            let prefixed = matches!(line[..open].chars().last(), Some('\\' | '!'));
            if prefixed || code.iter().any(|span| span.contains(&open)) {
                continue;
            }
            let inner = &line[inner_start..inner_end];
            let raw = &inner[..inner.find(['|', '#']).unwrap_or(inner.len())];
            let slug = raw.trim();
            if slug.is_empty() || slug.starts_with("gh:") || slug.starts_with('@') {
                continue;
            }
            let start = offset + inner_start + (raw.len() - raw.trim_start().len());
            let target = start..start + slug.len();
            links.push(NoteLink {
                slug: &text[target.clone()],
                target,
            });
        }
    }
    links
}

// Replaces every link slug `rename` maps, keeping headings and aliases; `None` if unchanged.
pub fn rewrite_links(text: &str, rename: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut rewritten = String::with_capacity(text.len());
    let mut copied = 0;
    for link in note_links(text) {
        if let Some(new_slug) = rename(link.slug) {
            rewritten.push_str(&text[copied..link.target.start]);
            rewritten.push_str(&new_slug);
            copied = link.target.end;
        }
    }
    if copied == 0 {
        return None;
    }
    rewritten.push_str(&text[copied..]);
    Some(rewritten)
}

// The trimmed line holding the first link to `slug`, matched as the index does (ASCII
// case-insensitively); a long line is cut to SNIPPET_CHARS around the link.
pub fn link_snippet(text: &str, slug: &str) -> Option<String> {
    let at = first_link_at(text, slug)?;
    let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[at..]
        .find('\n')
        .map_or(text.len(), |newline| at + newline);
    let line = text[start..end].trim_end();
    let indent = line.len() - line.trim_start().len();
    let line = line.trim_start();
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= SNIPPET_CHARS {
        return Some(line.to_owned());
    }
    let link_char = line[..at - start - indent].chars().count();
    let from = link_char
        .saturating_sub(SNIPPET_LEAD_CHARS)
        .min(chars.len() - SNIPPET_CHARS);
    let to = from + SNIPPET_CHARS;
    let kept: String = chars[from..to].iter().collect();
    let lead = if from > 0 { "…" } else { "" };
    let tail = if to < chars.len() { "…" } else { "" };
    Some(format!("{lead}{}{tail}", kept.trim()))
}

// The 1-based line of `text` holding the line `link_snippet` shows.
pub fn link_line(text: &str, slug: &str) -> Option<usize> {
    let at = first_link_at(text, slug)?;
    Some(text[..at].matches('\n').count() + 1)
}

// Byte offset of the first link to `slug`, matched as the index does (ASCII case-insensitively).
fn first_link_at(text: &str, slug: &str) -> Option<usize> {
    note_links(text)
        .into_iter()
        .find(|link| link.slug.eq_ignore_ascii_case(slug))
        .map(|link| link.target.start)
}

// Lines outside fenced code blocks, with their byte offset into `text`.
pub fn code_free_lines(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut offset = 0;
    let mut in_fence = false;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        if line.trim_start().starts_with(FENCE) {
            in_fence = !in_fence;
        } else if !in_fence {
            lines.push((offset, line));
        }
        offset += raw.len();
    }
    lines
}

// Byte ranges of paired backtick code spans in one line.
pub(crate) fn inline_code_ranges(line: &str) -> Vec<Range<usize>> {
    let ticks: Vec<usize> = line.match_indices('`').map(|(index, _)| index).collect();
    let (pairs, _) = ticks.as_chunks::<2>();
    pairs.iter().map(|[open, close]| *open..close + 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "See [[a/b]] and [[ a/c#Part|Alias ]].
Skip \\[[escaped]], ![[file.pdf]], [[gh:o/r#1]], [[@team/x]], `[[code]]`.
```
[[fenced]]
```
After [[a/b|again]]
";

    #[test]
    fn finds_note_links_only() {
        let slugs: Vec<&str> = note_links(TEXT).iter().map(|link| link.slug).collect();
        assert_eq!(slugs, vec!["a/b", "a/c", "a/b"]);
    }

    #[test]
    fn rewrites_targets_and_keeps_everything_else() {
        let rewritten =
            rewrite_links(TEXT, |slug| (slug == "a/b").then(|| "z/b".to_owned())).unwrap();
        assert_eq!(
            rewritten,
            TEXT.replace("[[a/b]]", "[[z/b]]")
                .replace("[[a/b|again]]", "[[z/b|again]]"),
        );
        assert_eq!(rewrite_links(TEXT, |_| None), None);
    }

    #[test]
    fn snippets_are_the_trimmed_line_of_the_first_link() {
        let text = "Intro\n  - Plan with [[A/C#Part|Alias]] soon  \r\nSee [[a/b]] too\n";
        assert_eq!(
            link_snippet(text, "a/c").as_deref(),
            Some("- Plan with [[A/C#Part|Alias]] soon"),
        );
        assert_eq!(
            link_snippet(text, "A/B").as_deref(),
            Some("See [[a/b]] too")
        );
    }

    #[test]
    fn link_line_is_the_line_of_the_first_link() {
        let text = "Intro\n  - Plan with [[A/C#Part|Alias]]\nSee [[a/b]] and [[a/c]]\n";
        assert_eq!(link_line(text, "a/c"), Some(2));
        assert_eq!(link_line(text, "A/B"), Some(3));
        assert_eq!(link_line(TEXT, "fenced"), None);
    }

    #[test]
    fn snippets_skip_links_the_index_skips() {
        assert_eq!(link_snippet(TEXT, "code"), None);
        assert_eq!(link_snippet(TEXT, "fenced"), None);
        assert_eq!(link_snippet(TEXT, "a/bc"), None);
    }

    #[test]
    fn long_lines_are_cut_around_the_link() {
        let fits = format!("{}[[x]]", "a".repeat(155));
        assert_eq!(link_snippet(&fits, "x"), Some(fits.clone()));

        let before = "é".repeat(100);
        let after = "b".repeat(100);
        let cut = link_snippet(&format!("{before}[[x]]{after}"), "x").unwrap();
        // Slug at char 102 of 205: chars 42 to 202 are kept.
        assert_eq!(cut, format!("…{}[[x]]{}…", "é".repeat(58), "b".repeat(97)));

        // Slug at char 202 of 205: the last 160 chars are kept.
        let near_end = link_snippet(&format!("{}[[x]]", "b".repeat(200)), "x").unwrap();
        assert_eq!(near_end, format!("…{}[[x]]", "b".repeat(155)));
    }
}
