use serde_norway::{Mapping, Value};

use crate::envelope::{Envelope, frontmatter_str};
use crate::path::VaultPath;
use crate::policy::WritePolicy;

const LINK_OPEN: &str = "[[";
const LINK_CLOSE: &str = "]]";
const EMBED_OPEN: &str = "![[";

// Everything the index stores about one note, read from its text.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteFacts {
    pub title: String,
    pub note_type: Option<String>,
    pub status: Option<String>,
    pub author: Option<String>,
    pub tags: Vec<String>,
    pub write_policy: WritePolicy,
    pub open_reviews: usize,
    pub body: String,
    pub links: Vec<String>,
    pub embeds: Vec<String>,
    pub observations: Vec<Observation>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Observation {
    pub tag: String,
    pub content: String,
}

impl NoteFacts {
    pub fn extract(path: &VaultPath, text: &str) -> Self {
        let envelope = Envelope::split(text);
        let frontmatter = envelope.frontmatter_map();
        let field = |key| {
            frontmatter
                .as_ref()
                .and_then(|map| frontmatter_str(map, key))
                .map(str::to_owned)
        };
        let lines = code_free_lines(envelope.body);

        Self {
            title: field("title")
                .or_else(|| first_heading(envelope.body))
                .unwrap_or_else(|| file_stem(path)),
            note_type: field("type"),
            status: field("status"),
            author: field("author"),
            tags: frontmatter.as_ref().map(tags).unwrap_or_default(),
            write_policy: WritePolicy::from_frontmatter(path, frontmatter.as_ref()),
            open_reviews: envelope.review.map(count_open_reviews).unwrap_or_default(),
            body: envelope.body.to_owned(),
            links: lines.iter().flat_map(|line| wikilinks(line)).collect(),
            embeds: lines.iter().filter_map(|line| embed(line)).collect(),
            observations: lines.iter().filter_map(|line| observation(line)).collect(),
        }
    }
}

// Body lines outside fenced code, with inline code spans removed.
fn code_free_lines(body: &str) -> Vec<String> {
    let mut in_fence = false;
    let mut lines = Vec::new();
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            lines.push(strip_inline_code(line));
        }
    }
    lines
}

fn strip_inline_code(line: &str) -> String {
    line.split('`').step_by(2).collect::<Vec<_>>().join(" ")
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(|heading| heading.trim().to_owned())
        .filter(|heading| !heading.is_empty())
}

fn file_stem(path: &VaultPath) -> String {
    let name = path.segments().last().unwrap_or_default();
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

fn tags(frontmatter: &Mapping) -> Vec<String> {
    match frontmatter.get("tags") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(tag)) => vec![tag.clone()],
        _ => Vec::new(),
    }
}

fn count_open_reviews(review: &str) -> usize {
    review
        .lines()
        .filter(|line| line.starts_with("### [c") && line.contains("status: open"))
        .count()
}

// Note targets of `[[...]]`, skipping embeds, escapes, GitHub refs, and space links.
fn wikilinks(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = line;
    let mut consumed = 0;
    while let Some(open) = rest.find(LINK_OPEN) {
        let start = consumed + open;
        let preceded_by = line[..start].chars().last();
        let after_open = &rest[open + LINK_OPEN.len()..];
        let Some(close) = after_open.find(LINK_CLOSE) else {
            break;
        };
        let inner = &after_open[..close];
        if !matches!(preceded_by, Some('\\') | Some('!'))
            && let Some(target) = link_target(inner)
        {
            targets.push(target);
        }
        let advance = open + LINK_OPEN.len() + close + LINK_CLOSE.len();
        consumed += advance;
        rest = &rest[advance..];
    }
    targets
}

fn link_target(inner: &str) -> Option<String> {
    let target = inner.split('|').next()?.split('#').next()?.trim();
    let external = target.starts_with("gh:") || target.starts_with('@');
    (!target.is_empty() && !external).then(|| target.to_owned())
}

// `![[<id>.<ext>|Name]]` on its own line becomes `.attachments/<id>.<ext>`.
fn embed(line: &str) -> Option<String> {
    let inner = line
        .trim()
        .strip_prefix(EMBED_OPEN)?
        .strip_suffix(LINK_CLOSE)?;
    let file = inner.split('|').next()?.trim();
    (!file.is_empty()).then(|| format!(".attachments/{file}"))
}

// `- [tag] content`, with a lowercase tag (docs/01 §5).
fn observation(line: &str) -> Option<Observation> {
    let item = line
        .trim_start()
        .strip_prefix("- [")
        .or_else(|| line.trim_start().strip_prefix("* ["))?;
    let (tag, content) = item.split_once("] ")?;
    let valid_tag = !tag.is_empty()
        && tag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    let content = content.trim();
    (valid_tag && !content.is_empty()).then(|| Observation {
        tag: tag.to_owned(),
        content: content.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---
title: CortexMD
type: project
status: active
author: human
write_policy: hybrid
tags: [rust, notes]
---
# Ignored Heading

- [decision] Use [[entities/sqlite|SQLite]] for the index
- [Not A Tag] stays out
See [[projects/sync#Merge]] and [[gh:pawtaetoe/cortexmd#42]] and [[@team/notes/x]].
Escaped \\[[not-a-link]] and `[[in-code]]` are skipped.

![[9f86d081884c.pdf|Report.pdf]]

```
[[inside-fence]]
- [decision] inside fence
```

<!-- cortex-review:start -->
### [c1] Accuracy (`mode: suggest` · `status: open`)
### [c2] Tone (`mode: comment_only` · `status: resolved`)
<!-- cortex-review:end -->
";

    #[test]
    fn extracts_all_facts() {
        let facts = NoteFacts::extract(&VaultPath::parse("projects/cortexmd.md").unwrap(), NOTE);
        assert_eq!(facts.title, "CortexMD");
        assert_eq!(facts.note_type.as_deref(), Some("project"));
        assert_eq!(facts.status.as_deref(), Some("active"));
        assert_eq!(facts.author.as_deref(), Some("human"));
        assert_eq!(facts.tags, vec!["rust", "notes"]);
        assert_eq!(facts.write_policy, WritePolicy::Hybrid);
        assert_eq!(facts.open_reviews, 1);
        assert_eq!(facts.links, vec!["entities/sqlite", "projects/sync"]);
        assert_eq!(facts.embeds, vec![".attachments/9f86d081884c.pdf"]);
        assert_eq!(
            facts.observations,
            vec![Observation {
                tag: "decision".to_owned(),
                content: "Use [[entities/sqlite|SQLite]] for the index".to_owned(),
            }],
        );
        assert!(!facts.body.contains("cortex-review"));
    }

    #[test]
    fn title_falls_back_to_heading_then_file_name() {
        let path = VaultPath::parse("inbox/2026-12-05.md").unwrap();
        assert_eq!(NoteFacts::extract(&path, "# Today\nText\n").title, "Today");
        assert_eq!(NoteFacts::extract(&path, "Text only\n").title, "2026-12-05");
    }

    #[test]
    fn missing_frontmatter_is_locked() {
        let path = VaultPath::parse("notes/x.md").unwrap();
        let facts = NoteFacts::extract(&path, "Body\n");
        assert_eq!(facts.write_policy, WritePolicy::HumanLocked);
        assert!(facts.tags.is_empty());
    }
}
