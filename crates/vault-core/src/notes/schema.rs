use serde_norway::{Mapping, Value};

use crate::error::{Result, VaultError};
use crate::notes::envelope::Envelope;
use crate::notes::path::VaultPath;
use crate::notes::policy::WritePolicy;
use crate::notes::yaml::{YamlError, read_yaml};

// What a known frontmatter key holds (docs/01 §2).
enum Shape {
    Text,
    TextList,
    OneOf(&'static [&'static str]),
}

const KNOWN_KEYS: &[(&str, Shape)] = &[
    ("title", Shape::Text),
    ("type", Shape::Text),
    (
        "status",
        Shape::OneOf(&["active", "review", "backlog", "done", "archived"]),
    ),
    ("author", Shape::OneOf(&["human", "agent", "hybrid"])),
    ("write_policy", Shape::OneOf(WritePolicy::NAMES)),
    ("review_mode", Shape::OneOf(&["comment_only", "suggest"])),
    ("tags", Shape::TextList),
    ("icon", Shape::Text),
    ("cover", Shape::Text),
];

// Checks the frontmatter of `text`, about to be written at `path` over `replaced`:
// - It must parse as YAML `key: value` lines between closed `---` fences.
// - Known keys it sets or changes must hold what docs/01 §2 gives; keys it keeps as
//   `replaced` has them are left alone, so older notes stay editable.
pub fn check_frontmatter(path: &VaultPath, text: &str, replaced: Option<&str>) -> Result<()> {
    let rejected = |problem: String| VaultError::FrontmatterRejected {
        path: path.as_str().to_owned(),
        problem,
    };
    let envelope = Envelope::split(text);
    if envelope.has_unreadable_frontmatter() {
        // An unclosed leading `---` the note already had (a rule, say) is kept, not brought.
        if replaced.is_some_and(|text| Envelope::split(text).has_unreadable_frontmatter()) {
            return Ok(());
        }
        return Err(rejected("has no closing --- line".to_owned()));
    }
    let Some(yaml) = envelope.frontmatter_yaml() else {
        return Ok(());
    };
    let map = read_yaml::<Option<Mapping>>(yaml)
        .map_err(|error| {
            rejected(match error {
                YamlError::TooMuch => error.to_string(),
                YamlError::Invalid(_) => "isn't valid YAML `key: value` lines".to_owned(),
            })
        })?
        .unwrap_or_default();
    let old = replaced.and_then(|text| Envelope::split(text).frontmatter_map());
    for (key, shape) in KNOWN_KEYS {
        let Some(value) = map.get(*key) else {
            continue;
        };
        if old.as_ref().and_then(|old| old.get(*key)) == Some(value) {
            continue;
        }
        let fits = match shape {
            Shape::Text => value.is_string(),
            Shape::TextList => value
                .as_sequence()
                .is_some_and(|items| items.iter().all(Value::is_string)),
            Shape::OneOf(names) => value.as_str().is_some_and(|value| names.contains(&value)),
        };
        if !fits {
            return Err(rejected(match shape {
                Shape::Text => format!("sets `{key}` to something other than text"),
                Shape::TextList => format!("sets `{key}` to something other than a list of text"),
                Shape::OneOf(names) => format!(
                    "sets `{key}` to something other than one of {}",
                    names.join(", ")
                ),
            }));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str, replaced: Option<&str>) -> Result<()> {
        check_frontmatter(&VaultPath::parse("x.md").unwrap(), text, replaced)
    }

    fn rejected(result: Result<()>) -> bool {
        matches!(result, Err(VaultError::FrontmatterRejected { .. }))
    }

    #[test]
    fn accepts_spec_shaped_absent_and_empty_frontmatter() {
        for text in [
            "---\ntitle: T\ntype: essay\nstatus: review\nauthor: agent\nwrite_policy: hybrid\nreview_mode: suggest\ntags: [a, b]\nicon: \"🧠\"\ncover: 3f9a1c2b7d4e.jpg\nmine: [1, 2]\n---\nBody\n",
            "Body only.\n",
            "---\n---\nBody\n",
        ] {
            assert!(check(text, None).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn refuses_frontmatter_that_does_not_parse() {
        for text in [
            "---\ntitle: [unclosed\n---\n",
            "---\n- a list\n---\n",
            "---\ntitle: never closed\n",
        ] {
            assert!(rejected(check(text, None)), "{text:?}");
        }
    }

    #[test]
    fn an_unclosed_fence_the_note_already_had_is_kept() {
        let old = "---\n- 08:00 a\n";
        assert!(check("---\n- 08:00 a\n- 09:00 b\n", Some(old)).is_ok());
        assert!(rejected(check("---\ntitle: T\n", Some("Body\n"))));
    }

    #[test]
    fn refuses_known_keys_of_the_wrong_shape() {
        for text in [
            "---\ntitle: [a]\n---\n",
            "---\nstatus: draft\n---\n",
            "---\nauthor: robot\n---\n",
            "---\nwrite_policy: wide_open\n---\n",
            "---\nreview_mode: rewrite\n---\n",
            "---\ntags: solo\n---\n",
            "---\ntags: [a, [b]]\n---\n",
            "---\ncover: 12\n---\n",
        ] {
            assert!(rejected(check(text, None)), "{text:?}");
        }
    }

    #[test]
    fn keys_kept_as_they_were_are_not_checked() {
        let old = "---\nstatus: draft\ntitle: Old\n---\nBody\n";
        assert!(check("---\nstatus: draft\ntitle: New\n---\nMore\n", Some(old)).is_ok());
        assert!(rejected(check(
            "---\nstatus: drafted\ntitle: Old\n---\n",
            Some(old)
        )));
    }
}
