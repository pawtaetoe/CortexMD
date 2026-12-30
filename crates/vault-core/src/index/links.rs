use std::ops::Range;

use crate::index::code::{
    Wikilinks, code_free_lines, ends_in_code, inline_code_ranges, paragraphs, plain_code_ranges,
};
use crate::notes::gh_ref::{GH_SCHEME, IssueRef};
use crate::notes::review::snippet_without_marks;

const OPEN: &str = "[[";
const CLOSE: &str = "]]";
// Starts a link into a space, `[[@space/path]]` (docs/06 §5).
const SPACE_SCHEME: char = '@';
// Longest link snippet, in chars, before the ellipses a cut adds.
const SNIPPET_CHARS: usize = 160;
// Chars a cut snippet keeps before its link.
const SNIPPET_LEAD_CHARS: usize = 60;
// Longest extension a stored file's name has (`.drawio` and shorter).
const MAX_EXTENSION_CHARS: usize = 8;

// A `[[slug#heading|alias]]` link to a note; `target` covers only `slug`.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteLink<'a> {
    pub target: Range<usize>,
    pub slug: &'a str,
}

// A `[[gh:owner/repo#n|alias]]` reference; `target` covers only `owner/repo#n`.
#[derive(Debug, PartialEq, Eq)]
pub struct GhLink {
    pub target: Range<usize>,
    pub issue: IssueRef,
}

// A `[[@space/path#heading|alias]]` link into a space (docs/06 §5); `target` covers only
// `path`, and `space` is the space's slug.
#[derive(Debug, PartialEq, Eq)]
pub struct SpaceLink<'a> {
    pub target: Range<usize>,
    pub space: &'a str,
    pub path: &'a str,
}

// Note links outside fenced and inline code, skipping file embeds, escapes, `gh:`, and
// `@space`. A page embed (`![[page#Heading]]`) links to its page, so moves rewrite it too.
pub fn note_links(text: &str) -> Vec<NoteLink<'_>> {
    let mut links = Vec::new();
    for (inner, embedded) in wikilink_inners(text) {
        let inner_text = &text[inner.clone()];
        if embedded && embeds_file(inner_text) {
            continue;
        }
        let raw = &inner_text[..inner_text.find(['|', '#']).unwrap_or(inner_text.len())];
        let slug = raw.trim();
        if slug.is_empty() || slug.starts_with(GH_SCHEME) || slug.starts_with(SPACE_SCHEME) {
            continue;
        }
        let start = inner.start + (raw.len() - raw.trim_start().len());
        let target = start..start + slug.len();
        links.push(NoteLink {
            slug: &text[target.clone()],
            target,
        });
    }
    links
}

// `[[gh:…]]` references to issues, where note links are found; malformed ones are skipped.
pub fn gh_links(text: &str) -> Vec<GhLink> {
    let mut links = Vec::new();
    if !text.contains(GH_SCHEME) {
        return links;
    }
    for inner in plain_wikilink_inners(text) {
        let inner_text = &text[inner.clone()];
        let raw = &inner_text[..inner_text.find('|').unwrap_or(inner_text.len())];
        let Some(reference) = raw.trim().strip_prefix(GH_SCHEME) else {
            continue;
        };
        let Some(issue) = IssueRef::parse(reference) else {
            continue;
        };
        let start = inner.start + (raw.len() - raw.trim_start().len()) + GH_SCHEME.len();
        links.push(GhLink {
            target: start..start + reference.len(),
            issue,
        });
    }
    links
}

// `[[@space/path]]` links, where note links are found; one without a valid space slug or a
// path is skipped.
pub fn space_links(text: &str) -> Vec<SpaceLink<'_>> {
    let mut links = Vec::new();
    if !text.contains(SPACE_SCHEME) {
        return links;
    }
    for inner in plain_wikilink_inners(text) {
        let inner_text = &text[inner.clone()];
        let raw = &inner_text[..inner_text.find(['|', '#']).unwrap_or(inner_text.len())];
        let Some(rest) = raw.trim().strip_prefix(SPACE_SCHEME) else {
            continue;
        };
        let Some((space, path)) = rest.split_once('/') else {
            continue;
        };
        if !is_space_slug(space) || path.is_empty() {
            continue;
        }
        let space_start = inner.start + (raw.len() - raw.trim_start().len()) + 1;
        let start = space_start + space.len() + 1;
        let target = start..start + path.len();
        links.push(SpaceLink {
            space: &text[space_start..space_start + space.len()],
            path: &text[target.clone()],
            target,
        });
    }
    links
}

