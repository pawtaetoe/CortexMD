use crate::index::code::code_free_lines;
use crate::notes::envelope::Envelope;
use crate::notes::review::block_last;

// Deepest heading an outline lists (docs/02 §3, kb_outline).
const OUTLINE_DEPTH: usize = 3;
const MAX_HEADING_LEVEL: usize = 6;
// Headings start with at most three spaces (CommonMark).
const MAX_HEADING_INDENT: usize = 3;
// Level of a heading `patch_section` adds when the request names none.
const NEW_HEADING_LEVEL: usize = 2;
const LIST_MARKERS: [&str; 3] = ["- ", "* ", "+ "];

// A heading of the note's body outside code; `line` is 1-based in the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

// How `patch_section` changes a section: its text replaced, or added after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionMode {
    Replace,
    Append,
}

// Lines `start` to `end` of a text (1-based, inclusive), clamped to it.
// - `end` is `start - 1` for an empty slice.
// - `total`: how many lines the whole text has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSlice<'a> {
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
    pub total: usize,
}

// A heading with the byte range of its line in the body, line break included.
struct Located {
    heading: Heading,
    start: usize,
    end: usize,
}

// The note's `#`–`###` headings, leaving out the review block.
pub fn outline(text: &str) -> Vec<Heading> {
    located_headings(&Envelope::split(text))
        .into_iter()
        .map(|located| located.heading)
        .filter(|heading| heading.level <= OUTLINE_DEPTH)
        .collect()
}

// The note with the section under `heading` replaced by, or followed by, `content`:
// - `heading` names the text (`Decisions`) and may give the level (`## Decisions`); the
//   first match wins.
// - A section runs to the next heading of the same or a higher level.
// - Appending under a missing heading adds the section at the end of the body; replacing
//   one returns None.
pub fn patch_section(
    text: &str,
    heading: &str,
    content: &str,
    mode: SectionMode,
) -> Option<String> {
    // Comments between sections would be written over with the one above them.
    let text = &*block_last(text);
    let envelope = Envelope::split(text);
    let body = envelope.body;
    let (level, name) = heading_query(heading);
    let content = content.trim_matches(['\n', '\r']);
    let headings = located_headings(&envelope);
    let found = headings.iter().position(|located| {
        located.heading.text == name && level.is_none_or(|level| level == located.heading.level)
    });
    let mut patched = match (found, mode) {
        (None, SectionMode::Replace) => return None,
        (None, SectionMode::Append) => {
            let heading = format!("{} {name}", "#".repeat(level.unwrap_or(NEW_HEADING_LEVEL)));
            with_section(body.trim_end(), &heading, content, "")
        }
        (Some(index), mode) => {
            let target = &headings[index];
            let end = headings[index + 1..]
                .iter()
                .find(|next| next.heading.level <= target.heading.level)
                .map_or(body.len(), |next| next.start);
            let section = match mode {
                SectionMode::Replace => content.to_owned(),
                SectionMode::Append => appended(&body[target.end..end], content),
            };
            let heading = body[target.start..target.end].trim_end_matches(['\n', '\r']);
            with_section(&body[..target.start], heading, &section, &body[end..])
        }
    };
    // Keeps a blank line above a review block, as the file had it.
    if envelope.review.is_some() && !patched.ends_with("\n\n") {
        patched.push('\n');
    }
    Some(
        Envelope {
            body: &patched,
            ..envelope
        }
        .assemble(),
    )
}

// The section of the note's body under `heading`, its heading line first, running to the
// next heading of the same or a higher level (an embed's `![[page#Heading]]`). The heading
// is named as `patch_section` names it, but any case; the first match wins.
pub fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let envelope = Envelope::split(text);
    let body = envelope.body;
    let (level, name) = heading_query(heading);
    let headings = located_headings(&envelope);
    let index = headings.iter().position(|located| {
        located.heading.text.to_lowercase() == name.to_lowercase()
            && level.is_none_or(|level| level == located.heading.level)
    })?;
    let target = &headings[index];
    let end = headings[index + 1..]
        .iter()
        .find(|next| next.heading.level <= target.heading.level)
        .map_or(body.len(), |next| next.start);
    Some(body[target.start..end].trim_end())
}

pub fn slice_lines(text: &str, start: Option<usize>, end: Option<usize>) -> LineSlice<'_> {
    let offsets: Vec<usize> = text
        .split_inclusive('\n')
        .scan(0, |offset, line| {
            *offset += line.len();
            Some(*offset)
        })
        .collect();
    let total = offsets.len();
    let start = start.unwrap_or(1).max(1);
    let end = end.unwrap_or(total).min(total).max(start - 1);
    let from = match start {
        1 => 0,
        start => offsets.get(start - 2).copied().unwrap_or(text.len()),
    };
    let to = if end >= start { offsets[end - 1] } else { from };
    LineSlice {
        text: &text[from..to],
        start,
        end,
        total,
    }
}

