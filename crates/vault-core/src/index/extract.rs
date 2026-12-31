use serde_norway::{Mapping, Value};

use crate::index::code::code_free_lines;
use crate::index::links::{embeds_file, gh_links, note_links, space_links};
use crate::notes::calendar::EventDates;
use crate::notes::envelope::{Envelope, PAGE_ID_KEY, frontmatter_str};
use crate::notes::gh_ref::IssueRef;
use crate::notes::path::VaultPath;
use crate::notes::policy::WritePolicy;
use crate::notes::review::{agent_thread_count, block_last};
use crate::notes::tasks::{Task, tasks};
use crate::vault::is_conflict_copy;

const EMBED_OPEN: &str = "![[";
const EMBED_CLOSE: &str = "]]";
// Room for the longest emoji sequences, such as family groups with skin tones.
const MAX_ICON_CHARS: usize = 16;

// Everything the index stores about one note, read from its text.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteFacts {
    pub title: String,
    // The page icon, an emoji shown beside the title (docs/01 §2).
    pub icon: Option<String>,
    pub note_type: Option<String>,
    pub status: Option<String>,
    pub author: Option<String>,
    pub tags: Vec<String>,
    pub write_policy: WritePolicy,
    pub open_reviews: usize,
    // The open reviews an agent started, not a person.
    pub agent_threads: usize,
    pub body: String,
    pub links: Vec<String>,
    // `[[gh:…]]` issue references, a scheme apart from note links (docs/02 §2).
    pub gh_refs: Vec<IssueRef>,
    // `[[@space/path]]` links, a scheme never resolved in this vault (docs/06 §5).
    pub space_links: Vec<SpaceRef>,
    pub embeds: Vec<Embed>,
    pub observations: Vec<Observation>,
    // Set when the frontmatter has a `date` (docs/01 §7).
    pub event: Option<EventDates>,
    // Every task line, dated or not (docs/01 §7).
    pub tasks: Vec<Task>,
    // The frontmatter as a JSON object, for folder views (docs/03 §4 item 3).
    pub properties: String,
    // The frontmatter `id`; a conflict copy's is ignored (docs/01 §2, Page Id).
    pub page_id: Option<String>,
}

// A link's space slug and the page path inside the space, as written.
#[derive(Debug, PartialEq, Eq)]
pub struct SpaceRef {
    pub space: String,
    pub path: String,
}

// An embedded attachment and the display name the note gives it.
#[derive(Debug, PartialEq, Eq)]
pub struct Embed {
    pub path: String,
    pub alias: Option<String>,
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
        let ordered = block_last(text);
        let review = Envelope::split(&ordered).review;

        Self {
            title: field("title")
                .or_else(|| first_heading(envelope.body))
                .unwrap_or_else(|| file_stem(path)),
            icon: field("icon").and_then(|icon| page_icon(&icon)),
            note_type: field("type"),
            status: field("status"),
            author: field("author"),
            tags: frontmatter.as_ref().map(tags).unwrap_or_default(),
            write_policy: WritePolicy::from_frontmatter(path, frontmatter.as_ref()),
            open_reviews: review.map(count_open_reviews).unwrap_or_default(),
            agent_threads: review.map(agent_thread_count).unwrap_or_default(),
            body: envelope.body.to_owned(),
            links: note_links(envelope.body)
                .into_iter()
                .map(|link| link.slug.to_owned())
                .collect(),
            gh_refs: gh_links(envelope.body)
                .into_iter()
                .map(|link| link.issue)
                .collect(),
            space_links: space_links(envelope.body)
                .into_iter()
                .map(|link| SpaceRef {
                    space: link.space.to_owned(),
                    path: link.path.to_owned(),
                })
                .collect(),
            embeds: lines.iter().filter_map(|(_, line)| embed(line)).collect(),
            observations: lines
                .iter()
                .filter_map(|(_, line)| observation(line))
                .collect(),
            event: frontmatter.as_ref().and_then(EventDates::from_frontmatter),
            tasks: tasks(envelope.body, &lines, envelope.body_line()),
            properties: json_properties(frontmatter.as_ref()),
            page_id: envelope
                .page_id(frontmatter.as_ref())
                .filter(|_| !is_conflict_copy(path)),
        }
    }
}

// Text-keyed frontmatter values as a JSON object; the hidden page `id` and values JSON
// can't hold (a YAML tag) are left out.
fn json_properties(frontmatter: Option<&Mapping>) -> String {
    let object: serde_json::Map<String, serde_json::Value> = frontmatter
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| {
            let key = key.as_str().filter(|key| *key != PAGE_ID_KEY)?;
            Some((key.to_owned(), serde_json::to_value(value).ok()?))
        })
        .collect();
    serde_json::Value::Object(object).to_string()
}