// Whether `slug` can name a space: lowercase letters, digits and inner single dashes.
fn is_space_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !slug.starts_with('-')
        && !slug.ends_with('-')
}

// Replaces the path of every `[[@space/...]]` link `rename` maps, keeping headings and
// aliases; `None` if unchanged.
pub fn rewrite_space_links(
    text: &str,
    space: &str,
    rename: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let targets = space_links(text)
        .into_iter()
        .filter(|link| link.space == space)
        .filter_map(|link| Some((link.target.clone(), rename(link.path)?)));
    splice(text, targets)
}

// Makes every `[[@space/...]]` link `rename` maps a plain link to where it maps, keeping
// headings and aliases; `None` if unchanged.
pub fn plain_space_links(
    text: &str,
    space: &str,
    rename: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    // `@` and `/` around the slug go too.
    let prefix = space.len() + 2;
    let targets = space_links(text)
        .into_iter()
        .filter(|link| link.space == space)
        .filter_map(|link| {
            Some((
                link.target.start - prefix..link.target.end,
                rename(link.path)?,
            ))
        });
    splice(text, targets)
}

// Replaces every link slug `rename` maps, keeping headings and aliases; `None` if unchanged.
pub fn rewrite_links(text: &str, rename: impl Fn(&str) -> Option<String>) -> Option<String> {
    let targets = note_links(text)
        .into_iter()
        .filter_map(|link| Some((link.target.clone(), rename(link.slug)?)));
    splice(text, targets)
}

// Points every `[[gh:old]]` at `new`, keeping aliases; `None` if none links to `old`.
pub fn rewrite_gh_links(text: &str, old: &IssueRef, new: &IssueRef) -> Option<String> {
    let targets = gh_links(text)
        .into_iter()
        .filter(|link| link.issue == *old)
        .map(|link| (link.target, new.to_string()));
    splice(text, targets)
}

// `text` with each range, in order, replaced; `None` if there are none. A name's backtick, come
// or gone, can pair those of the text anew and make code of a link, which shows it to guests: then
// those that open no code are escaped, which reads the same, and if need be those that open
// code only some readers see.
fn splice(text: &str, targets: impl Iterator<Item = (Range<usize>, String)>) -> Option<String> {
    let targets: Vec<(Range<usize>, String)> = targets.collect();
    if targets.is_empty() {
        return None;
    }
    let rewritten = replaced(text, &targets);
    let in_name = |(range, name): &(Range<usize>, String)| {
        name.contains('`') || text[range.clone()].contains('`')
    };
    if !targets.iter().any(in_name) || !loses_links(text, &rewritten) {
        return Some(rewritten);
    }
    let escaped = |split_code: bool| {
        let escapes = lone_backticks(text, split_code)
            .into_iter()
            .map(|at| (at..at, "\\".to_owned()));
        let mut edits: Vec<_> = targets.iter().cloned().chain(escapes).collect();
        edits.sort_by_key(|(range, _)| range.start);
        replaced(text, &edits)
    };
    let lone = escaped(false);
    Some(match loses_links(text, &lone) {
        true => escaped(true),
        false => lone,
    })
}

fn replaced(text: &str, targets: &[(Range<usize>, String)]) -> String {
    let mut rewritten = String::with_capacity(text.len());
    let mut copied = 0;
    for (target, replacement) in targets {
        rewritten.push_str(&text[copied..target.start]);
        rewritten.push_str(replacement);
        copied = target.end;
    }
    rewritten.push_str(&text[copied..]);
    rewritten
}

