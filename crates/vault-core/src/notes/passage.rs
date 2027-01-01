use crate::error::{Result, VaultError};
use crate::notes::envelope::Envelope;
use crate::notes::review::block_last;

// The note with the one place its body holds `old` holding `new` instead:
// - Matches exactly, code and line breaks included.
// - Frontmatter and the review block are never matched, and the edit can't add frontmatter.
// - `path` names the note in errors.
pub fn replace_passage(path: &str, text: &str, old: &str, new: &str) -> Result<String> {
    let text = &*block_last(text);
    let envelope = Envelope::split(text);
    let body = envelope.body;
    let matches = match_count(body, old);
    let Some((before, after)) = body.split_once(old).filter(|_| matches > 0) else {
        return Err(VaultError::NotFound(format!("the text “{old}” in {path}")));
    };
    if matches > 1 {
        return Err(VaultError::AmbiguousQuote {
            path: path.to_owned(),
            quote: old.to_owned(),
            matches,
        });
    }
    let edited = Envelope {
        body: &format!("{before}{new}{after}"),
        ..envelope
    }
    .assemble();
    // New frontmatter could loosen the note's own write policy.
    if Envelope::split(&edited).frontmatter != envelope.frontmatter {
        return Err(VaultError::FrontmatterRejected {
            path: path.to_owned(),
            problem: "the new text would change the page's properties".to_owned(),
        });
    }
    Ok(edited)
}

// Places `body` holds `old`, overlapping ones too; none for an empty `old`.
fn match_count(body: &str, old: &str) -> usize {
    if old.is_empty() {
        return 0;
    }
    body.char_indices()
        .filter(|(index, _)| body[*index..].starts_with(old))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    const NOTE: &str = "---\ntitle: Plan\n---\nIntro [a](b.md)\n\n## Steps\n\nOne\nTwo\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n";

    fn replace(text: &str, old: &str, new: &str) -> Result<String> {
        replace_passage("plan.md", text, old, new)
    }

    fn code(result: Result<String>) -> ErrorCode {
        result.unwrap_err().code()
    }

    #[test]
    fn replaces_text_above_the_first_heading_and_nothing_else() {
        let edited = replace(NOTE, "[a](b.md)", "[[b|a]]").unwrap();
        assert_eq!(
            edited,
            "---\ntitle: Plan\n---\nIntro [[b|a]]\n\n## Steps\n\nOne\nTwo\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n"
        );
    }

    #[test]
    fn replaces_text_across_lines() {
        assert_eq!(
            replace("One\nTwo\nThree\n", "One\nTwo", "1").unwrap(),
            "1\nThree\n"
        );
    }

    #[test]
    fn empty_new_text_removes_the_passage() {
        assert_eq!(replace("One, two\n", ", two", "").unwrap(), "One\n");
    }

    #[test]
    fn text_outside_the_body_is_not_found() {
        for old in ["title: Plan", "Agent Review", "one", ""] {
            assert_eq!(code(replace(NOTE, old, "x")), ErrorCode::NotFound, "{old}");
        }
    }

    #[test]
    fn repeated_text_is_refused_with_its_count() {
        for (text, old, count) in [("día y día\n", "día", 2), ("aaa\n", "aa", 2)] {
            assert!(matches!(
                replace(text, old, "x"),
                Err(VaultError::AmbiguousQuote { matches, ref path, .. }) if matches == count && path == "plan.md"
            ));
        }
    }

    #[test]
    fn new_text_cannot_become_frontmatter() {
        let policy = "---\nwrite_policy: agent_managed\n---\n";
        assert_eq!(
            code(replace("Intro\n", "Intro\n", policy)),
            ErrorCode::FrontmatterInvalid
        );
        // Below the top it is plain text.
        let below = replace("Top\n\nIntro\n", "Intro\n", policy).unwrap();
        assert_eq!(below, format!("Top\n\n{policy}"));
    }
}
