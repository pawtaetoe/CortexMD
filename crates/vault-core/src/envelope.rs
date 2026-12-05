use serde_norway::{Mapping, Value};

const FENCE: &str = "---";
const REVIEW_START: &str = "<!-- cortex-review:start -->";
const REVIEW_END: &str = "<!-- cortex-review:end -->";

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
        let inner = block.strip_prefix(FENCE)?.trim_start_matches('\r');
        let inner = inner.strip_prefix('\n')?;
        let close = inner.rfind(FENCE)?;
        Some(&inner[..close])
    }

    // Parsed frontmatter keys; `None` when absent or not a YAML mapping.
    pub fn frontmatter_map(&self) -> Option<Mapping> {
        serde_norway::from_str(self.frontmatter_yaml()?).ok()
    }

    pub fn assemble(&self) -> String {
        [
            self.frontmatter.unwrap_or_default(),
            self.body,
            self.review.unwrap_or_default(),
        ]
        .concat()
    }
}

pub(crate) fn frontmatter_str<'m>(map: &'m Mapping, key: &str) -> Option<&'m str> {
    map.get(key).and_then(Value::as_str)
}

// Length of the leading `---` block, including the closing fence's line break.
fn frontmatter_len(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim_end_matches(['\r', '\n']) != FENCE {
        return None;
    }
    let mut offset = text.find('\n')? + 1;
    for line in lines {
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']) == FENCE {
            return Some(offset);
        }
    }
    None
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
    fn plain_body_has_no_frontmatter_or_review() {
        let envelope = Envelope::split("No frontmatter here.\n---\nnot: yaml\n---\n");
        assert_eq!(envelope.frontmatter, None);
        assert_eq!(envelope.review, None);
    }

    #[test]
    fn review_block_must_end_the_file() {
        let text = "<!-- cortex-review:start -->\n<!-- cortex-review:end -->\nMore body.\n";
        assert_eq!(Envelope::split(text).review, None);
    }
}