fn loses_links(before: &str, after: &str) -> bool {
    wikilink_inners(after).len() < wikilink_inners(before).len()
}

// Where `text` has backticks outside code and links; `split_code`, also those of code that not
// every reader takes for code: across lines, or with what is a link to some.
fn lone_backticks(text: &str, split_code: bool) -> Vec<usize> {
    let linked: Vec<usize> = match split_code {
        true => wikilink_inners(text)
            .into_iter()
            .map(|(inner, _)| inner.start)
            .collect(),
        false => Vec::new(),
    };
    let lines = code_free_lines(text);
    let mut found = Vec::new();
    for paragraph in paragraphs(text, &lines) {
        let part = &text[paragraph.clone()];
        let is_split = |span: &Range<usize>| {
            let [start, end] = [span.start, span.end].map(|at| paragraph.start + at);
            let next = linked.partition_point(|link| *link < start);
            split_code
                && (part[span.clone()].contains('\n')
                    || linked.get(next).is_some_and(|link| *link < end))
        };
        let mut code = inline_code_ranges(part)
            .into_iter()
            .filter(|span| !is_split(span))
            .peekable();
        let mut links = Wikilinks::new(part);
        let mut at = 0;
        while let Some(next) = part[at..].find(['`', '\\', '[']) {
            at += next;
            while code.next_if(|span| span.end <= at).is_some() {}
            if let Some(span) = code.peek().filter(|span| span.contains(&at)) {
                at = span.end;
                continue;
            }
            match part.as_bytes()[at] {
                b'`' => found.push(paragraph.start + at),
                b'\\' => at += 1,
                _ => at = links.close(at).unwrap_or(at),
            }
            at += part[at..].chars().next().map_or(0, char::len_utf8);
        }
    }
    found
}

// Whether an embed's target names a stored file (`9f86d081884c.pdf|Report.pdf`) rather than
// a page: one plain file name with a short extension, and no `#heading`.
pub fn embeds_file(target: &str) -> bool {
    let name = target.split('|').next().unwrap_or_default().trim();
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && !name.contains(['/', '#'])
        && (1..=MAX_EXTENSION_CHARS).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && !extension.eq_ignore_ascii_case("md")
}

// The page and heading a page embed names: `projects/sync#Goals|Shown` gives
// `("projects/sync", Some("Goals"))`. None for a file embed or an empty page name.
pub fn embedded_page(target: &str) -> Option<(&str, Option<&str>)> {
    if embeds_file(target) {
        return None;
    }
    let target = target.split('|').next().unwrap_or_default();
    let (slug, heading) = match target.split_once('#') {
        Some((slug, heading)) => (slug.trim(), Some(heading.trim()).filter(|h| !h.is_empty())),
        None => (target.trim(), None),
    };
    (!slug.is_empty()).then_some((slug, heading))
}

// A `[[…]]` in one line, not escaped: `inner` sits between the brackets, `whole` covers them
// and an embed's `!`.
pub(crate) struct LineLink {
    pub inner: Range<usize>,
    pub whole: Range<usize>,
    pub embedded: bool,
    // Whether every reader has it inside inline code, where it links nothing.
    pub in_code: bool,
}

impl LineLink {
    // The link where its text starts at `offset` in a longer one.
    pub fn at(self, offset: usize) -> Self {
        let place = |range: Range<usize>| offset + range.start..offset + range.end;
        Self {
            inner: place(self.inner),
            whole: place(self.whole),
            ..self
        }
    }
}

// The links and embeds of one line, outside its inline code, in order.
pub(crate) fn line_links(line: &str) -> Vec<LineLink> {
    let mut links = every_line_link(line);
    links.retain(|link| !link.in_code);
    links
}