// An `icon` value fit to show beside a title: trimmed, non-empty and short, as an emoji is
// (some take several code points).
fn page_icon(value: &str) -> Option<String> {
    let icon = value.trim();
    let short = icon.chars().count() <= MAX_ICON_CHARS;
    (!icon.is_empty() && short).then(|| icon.to_owned())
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

// `![[<id>.<ext>|Name]]` on its own line becomes `.attachments/<id>.<ext>`; a page embed
// (`![[page]]`) is a link instead.
pub(crate) fn embed(line: &str) -> Option<Embed> {
    let inner = line
        .trim()
        .strip_prefix(EMBED_OPEN)?
        .strip_suffix(EMBED_CLOSE)?;
    if !embeds_file(inner) {
        return None;
    }
    let (file, alias) = match inner.split_once('|') {
        Some((file, alias)) => (file.trim(), Some(alias.trim()).filter(|a| !a.is_empty())),
        None => (inner.trim(), None),
    };
    (!file.is_empty()).then(|| Embed {
        path: format!(".attachments/{file}"),
        alias: alias.map(str::to_owned),
    })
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
        assert_eq!(
            facts.gh_refs,
            vec![IssueRef::parse("pawtaetoe/cortexmd#42").unwrap()],
        );
        assert_eq!(
            facts.space_links,
            vec![SpaceRef {
                space: "team".to_owned(),
                path: "notes/x".to_owned(),
            }],
        );
        assert_eq!(
            facts.embeds,
            vec![Embed {
                path: ".attachments/9f86d081884c.pdf".to_owned(),
                alias: Some("Report.pdf".to_owned()),
            }],
        );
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
    fn properties_hold_the_frontmatter_but_the_page_id() {
        let path = VaultPath::parse("tasks/a.md").unwrap();
        let text =
            "---\ntitle: A\nid: 7c1e9a2b4f30\nstatus: done\ntags: [x]\npoints: 3\n---\nBody\n";
        let properties: serde_json::Value =
            serde_json::from_str(&NoteFacts::extract(&path, text).properties).unwrap();
        assert_eq!(
            properties,
            serde_json::json!({ "title": "A", "status": "done", "tags": ["x"], "points": 3 }),
        );
        assert_eq!(NoteFacts::extract(&path, "Body\n").properties, "{}");
    }

    #[test]
    fn title_falls_back_to_heading_then_file_name() {
        let path = VaultPath::parse("inbox/2026-12-05.md").unwrap();
        assert_eq!(NoteFacts::extract(&path, "# Today\nText\n").title, "Today");
        assert_eq!(NoteFacts::extract(&path, "Text only\n").title, "2026-12-05");
    }

    #[test]
    fn icons_are_short_trimmed_and_optional() {
        let path = VaultPath::parse("notes/x.md").unwrap();
        let icon = |value: &str| {
            let text = format!("---\nicon: {value}\n---\nBody\n");
            NoteFacts::extract(&path, &text).icon
        };
        assert_eq!(icon("\"🧠\"").as_deref(), Some("🧠"));
        assert_eq!(icon("\" 👨‍👩‍👧‍👦 \"").as_deref(), Some("👨‍👩‍👧‍👦"));
        assert_eq!(icon("\"  \""), None);
        assert_eq!(icon("a much longer sentence than any emoji"), None);
        assert_eq!(NoteFacts::extract(&path, "Body\n").icon, None);
    }

    #[test]
    fn events_and_tasks_count_lines_from_the_top_of_the_file() {
        let path = VaultPath::parse("trip.md").unwrap();
        let text =
            "---\ntitle: Trip\ndate: 2026-12-10\n---\n\n- [ ] Pack 📅 2026-12-09\n- [ ] Book\n";
        let facts = NoteFacts::extract(&path, text);
        assert_eq!(facts.event.unwrap().date, "2026-12-10");
        assert_eq!(facts.tasks[0].line, 6);
        assert_eq!(
            (facts.tasks[1].line, facts.tasks[1].due.as_deref()),
            (7, None)
        );
        let plain = NoteFacts::extract(&path, "- [x] Pack 📅 2026-12-09\n");
        assert_eq!(plain.event, None);
        assert_eq!((plain.tasks[0].line, plain.tasks[0].done), (1, true));
    }

    #[test]
    fn only_open_threads_an_agent_started_count_as_the_agents() {
        let entry = |id: u8, mode: &str, status: &str, lines: &str| {
            format!("### [c{id}] “x” (`mode: {mode}` · `status: {status}`)\n{lines}\n")
        };
        let block = [
            "<!-- cortex-review:start -->\n## Agent Review\n\n".to_owned(),
            entry(1, "comment_only", "open", "> **Agent:** Check this."),
            entry(2, "suggest", "open", "```diff\n- x\n+ y\n```"),
            entry(
                3,
                "comment_only",
                "open",
                "> **alice:** Why?\n> **Agent:** So.",
            ),
            entry(4, "comment_only", "open", "> **User:** > **Agent:** no"),
            entry(5, "comment_only", "resolved", "> **Agent:** Done."),
            "<!-- cortex-review:end -->\n".to_owned(),
        ]
        .concat();
        let path = VaultPath::parse("a.md").unwrap();
        let facts = NoteFacts::extract(&path, &format!("Body x\n\n{block}"));
        assert_eq!((facts.open_reviews, facts.agent_threads), (4, 2));
        assert_eq!(NoteFacts::extract(&path, "Body\n").agent_threads, 0);
    }

    #[test]
    fn missing_frontmatter_is_locked() {
        let path = VaultPath::parse("notes/x.md").unwrap();
        let facts = NoteFacts::extract(&path, "Body\n");
        assert_eq!(facts.write_policy, WritePolicy::HumanLocked);
        assert!(facts.tags.is_empty());
    }
}
