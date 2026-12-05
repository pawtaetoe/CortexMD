use std::ops::Range;

const OPEN: &str = "[[";
const CLOSE: &str = "]]";
const FENCE: &str = "```";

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
fn inline_code_ranges(line: &str) -> Vec<Range<usize>> {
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
}