// As `line_links`, with those in inline code.
pub(crate) fn every_line_link(line: &str) -> Vec<LineLink> {
    // Spans and links both come in order, so each span is passed once.
    let mut readings = [inline_code_ranges, plain_code_ranges]
        .map(|code_ranges| code_ranges(line).into_iter().peekable());
    let mut wikilinks = Wikilinks::new(line);
    let mut links = Vec::new();
    let (mut from, mut close) = (0, 0);
    while let Some(found) = line[from..].find(OPEN) {
        let open = from + found;
        let inner_start = open + OPEN.len();
        if close < inner_start {
            let Some(found) = line[inner_start..].find(CLOSE) else {
                break;
            };
            close = inner_start + found;
        }
        // Brackets that make no link leave the next ones to.
        let inner_end = match wikilinks.close(open) {
            Some(end) => end,
            None if line[inner_start..close].contains(OPEN) => {
                from = open + 1;
                continue;
            }
            None => close,
        };
        // Code that ends inside the brackets makes no link of them, once every reader has it so.
        let in_code = readings.each_mut().map(|code| {
            while code.next_if(|span| span.end <= open).is_some() {}
            let span = code.peek().filter(|span| span.contains(&open));
            span.map(|span| span.end >= inner_end + CLOSE.len())
        });
        if in_code.contains(&Some(false)) && !in_code.contains(&None) {
            from = open + 1;
            continue;
        }
        from = inner_end + CLOSE.len();
        let before = &line[..open];
        // A backslash that is escaped itself escapes nothing.
        if (before.len() - before.trim_end_matches('\\').len()) % 2 == 1 {
            from = open + 1;
            continue;
        }
        let embedded = before.ends_with('!');
        let start = if embedded { open - 1 } else { open };
        links.push(LineLink {
            inner: inner_start..inner_end,
            whole: start..from,
            embedded,
            in_code: !in_code.contains(&None),
        });
    }
    links
}

// Byte ranges of what sits between `[[` and `]]`, outside fenced and inline code, leaving
// out escaped `\[[`; `true` marks an embed's `![[`.
pub(crate) fn wikilink_inners(text: &str) -> Vec<(Range<usize>, bool)> {
    text_links(text)
        .into_iter()
        .filter(|link| !link.in_code)
        .map(|link| (link.inner, link.embedded))
        .collect()
}

// Every link of `text` outside fenced code, placed in `text`. One is in inline code only when
// its line and its paragraph both say so, to every reader.
fn text_links(text: &str) -> Vec<LineLink> {
    if !text.contains(OPEN) {
        return Vec::new();
    }
    let lines = code_free_lines(text);
    // Only code around a link counts.
    let mut paragraphs = match text.contains('`') {
        true => paragraphs(text, &lines),
        false => Vec::new(),
    };
    paragraphs.retain(|paragraph| text[paragraph.clone()].contains(OPEN));
    let mut readings = [inline_code_ranges, plain_code_ranges].map(|code_ranges| {
        paragraphs
            .iter()
            .flat_map(move |paragraph| {
                let start = paragraph.start;
                code_ranges(&text[paragraph.clone()])
                    .into_iter()
                    .map(move |span| start + span.start..start + span.end)
            })
            .peekable()
    });
    let mut links = Vec::new();
    for (offset, line) in lines {
        for link in every_line_link(line) {
            let mut link = link.at(offset);
            let start = link.inner.start;
            for code in &mut readings {
                while code.next_if(|span| span.end <= start).is_some() {}
                link.in_code &= code.peek().is_some_and(|span| span.contains(&start));
            }
            links.push(link);
        }
    }
    links
}

// The links of a note's frontmatter and the body after it, those in inline code too. The
// index reads the body alone, so a code fence in the frontmatter hides nothing below it; a
// link that only shows when they are read together counts too.
pub(crate) fn note_line_links(frontmatter: &str, body: &str) -> Vec<LineLink> {
    let mut links = text_links(&[frontmatter, body].concat());
    if ends_in_code(frontmatter) {
        let start = frontmatter.len();
        links.extend(text_links(body).into_iter().map(|link| link.at(start)));
        links.sort_by_key(|link| (link.inner.start, link.in_code));
        links.dedup_by_key(|link| link.inner.start);
    }
    links
}