// The headings of the note's body, outside code, with their file lines.
fn located_headings(envelope: &Envelope) -> Vec<Located> {
    let body = envelope.body;
    let mut headings = Vec::new();
    let (mut line, mut counted) = (envelope.body_line(), 0);
    for (offset, text) in code_free_lines(body) {
        line += body[counted..offset].matches('\n').count();
        counted = offset;
        let Some((level, text)) = parse_heading(text) else {
            continue;
        };
        let end = body[offset..]
            .find('\n')
            .map_or(body.len(), |newline| offset + newline + 1);
        headings.push(Located {
            heading: Heading {
                level,
                text: text.to_owned(),
                line,
            },
            start: offset,
            end,
        });
    }
    headings
}

// An ATX heading line as (level, text), without a closing `#` sequence.
fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > MAX_HEADING_INDENT {
        return None;
    }
    let level = rest.bytes().take_while(|&byte| byte == b'#').count();
    let after = &rest[level..];
    if !(1..=MAX_HEADING_LEVEL).contains(&level)
        || !(after.is_empty() || after.starts_with([' ', '\t']))
    {
        return None;
    }
    let text = after.trim();
    let unclosed = text.trim_end_matches('#');
    let text = if unclosed.is_empty() || unclosed.ends_with([' ', '\t']) {
        unclosed.trim_end()
    } else {
        text
    };
    Some((level, text))
}

// `## Decisions` as (Some(2), "Decisions"); `Decisions` as (None, "Decisions").
fn heading_query(heading: &str) -> (Option<usize>, &str) {
    let heading = heading.trim();
    match parse_heading(heading) {
        Some((level, text)) => (Some(level), text),
        None => (None, heading),
    }
}

// A section's text with `content` after it: list items continue a list, anything else
// starts a new block.
fn appended(section: &str, content: &str) -> String {
    let existing = section.trim_start_matches(['\n', '\r']).trim_end();
    if existing.is_empty() {
        return content.to_owned();
    }
    let last = existing.lines().last().unwrap_or_default();
    let first = content.lines().next().unwrap_or_default();
    let joiner = if is_list_item(last) && is_list_item(first) {
        "\n"
    } else {
        "\n\n"
    };
    format!("{existing}{joiner}{content}")
}

// `before`, then the heading and its section, then `after`, one blank line between blocks.
fn with_section(before: &str, heading: &str, section: &str, after: &str) -> String {
    let mut body = before.to_owned();
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    if !before.trim().is_empty() && !body.ends_with("\n\n") {
        body.push('\n');
    }
    body.push_str(heading);
    body.push('\n');
    if !section.is_empty() {
        body.push('\n');
        body.push_str(section);
        body.push('\n');
    }
    if !after.is_empty() {
        body.push('\n');
        body.push_str(after);
    }
    body
}

