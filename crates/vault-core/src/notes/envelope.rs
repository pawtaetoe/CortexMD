use serde_norway::{Mapping, Value};

use crate::error::{Result, VaultError};

const FENCE: &str = "---";
pub(crate) const REVIEW_START: &str = "<!-- cortex-review:start -->";
pub(crate) const REVIEW_END: &str = "<!-- cortex-review:end -->";
// A shared page's stable id (docs/01 §2): hidden from views, never copied to a new page.
pub(crate) const PAGE_ID_KEY: &str = "id";

// A note split into frontmatter, body, and trailing review block.
// Concatenating the three raw slices reproduces the file byte-for-byte.
#[derive(Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub frontmatter: Option<&'a str>,
    pub body: &'a str,
    pub review: Option<&'a str>,
}

impl<'a> Envelope<'a> {
    pub fn split(text: &'a str) -> Self {
        let (frontmatter, rest) = match frontmatter_len(text) {
            Some(len) => (Some(&text[..len]), &text[len..]),
            None => (None, text),
        };
        let (body, review) = match review_start(rest) {
            Some(start) => (&rest[..start], Some(&rest[start..])),
            None => (rest, None),
        };
        Self {
            frontmatter,
            body,
            review,
        }
    }

    // YAML between the fences, without them.
    pub fn frontmatter_yaml(&self) -> Option<&'a str> {
        let block = self.frontmatter?;
        let inner = block.strip_prefix(FENCE)?;
        let inner = inner
            .trim_start_matches([' ', '\t', '\r'])
            .strip_prefix('\n')?;
        let close = inner.rfind(FENCE)?;
        Some(&inner[..close])
    }

    // Parsed frontmatter keys; `None` when absent or not a YAML mapping.
    pub fn frontmatter_map(&self) -> Option<Mapping> {
        serde_norway::from_str(self.frontmatter_yaml()?).ok()
    }

    // The 1-based line of the file the body starts on.
    pub fn body_line(&self) -> usize {
        self.frontmatter
            .map_or(0, |block| block.matches('\n').count())
            + 1
    }

    pub fn assemble(&self) -> String {
        [
            self.frontmatter.unwrap_or_default(),
            self.body,
            self.review.unwrap_or_default(),
        ]
        .concat()
    }

    // No frontmatter was found, yet the body opens with a fence (a leading BOM or no closing
    // fence). Adding properties would put a second block above it, so they stay read-only.
    pub fn has_unreadable_frontmatter(&self) -> bool {
        let first_line = self.body.trim_start_matches('\u{feff}').lines().next();
        let fenced = first_line.is_some_and(|line| line.trim_end() == FENCE);
        self.frontmatter.is_none_or(str::is_empty) && fenced
    }
}

pub(crate) fn frontmatter_str<'m>(map: &'m Mapping, key: &str) -> Option<&'m str> {
    map.get(key).and_then(Value::as_str)
}