// As `wikilink_inners`, leaving out embeds.
fn plain_wikilink_inners(text: &str) -> impl Iterator<Item = Range<usize>> {
    wikilink_inners(text)
        .into_iter()
        .filter_map(|(inner, embedded)| (!embedded).then_some(inner))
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
    // Comment tags go before the cut, so it counts the words shown.
    let link_char = snippet_without_marks(&line[..at - start - indent])
        .chars()
        .count();
    let line = snippet_without_marks(line);
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= SNIPPET_CHARS {
        return Some(line);
    }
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

    // Texts the editors save in another form, from the codecs' shared cases.
    #[test]
    fn links_stay_links_once_an_editor_saved_them() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../src/editor/__tests__/keptText.json"
        ))
        .unwrap();
        for case in &cases {
            let links = |key: &str| -> Vec<String> {
                let text = case[key].as_str().unwrap();
                let places = wikilink_inners(text).into_iter();
                places.map(|(place, _)| text[place].to_owned()).collect()
            };
            assert_eq!(links("saved"), links("markdown"), "{}", case["name"]);
        }
    }

    #[test]
    fn page_embeds_link_to_their_page_and_file_embeds_do_not() {
        let text = "![[a/b#Part]]\n![[notes]]\n![[9f86d081884c.pdf|Report.pdf]]\n![[photo.PNG]]\n";
        let slugs: Vec<&str> = note_links(text).iter().map(|link| link.slug).collect();
        assert_eq!(slugs, vec!["a/b", "notes"]);
        let moved = rewrite_links(text, |slug| (slug == "a/b").then(|| "z/b".to_owned()));
        assert_eq!(
            moved.unwrap(),
            text.replace("![[a/b#Part]]", "![[z/b#Part]]")
        );
    }

    #[test]
    fn an_embed_names_a_file_by_a_plain_name_with_a_short_extension() {
        for file in [
            "9f86d081884c.pdf",
            "9f86d081884c-2.png|Pic",
            "Board deck.pptx",
        ] {
            assert!(embeds_file(file), "{file}");
        }
        for page in [
            "notes",
            "a/b.pdf",
            "plan.md",
            "plan#Goals.pdf",
            ".hidden",
            "v2.long-name",
        ] {
            assert!(!embeds_file(page), "{page}");
        }
    }

    #[test]
    fn a_page_embed_names_its_page_and_heading() {
        assert_eq!(
            embedded_page("a/b#Goals|Shown"),
            Some(("a/b", Some("Goals")))
        );
        assert_eq!(embedded_page(" notes # "), Some(("notes", None)));
        assert_eq!(embedded_page("9f86d081884c.png"), None);
        assert_eq!(embedded_page("#Goals"), None);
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
    fn finds_gh_refs_outside_code_only() {
        let text = "- [[gh:o/r#1]] and [[ gh:O/R#2 |Two]] and [[o/r]]
Skip \\[[gh:o/r#3]], ![[gh:o/r#4]], `[[gh:o/r#5]]`, [[gh:o/r]], [[gh:o/r#6#x]].
```
[[gh:o/r#7]]
```
";
        let found: Vec<(String, &str)> = gh_links(text)
            .into_iter()
            .map(|link| (link.issue.to_string(), &text[link.target]))
            .collect();
        assert_eq!(
            found,
            vec![("o/r#1".to_owned(), "o/r#1"), ("O/R#2".to_owned(), "O/R#2"),],
        );
    }

    #[test]
    fn rewrites_gh_refs_to_one_issue_and_keeps_aliases() {
        let old = IssueRef::parse("o/r#local-0f8fad5b-d9cb-469f-a165-70867728950e").unwrap();
        let new = IssueRef::parse("o/r#12").unwrap();
        let text = format!(
            "- [[gh:{old}]]\nSee [[gh:O/R#{}|the task]] and [[gh:o/r#1]].\n`[[gh:{old}]]`\n",
            old.number,
        );
        assert_eq!(
            rewrite_gh_links(&text, &old, &new).unwrap(),
            format!(
                "- [[gh:o/r#12]]\nSee [[gh:o/r#12|the task]] and [[gh:o/r#1]].\n`[[gh:{old}]]`\n"
            ),
        );
        assert_eq!(rewrite_gh_links("[[gh:o/r#1]]", &old, &new), None);
    }

    #[test]
    fn finds_space_links_outside_code_only() {
        let text = "- [[@team/projects/x]] and [[ @team-2/a/b#Part | B ]]
Skip [[@team]], [[@/x]], [[@Team/x]], [[@-t/x]], [[@team/]], `[[@team/c]]`, \\[[@team/d]].
```
[[@team/e]]
```
";
        let found: Vec<(&str, &str, &str)> = space_links(text)
            .into_iter()
            .map(|link| (link.space, link.path, &text[link.target]))
            .collect();
        assert_eq!(
            found,
            vec![
                ("team", "projects/x", "projects/x"),
                ("team-2", "a/b", "a/b"),
            ],
        );
    }

    #[test]
    fn rewrites_one_spaces_links_and_keeps_headings_and_aliases() {
        let text = "[[@team/a]] [[@team/a#H|A]] [[@other/a]] [[a]] [[@team/b]]\n";
        let rewritten =
            rewrite_space_links(text, "team", |path| (path == "a").then(|| "z/a".to_owned()));
        assert_eq!(
            rewritten.as_deref(),
            Some("[[@team/z/a]] [[@team/z/a#H|A]] [[@other/a]] [[a]] [[@team/b]]\n"),
        );
        assert_eq!(
            rewrite_space_links(text, "none", |_| Some("x".to_owned())),
            None
        );
    }

    #[test]
    fn makes_one_spaces_links_plain_and_keeps_headings_and_aliases() {
        let text = "[[@team/a]] [[ @team/a/b#H|A]] [[@other/a]] [[a]] `[[@team/a]]`\n";
        let rewritten = plain_space_links(text, "team", |path| Some(format!("team/{path}")));
        assert_eq!(
            rewritten.as_deref(),
            Some("[[team/a]] [[ team/a/b#H|A]] [[@other/a]] [[a]] `[[@team/a]]`\n"),
        );
        assert_eq!(
            plain_space_links(text, "none", |_| Some("x".to_owned())),
            None
        );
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

    #[test]
    fn snippets_leave_out_comment_tags() {
        let text = "The <mark data-c=\"c1\">old way</mark> of [[x]] here.";
        assert_eq!(
            link_snippet(text, "x").as_deref(),
            Some("The old way of [[x]] here."),
        );
        // Tags don't count towards the length a line is cut at.
        let fits = format!("<mark data-c=\"c1\">{}</mark>[[x]]", "a".repeat(155));
        assert_eq!(
            link_snippet(&fits, "x"),
            Some(format!("{}[[x]]", "a".repeat(155))),
        );
    }

    // Checking every link against every code span took minutes on such a page.
    #[test]
    fn a_long_line_of_links_and_backticks_is_read_quickly() {
        let started = std::time::Instant::now();
        // Links are outside code and inside it by turns.
        let links = line_links(&"[[a]]`".repeat(200_000));
        assert_eq!(links.len(), 100_000);
        assert_eq!(links[1].inner, 14..15);
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    // The links of `text` in code or not, by what is in their brackets.
    fn links_by_code(text: &str) -> (Vec<&str>, Vec<&str>) {
        let links = note_line_links("", text);
        let of = |in_code: bool| {
            links
                .iter()
                .filter(|link| link.in_code == in_code)
                .map(|link| &text[link.inner.clone()])
                .collect()
        };
        (of(false), of(true))
    }

    #[test]
    fn a_link_next_to_misleading_backticks_is_still_a_link() {
        for text in [
            "It\\`s [[x]] isn\\`t",
            "`` a ` b `` [[x]] `c`",
            "a ``` b ` [[x]] ``",
            "a ` b\n\n[[x]] ` c",
            "\\\\[[x]]",
            "````\n```\n````\n[[x]]\n```\n```",
            "~~~\n```\n~~~\n[[x]]",
            "```\n~~~\n```\n[[x]]",
            "```a``` b\n[[x]]",
            "- ```\n  a\n  ```\n- [[x]]",
            "> ```\n> a\n\n[[x]]",
            "- ```\n  a\n\n[[x]]",
            "<!--\n```\n-->\n[[x]]",
        ] {
            assert_eq!(links_by_code(text), (vec!["x"], vec![]), "{text}");
        }
    }

    // Readers without wikilinks pair the alias's backtick with the next.
    #[test]
    fn a_link_only_some_readers_have_in_code_is_a_link() {
        let text = "[[a|b ` c]] ` [[x]] `";
        assert_eq!(links_by_code(text), (vec!["a|b ` c", "x"], vec![]));
    }

    #[test]
    fn a_link_in_code_is_none() {
        for text in ["`[[x]]`", "`` ` [[x]] ``", "a `b [[x]] c` d", "\\\\`[[x]]`"] {
            assert_eq!(links_by_code(text), (vec![], vec!["x"]), "{text}");
        }
        for text in [
            "```\n[[x]]\n```",
            "````\n```\n[[x]]\n````",
            "~~~ md\n[[x]]\n```\n[[x]]\n~~~",
            "```\n[[x]]",
            "> ```\n> [[x]]\n> ```",
            "- ```\n  [[x]]\n  ```",
            "1. - ~~~\n     [[x]]\n     ~~~",
        ] {
            assert_eq!(links_by_code(text), (vec![], vec![]), "{text}");
        }
    }

    #[test]
    fn a_rename_follows_links_the_editor_shows() {
        let text = "It\\`s [[a/b]] isn\\`t\n\n````\n```\n[[a/b]]\n````\n\nAlso [[a/b|again]]\n";
        let moved = rewrite_links(text, |slug| (slug == "a/b").then(|| "z/b".to_owned()));
        assert_eq!(
            moved.unwrap(),
            "It\\`s [[z/b]] isn\\`t\n\n````\n```\n[[a/b]]\n````\n\nAlso [[z/b|again]]\n",
        );
    }

    // The backtick of the new name would pair with the first, around the link between.
    #[test]
    fn a_name_with_a_backtick_makes_no_code_of_a_link() {
        let name = |slug: &str| (slug == "a/b").then(|| "a/it`s".to_owned());
        for (text, renamed) in [
            ("Is ` [[x]] [[a/b]]\n", "Is \\` [[x]] [[a/it`s]]\n"),
            (
                "`c` is `` \\` [[a/b|b]]\n[[a/b]]\n",
                "`c` is `` \\` [[a/it`s|b]]\n[[a/it`s]]\n",
            ),
            (
                "`c\n` [[a/b]] and [[x]]\n",
                "\\`c\n\\` [[a/it`s]] and [[x]]\n",
            ),
            (
                "`See [[a/b]]\n`See [[a/b]]\n",
                "\\`See [[a/it`s]]\n\\`See [[a/it`s]]\n",
            ),
        ] {
            assert_eq!(rewrite_links(text, name).unwrap(), renamed);
            assert_eq!(note_links(renamed).len(), 2);
        }
    }

    // The old name's backtick kept the two before the links from pairing.
    #[test]
    fn a_name_that_loses_its_backtick_makes_no_code_of_a_link() {
        let name = |slug: &str| (slug == "a/it`s").then(|| "a/b".to_owned());
        let text = "[[a/it`s]] (`m [[a/it`s]] (`m\n s`\n";
        assert_eq!(
            rewrite_links(text, name).unwrap(),
            "[[a/b]] (\\`m [[a/b]] (\\`m\n s\\`\n",
        );
    }

    #[test]
    fn reading_code_in_a_large_page_stays_quick() {
        let started = std::time::Instant::now();
        for piece in [
            "`",
            "a ` [[x]] `` ",
            "[[",
            "> ",
            "- ",
            "- ```\n x\n",
            "\\`[[x]]\n",
            "~~~\n```\n",
        ] {
            note_line_links("", &piece.repeat(1_000_000 / piece.len()));
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(20), "took {took:?}");
    }
}