fn is_list_item(line: &str) -> bool {
    let item = line.trim_start();
    LIST_MARKERS.iter().any(|marker| item.starts_with(marker))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntitle: Plan\n---\n# Plan\n\nIntro.\n\n## Goals\n\n- Ship\n\n```\n## Not a heading\n```\n\n### Detail\n\nDeep.\n\n#### Too deep\n\n## Decisions ##\n\n- Use Rust\n";

    fn levels_and_lines(text: &str) -> Vec<(usize, String, usize)> {
        outline(text)
            .into_iter()
            .map(|heading| (heading.level, heading.text, heading.line))
            .collect()
    }

    #[test]
    fn outline_lists_headings_down_to_three_with_file_lines() {
        let expected = [
            (1, "Plan", 4),
            (2, "Goals", 8),
            (3, "Detail", 16),
            (2, "Decisions", 22),
        ];
        assert_eq!(
            levels_and_lines(NOTE),
            expected.map(|(level, text, line)| (level, text.to_owned(), line)),
        );
    }

    #[test]
    fn outline_skips_what_is_not_a_heading() {
        let text = "#hashtag\n    # indented code\n####### seven\n#\n";
        assert_eq!(levels_and_lines(text), vec![(1, String::new(), 4)]);
        assert!(outline("").is_empty());
    }

    #[test]
    fn replace_swaps_the_section_up_to_the_next_heading_of_its_level() {
        let patched = patch_section(NOTE, "Goals", "- Test\n", SectionMode::Replace).unwrap();
        assert_eq!(
            patched,
            "---\ntitle: Plan\n---\n# Plan\n\nIntro.\n\n## Goals\n\n- Test\n\n## Decisions ##\n\n- Use Rust\n",
        );
    }

    #[test]
    fn replace_of_the_last_section_runs_to_the_end_of_the_body() {
        let patched = patch_section(NOTE, "## Decisions", "None yet.", SectionMode::Replace);
        assert!(patched.unwrap().ends_with("## Decisions ##\n\nNone yet.\n"));
    }

    #[test]
    fn replacing_a_section_keeps_the_comments_written_inside_it() {
        let block = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: comment_only` · `status: open`)\n> **alice:** Hi.\n<!-- cortex-review:end -->\n";
        let text = format!("# Log\n\nOne.\n\n{block}\nTwo.\n");
        assert_eq!(
            patch_section(&text, "Log", "New.", SectionMode::Replace),
            Some(format!("# Log\n\nNew.\n\n{block}")),
        );
    }

    #[test]
    fn replace_of_a_missing_heading_or_another_level_finds_nothing() {
        assert_eq!(
            patch_section(NOTE, "Risks", "x", SectionMode::Replace),
            None
        );
        assert_eq!(
            patch_section(NOTE, "### Goals", "x", SectionMode::Replace),
            None
        );
    }

    #[test]
    fn append_continues_a_list_and_starts_a_block_after_prose() {
        let listed = patch_section(NOTE, "Decisions", "- Use SQLite", SectionMode::Append);
        assert!(
            listed
                .unwrap()
                .ends_with("## Decisions ##\n\n- Use Rust\n- Use SQLite\n")
        );
        let after_prose = patch_section(NOTE, "Detail", "More.", SectionMode::Append).unwrap();
        assert!(after_prose.contains("Deep.\n\n#### Too deep\n\nMore.\n\n## Decisions"));
    }

    #[test]
    fn append_under_a_missing_heading_adds_the_section_at_the_end() {
        let patched = patch_section(NOTE, "Session Log", "- Done", SectionMode::Append).unwrap();
        assert!(patched.ends_with("- Use Rust\n\n## Session Log\n\n- Done\n"));
        let empty = patch_section("", "### Log", "- One", SectionMode::Append).unwrap();
        assert_eq!(empty, "### Log\n\n- One\n");
    }

    #[test]
    fn patches_keep_the_frontmatter_and_review_block() {
        let text = "---\ntitle: T\n---\n## Log\n\n- a\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n";
        let patched = patch_section(text, "Log", "- b", SectionMode::Append).unwrap();
        assert_eq!(
            patched,
            "---\ntitle: T\n---\n## Log\n\n- a\n- b\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n",
        );
        // The review block's own heading is never a section.
        assert_eq!(
            patch_section(text, "Agent Review", "x", SectionMode::Replace),
            None
        );
    }

    #[test]
    fn a_section_runs_from_its_heading_to_the_next_of_its_level_or_higher() {
        assert_eq!(
            section(NOTE, "goals"),
            Some(
                "## Goals\n\n- Ship\n\n```\n## Not a heading\n```\n\n### Detail\n\nDeep.\n\n#### Too deep"
            ),
        );
        assert_eq!(
            section(NOTE, "### Detail"),
            Some("### Detail\n\nDeep.\n\n#### Too deep")
        );
        assert_eq!(
            section(NOTE, "Decisions"),
            Some("## Decisions ##\n\n- Use Rust")
        );
    }

    #[test]
    fn a_missing_section_or_one_at_another_level_is_none() {
        assert_eq!(section(NOTE, "Risks"), None);
        assert_eq!(section(NOTE, "# Goals"), None);
        assert_eq!(section(NOTE, "Not a heading"), None);
    }

    #[test]
    fn slices_are_one_based_inclusive_and_clamped() {
        let text = "a\nb\nc\n";
        let slice = |start, end| {
            let slice = slice_lines(text, start, end);
            (slice.text, slice.start, slice.end, slice.total)
        };
        assert_eq!(slice(None, None), ("a\nb\nc\n", 1, 3, 3));
        assert_eq!(slice(Some(2), Some(2)), ("b\n", 2, 2, 3));
        assert_eq!(slice(Some(0), Some(1)), ("a\n", 1, 1, 3));
        assert_eq!(slice(Some(3), Some(9)), ("c\n", 3, 3, 3));
        assert_eq!(slice(Some(4), None), ("", 4, 3, 3));
        assert_eq!(slice(Some(9), None), ("", 9, 8, 3));
        assert_eq!(slice(Some(3), Some(2)), ("", 3, 2, 3));
        assert_eq!(slice_lines("", None, None).total, 0);
        assert_eq!(
            slice_lines("no newline", Some(1), Some(1)).text,
            "no newline"
        );
    }
}