// Sets (`Some`) or removes (`None`) top-level keys of a frontmatter block, fences included:
// - Only the edited keys' lines change, so comments and other keys keep their layout.
// - An empty block gains fences; removing every key leaves an empty block.
// - The result is re-parsed, and anything but the requested change is refused.
pub fn edit_frontmatter(block: &str, edits: &[(&str, Option<Value>)]) -> Result<String> {
    let invalid = || VaultError::FrontmatterInvalid;
    // An edit keeps the block's line ending, so a CRLF note stays CRLF.
    let eol = if block
        .split('\n')
        .next()
        .is_some_and(|line| line.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    };
    let (mut lines, mut expected): (Vec<String>, Mapping) = if block.is_empty() {
        (Vec::new(), Mapping::new())
    } else {
        let envelope = Envelope::split(block);
        if envelope.frontmatter != Some(block) {
            return Err(invalid());
        }
        let yaml = envelope.frontmatter_yaml().ok_or_else(invalid)?;
        let map = match serde_norway::from_str::<Option<Mapping>>(yaml) {
            Ok(map) => map.unwrap_or_default(),
            Err(_) => return Err(invalid()),
        };
        (yaml.lines().map(str::to_owned).collect(), map)
    };
    for (key, value) in edits {
        let rendered = match value {
            Some(value) => {
                expected.insert(Value::from(*key), value.clone());
                let mut entry = Mapping::new();
                entry.insert(Value::from(*key), value.clone());
                let rendered = serde_norway::to_string(&entry).map_err(|_| invalid())?;
                let quoted = value
                    .as_str()
                    .filter(|text| is_base_sixty(text))
                    .and_then(|text| {
                        let name = rendered.strip_suffix(&format!(" {text}\n"))?;
                        Some(format!("{name} '{text}'\n"))
                    });
                quoted.unwrap_or(rendered)
            }
            None => {
                expected.remove(*key);
                String::new()
            }
        };
        let rendered = rendered.lines().map(str::to_owned);
        match lines.iter().position(|line| is_key_line(line, key)) {
            Some(start) => {
                let end = (start + 1..lines.len())
                    .find(|&index| !continues_value(&lines[index]))
                    .unwrap_or(lines.len());
                lines.splice(start..end, rendered);
            }
            None => lines.extend(rendered),
        }
    }
    if lines.is_empty() {
        return Ok(String::new());
    }
    let edited = format!("{FENCE}{eol}{}{eol}{FENCE}{eol}", lines.join(eol));
    let parsed = Envelope::split(&edited).frontmatter_map();
    match parsed {
        Some(map) if map == expected => Ok(edited),
        _ => Err(invalid()),
    }
}

// The page id in a note's frontmatter (docs/01 §2, Page Id).
pub fn page_id(text: &str) -> Option<String> {
    let map = Envelope::split(text).frontmatter_map()?;
    frontmatter_str(&map, PAGE_ID_KEY).map(str::to_owned)
}

// `text` with its page id set to `id`.
pub(crate) fn with_page_id(text: &str, id: &str) -> Result<String> {
    let envelope = Envelope::split(text);
    let block = envelope.frontmatter.unwrap_or_default();
    let edited = edit_frontmatter(block, &[(PAGE_ID_KEY, Some(Value::from(id)))])?;
    Ok(format!(
        "{edited}{}{}",
        envelope.body,
        envelope.review.unwrap_or_default()
    ))
}

// `text` without a page id, for a copy; unchanged when it has none or can't be edited.
pub(crate) fn without_page_id(text: &str) -> String {
    let envelope = Envelope::split(text);
    let Some(block) = envelope.frontmatter.filter(|_| page_id(text).is_some()) else {
        return text.to_owned();
    };
    match edit_frontmatter(block, &[(PAGE_ID_KEY, None)]) {
        Ok(edited) => format!(
            "{edited}{}{}",
            envelope.body,
            envelope.review.unwrap_or_default()
        ),
        Err(_) => text.to_owned(),
    }
}

