// Template placeholders (docs/01 §1, Template Placeholders): `{{title}}`, `{{date}}`
// (`YYYY-MM-DD`) and `{{time}}` (`HH:MM`) are filled in the frontmatter and the body; other
// `{{...}}` text is left as it is.

use serde_norway::{Mapping, Value};

use crate::notes::envelope::{Envelope, PAGE_ID_KEY, edit_frontmatter, without_page_id};

const OPEN: &str = "{{";
const CLOSE: &str = "}}";
const TITLE_KEY: &str = "title";

// The values a new page's placeholders take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placeholders<'a> {
    pub title: &'a str,
    pub date: &'a str,
    pub time: &'a str,
}

impl Placeholders<'_> {
    // A new page's text from a template's:
    // - Frontmatter values are filled as YAML values, so a title holding `:` or quotes stays
    //   valid; the page `id` is dropped, and `title` is the page's own unless the template's
    //   title holds a placeholder. Frontmatter that isn't a YAML mapping is filled as text.
    // - The body is filled as text; a review block is not copied.
    pub(crate) fn instantiate(&self, template: &str) -> String {
        let envelope = Envelope::split(template);
        let frontmatter = match envelope.frontmatter {
            Some(block) => self.frontmatter(block),
            None => edit_frontmatter("", &[(TITLE_KEY, Some(Value::from(self.title)))])
                .unwrap_or_default(),
        };
        format!("{frontmatter}{}", self.text(envelope.body))
    }

    fn frontmatter(&self, block: &str) -> String {
        let Some(map) = Envelope::split(block).frontmatter_map() else {
            return self.text(&without_page_id(block));
        };
        let mut edits = Vec::new();
        let mut titled = false;
        for (key, value) in &map {
            let Some(key) = key.as_str() else { continue };
            if key == PAGE_ID_KEY {
                edits.push((key, None));
                continue;
            }
            let filled = self.value(value);
            if filled != *value {
                titled |= key == TITLE_KEY;
                edits.push((key, Some(filled)));
            }
        }
        if !titled {
            edits.push((TITLE_KEY, Some(Value::from(self.title))));
        }
        edit_frontmatter(block, &edits).unwrap_or_else(|_| self.text(&without_page_id(block)))
    }

    // `value` with placeholders filled in its text. Unquoted, `{{date}}` reads as a YAML flow
    // mapping, so that form counts as the placeholder too.
    fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(text)),
            Value::Sequence(items) => {
                Value::Sequence(items.iter().map(|v| self.value(v)).collect())
            }
            Value::Mapping(map) => match bare_placeholder(map).and_then(|name| self.named(name)) {
                Some(filled) => Value::from(filled),
                None => Value::Mapping(
                    map.iter()
                        .map(|(key, value)| (key.clone(), self.value(value)))
                        .collect(),
                ),
            },
            other => other.clone(),
        }
    }

    // `text` with each known `{{name}}` replaced, in one pass, so a filled title holding
    // `{{date}}` stays as typed.
    pub(crate) fn text(&self, text: &str) -> String {
        let mut filled = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find(OPEN) {
            filled.push_str(&rest[..start]);
            let after = &rest[start + OPEN.len()..];
            let known = after
                .find(CLOSE)
                .and_then(|end| Some((end, self.named(&after[..end])?)));
            match known {
                Some((end, value)) => {
                    filled.push_str(value);
                    rest = &after[end + CLOSE.len()..];
                }
                None => {
                    filled.push_str(OPEN);
                    rest = after;
                }
            }
        }
        filled.push_str(rest);
        filled
    }

    fn named(&self, name: &str) -> Option<&str> {
        match name {
            "title" => Some(self.title),
            "date" => Some(self.date),
            "time" => Some(self.time),
            _ => None,
        }
    }
}

// `name` for the mapping `{{name}}` parses as: `{ {name: null}: null }`.
fn bare_placeholder(map: &Mapping) -> Option<&str> {
    let [(Value::Mapping(inner), Value::Null)] = map.iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    let [(name, Value::Null)] = inner.iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    name.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Placeholders = Placeholders {
        title: "Q3: \"Plan\"",
        date: "2026-12-08",
        time: "09:05",
    };

    fn frontmatter_of(text: &str) -> Mapping {
        Envelope::split(text).frontmatter_map().unwrap()
    }

    #[test]
    fn fills_frontmatter_and_body_leaving_unknown_placeholders() {
        let template = "---\ntitle: \"{{title}}\"\ndate: \"{{date}}\"\ntags: [meeting, \"{{date}}\"]\nnote: \"{{who}} at {{time}}\"\n---\n# {{title}}\n\n{{date}} {{time}} {{unknown}} {{\n";
        let page = AT.instantiate(template);
        let map = frontmatter_of(&page);
        assert_eq!(map["title"], Value::from("Q3: \"Plan\""));
        assert_eq!(map["date"], Value::from("2026-12-08"));
        assert_eq!(
            map["tags"],
            Value::Sequence(vec![Value::from("meeting"), Value::from("2026-12-08")])
        );
        assert_eq!(map["note"], Value::from("{{who}} at 09:05"));
        assert!(
            page.ends_with("# Q3: \"Plan\"\n\n2026-12-08 09:05 {{unknown}} {{\n"),
            "{page}"
        );
    }

    #[test]
    fn unquoted_placeholders_fill_as_values() {
        let page = AT.instantiate("---\ntitle: {{title}}\ndate: {{date}}\n---\nBody\n");
        let map = frontmatter_of(&page);
        assert_eq!(map["title"], Value::from("Q3: \"Plan\""));
        assert_eq!(map["date"], Value::from("2026-12-08"));
    }

    #[test]
    fn the_page_takes_its_own_title_and_never_the_id() {
        let template = "---\n# kept comment\ntitle: Meeting template\nid: 7c1e9a2b4f30\nstatus: active\n---\nBody\n";
        let page = AT.instantiate(template);
        assert!(page.contains("# kept comment\n"), "{page}");
        let map = frontmatter_of(&page);
        assert_eq!(map["title"], Value::from("Q3: \"Plan\""));
        assert_eq!(map["status"], Value::from("active"));
        assert!(!map.contains_key("id"));
    }

    #[test]
    fn a_template_without_frontmatter_gains_a_title() {
        let page = AT.instantiate("Notes for {{date}}\n");
        assert_eq!(frontmatter_of(&page)["title"], Value::from("Q3: \"Plan\""));
        assert!(page.ends_with("---\nNotes for 2026-12-08\n"));
    }

    #[test]
    fn a_filled_title_holding_a_placeholder_stays_as_typed() {
        let at = Placeholders {
            title: "{{date}} notes",
            ..AT
        };
        assert_eq!(at.text("{{title}}"), "{{date}} notes");
    }

    #[test]
    fn unreadable_frontmatter_is_filled_as_text() {
        let page = AT.instantiate("---\ntitle: [unclosed {{date}}\n---\nBody\n");
        assert!(
            page.starts_with("---\ntitle: [unclosed 2026-12-08\n---\n"),
            "{page}"
        );
    }
}