// Digits joined by colons (`17:00`), which YAML 1.1 readers such as PyYAML take, unquoted,
// as a base-60 number.
fn is_base_sixty(text: &str) -> bool {
    text.contains(':')
        && text
            .split(':')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

// `key:` at the start of a line, followed by a space, a tab, or nothing.
fn is_key_line(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .and_then(|rest| rest.strip_prefix(':'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

// Indented lines and block-sequence items belong to the key above them.
fn continues_value(line: &str) -> bool {
    line.starts_with([' ', '\t']) || line == "-" || line.starts_with("- ")
}

// Length of the leading `---` block, including the closing fence's line break.
fn frontmatter_len(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    if !is_fence(lines.next()?) {
        return None;
    }
    let mut offset = text.find('\n')? + 1;
    for line in lines {
        offset += line.len();
        if is_fence(line) {
            return Some(offset);
        }
    }
    None
}

// `---` alone on a line; trailing spaces and tabs are allowed, as YAML tools allow them.
fn is_fence(line: &str) -> bool {
    line.trim_end_matches([' ', '\t', '\r', '\n']) == FENCE
}

// Start of a review block that begins a line and runs to the end of the file.
fn review_start(text: &str) -> Option<usize> {
    let start = text.rfind(REVIEW_START)?;
    let at_line_start = start == 0 || text[..start].ends_with('\n');
    let end = text[start..].find(REVIEW_END)? + start + REVIEW_END.len();
    let closes_file = text[end..].trim().is_empty();
    (at_line_start && closes_file).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntitle: Draft\nwrite_policy: review_only\n---\n# Draft\n\nBody text.\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n";

    #[test]
    fn splits_all_three_parts() {
        let envelope = Envelope::split(NOTE);
        assert_eq!(
            envelope.frontmatter,
            Some("---\ntitle: Draft\nwrite_policy: review_only\n---\n"),
        );
        assert_eq!(envelope.body, "# Draft\n\nBody text.\n\n");
        assert_eq!(
            envelope.review,
            Some("<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n"),
        );
        assert_eq!(
            envelope.frontmatter_yaml(),
            Some("title: Draft\nwrite_policy: review_only\n"),
        );
    }

    #[test]
    fn reassembles_byte_for_byte() {
        for text in [
            NOTE,
            "",
            "Just a body.\n",
            "---\nunclosed: frontmatter\n",
            "---\n---\nEmpty frontmatter.\n",
            "---\r\ntitle: CRLF\r\n---\r\nBody\r\n",
            "Body mentions <!-- cortex-review:start --> mid-line.\n<!-- cortex-review:end -->\n",
        ] {
            assert_eq!(Envelope::split(text).assemble(), text);
        }
    }

    #[test]
    fn a_fence_outside_frontmatter_is_unreadable_frontmatter() {
        let cases = [
            ("---\ntitle: T\n---\nBody\n", false),
            ("Body\n---\n", false),
            ("", false),
            ("\u{feff}---\ntitle: T\n---\nBody\n", true),
            ("---\ntitle: never closed\n", true),
        ];
        for (text, unreadable) in cases {
            let envelope = Envelope::split(text);
            assert_eq!(
                envelope.has_unreadable_frontmatter(),
                unreadable,
                "{text:?}"
            );
        }
    }

    #[test]
    fn plain_body_has_no_frontmatter_or_review() {
        let envelope = Envelope::split("No frontmatter here.\n---\nnot: yaml\n---\n");
        assert_eq!(envelope.frontmatter, None);
        assert_eq!(envelope.review, None);
    }

    fn set(key: &'static str, value: &str) -> (&'static str, Option<Value>) {
        (key, Some(Value::from(value)))
    }

    #[test]
    fn edit_replaces_one_key_and_keeps_every_other_line() {
        let block = "---\n# Keep me\ntitle: Draft   # old\nstatus: active\n---\n";
        let edited = edit_frontmatter(block, &[set("title", "Final")]).unwrap();
        assert_eq!(
            edited,
            "---\n# Keep me\ntitle: Final\nstatus: active\n---\n"
        );
    }

    #[test]
    fn edit_appends_a_missing_key() {
        let edited = edit_frontmatter("---\ntitle: T\n---\n", &[set("status", "done")]).unwrap();
        assert_eq!(edited, "---\ntitle: T\nstatus: done\n---\n");
    }

    #[test]
    fn edit_replaces_a_multi_line_value_whole() {
        let block = "---\ntags:\n- a\n- b\ntitle: T\n---\n";
        let tags = Value::Sequence(vec![Value::from("c")]);
        let edited = edit_frontmatter(block, &[("tags", Some(tags))]).unwrap();
        assert_eq!(edited, "---\ntags:\n- c\ntitle: T\n---\n");

        let removed = edit_frontmatter(block, &[("tags", None)]).unwrap();
        assert_eq!(removed, "---\ntitle: T\n---\n");
    }

    #[test]
    fn edit_creates_and_empties_the_block() {
        let created = edit_frontmatter("", &[set("title", "New")]).unwrap();
        assert_eq!(created, "---\ntitle: New\n---\n");
        assert_eq!(edit_frontmatter(&created, &[("title", None)]).unwrap(), "");
    }

    #[test]
    fn edit_quotes_values_that_would_read_as_other_types() {
        for value in ["yes", "1.5", "a: b", "#hash", ""] {
            let edited = edit_frontmatter("---\ntitle: T\n---\n", &[set("title", value)]).unwrap();
            let map = Envelope::split(&edited).frontmatter_map().unwrap();
            assert_eq!(frontmatter_str(&map, "title"), Some(value), "{edited}");
        }
    }

    #[test]
    fn edit_quotes_times_older_yaml_reads_as_numbers() {
        let edited = edit_frontmatter("", &[set("end_time", "17:00"), set("ratio", "1:2:30")]);
        assert_eq!(
            edited.unwrap(),
            "---\nend_time: '17:00'\nratio: '1:2:30'\n---\n"
        );
        for plain in ["9:3a", "1:2 x", "2026-12-14"] {
            let edited = edit_frontmatter("", &[set("time", plain)]).unwrap();
            assert!(!edited.contains('\''), "{edited}");
        }
    }

    #[test]
    fn edit_refuses_what_it_cannot_change_safely() {
        for block in [
            "---\ntitle: [unclosed\n---\n",
            "---\n- a list\n---\n",
            "title: T\n",
            // A quoted key is not matched by line, so editing it would duplicate it.
            "---\n\"title\": T\n---\n",
        ] {
            let result = edit_frontmatter(block, &[set("title", "X")]);
            assert!(
                matches!(result, Err(VaultError::FrontmatterInvalid)),
                "{block}"
            );
        }
    }

    #[test]
    fn fences_with_trailing_spaces_or_tabs_open_and_close_frontmatter() {
        for (text, block, yaml) in [
            (
                "---\ntitle: x\n--- \nbody",
                "---\ntitle: x\n--- \n",
                "title: x\n",
            ),
            (
                "---\t\ntitle: x\n---\t \nbody",
                "---\t\ntitle: x\n---\t \n",
                "title: x\n",
            ),
            (
                "--- \r\ntitle: x\r\n---  \r\nbody",
                "--- \r\ntitle: x\r\n---  \r\n",
                "title: x\r\n",
            ),
        ] {
            let envelope = Envelope::split(text);
            assert_eq!(envelope.frontmatter, Some(block), "{text:?}");
            assert_eq!(envelope.body, "body", "{text:?}");
            assert_eq!(envelope.frontmatter_yaml(), Some(yaml), "{text:?}");
            assert!(!envelope.has_unreadable_frontmatter(), "{text:?}");
            assert_eq!(envelope.assemble(), text);
        }
    }

    #[test]
    fn a_fence_with_other_text_after_it_is_not_a_fence() {
        for text in ["---x\ntitle: x\n---\nbody", "---\ntitle: x\n--- x\nbody\n"] {
            assert_eq!(Envelope::split(text).frontmatter, None, "{text:?}");
        }
    }

    #[test]
    fn crlf_frontmatter_is_read_and_edited_with_crlf() {
        let block = "---\r\ntags: [a]\r\n---\r\n";
        let envelope = Envelope::split("---\r\ntags: [a]\r\n---\r\nbody\r\n");
        assert_eq!(envelope.frontmatter, Some(block));
        let map = envelope.frontmatter_map().unwrap();
        assert_eq!(
            map.get("tags"),
            Some(&Value::Sequence(vec![Value::from("a")]))
        );

        let edited = edit_frontmatter(block, &[set("title", "X")]).unwrap();
        assert_eq!(edited, "---\r\ntags: [a]\r\ntitle: X\r\n---\r\n");
        let removed = edit_frontmatter(block, &[("tags", None), set("title", "X")]).unwrap();
        assert_eq!(removed, "---\r\ntitle: X\r\n---\r\n");
    }

    #[test]
    fn edit_rewrites_a_fence_with_trailing_spaces_plainly() {
        let edited = edit_frontmatter("--- \ntitle: T\n---\t\n", &[set("status", "done")]);
        assert_eq!(edited.unwrap(), "---\ntitle: T\nstatus: done\n---\n");
    }

    #[test]
    fn review_block_must_end_the_file() {
        let text = "<!-- cortex-review:start -->\n<!-- cortex-review:end -->\nMore body.\n";
        assert_eq!(Envelope::split(text).review, None);
    }
}
