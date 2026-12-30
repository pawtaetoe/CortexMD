use crate::index::extract::Observation;
use crate::index::index_db::NoteListing;
use crate::store::hash::RevHash;

// Rough characters per token for budgeting; no tokenizer is shipped.
const CHARS_PER_TOKEN: usize = 4;
const CUT_NOTE: &str = "… (cut to fit max_tokens; kb_read for the rest)\n";

// What a project briefing is made of (docs/02 §3, kb_briefing).
pub(crate) struct BriefingParts<'a> {
    // Put before every path named, for an endpoint serving more than one vault.
    pub prefix: &'a str,
    pub title: &'a str,
    pub path: &'a str,
    pub rev_hash: &'a RevHash,
    // The project note's `[decision]` and `[constraint]` bullets.
    pub observations: Vec<&'a Observation>,
    // The newest session handoffs, newest first, as (path, body).
    pub sessions: Vec<(String, String)>,
    // Pages one link away, either direction.
    pub linked: Vec<NoteListing>,
    pub body: &'a str,
}

// The briefing as Markdown within about `max_tokens`:
// - Sections go in priority order: decisions, sessions, linked pages, then the note.
// - The section that overflows is cut at a line, and nothing follows it.
pub(crate) fn assemble(parts: &BriefingParts, max_tokens: usize) -> String {
    let mut briefing = Budget {
        text: format!(
            "# {}\npath: {}{} · rev_hash: {}\n",
            parts.title, parts.prefix, parts.path, parts.rev_hash
        ),
        limit: max_tokens.saturating_mul(CHARS_PER_TOKEN),
        full: false,
    };
    let observations: String = parts
        .observations
        .iter()
        .map(|observation| format!("- [{}] {}\n", observation.tag, observation.content))
        .collect();
    briefing.add("Decisions & Constraints", &observations);
    let sessions: String = parts
        .sessions
        .iter()
        .map(|(path, body)| format!("### {}{path}\n{}\n", parts.prefix, body.trim()))
        .collect();
    briefing.add("Recent Sessions", &sessions);
    let linked: String = parts
        .linked
        .iter()
        .map(|note| format!("- {} ({}{})\n", note.title, parts.prefix, note.path))
        .collect();
    briefing.add("Linked Pages", &linked);
    briefing.add("Project Note", parts.body.trim());
    briefing.text
}

struct Budget {
    text: String,
    // In characters.
    limit: usize,
    full: bool,
}

impl Budget {
    // Adds a section unless it is empty or an earlier one filled the budget.
    fn add(&mut self, heading: &str, content: &str) {
        if self.full || content.trim().is_empty() {
            return;
        }
        let section = format!("\n## {heading}\n{}\n", content.trim_end());
        let used = self.text.chars().count();
        if used + section.chars().count() <= self.limit {
            self.text.push_str(&section);
            return;
        }
        self.full = true;
        let room = self.limit.saturating_sub(used + CUT_NOTE.chars().count());
        let mut kept = 0;
        let lines = section.split_inclusive('\n').take_while(|line| {
            kept += line.chars().count();
            kept <= room
        });
        let cut: String = lines.collect();
        // A heading alone tells the agent nothing.
        if cut.lines().count() > 2 {
            self.text.push_str(&cut);
        }
        self.text.push_str(CUT_NOTE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation(tag: &str, content: &str) -> Observation {
        Observation {
            tag: tag.to_owned(),
            content: content.to_owned(),
        }
    }

    fn briefing(max_tokens: usize) -> String {
        let decision = observation("decision", "Use Rust");
        let rev = RevHash::of(b"x");
        let parts = BriefingParts {
            prefix: "",
            title: "CortexMD",
            path: "projects/cortexmd.md",
            rev_hash: &rev,
            observations: vec![&decision],
            sessions: vec![(
                "handoffs/a.md".to_owned(),
                "## Summary\n\nDid it.\n".to_owned(),
            )],
            linked: vec![NoteListing {
                path: "sync.md".to_owned(),
                title: "Sync".to_owned(),
                icon: None,
                agent_threads: 0,
            }],
            body: "Line one.\nLine two runs on, well past the note saying the briefing was cut.\n",
        };
        assemble(&parts, max_tokens)
    }

    #[test]
    fn a_roomy_budget_gets_every_section_in_priority_order() {
        let rev = RevHash::of(b"x");
        assert_eq!(
            briefing(1000),
            format!(
                "# CortexMD\npath: projects/cortexmd.md · rev_hash: {rev}\n\n## Decisions & Constraints\n- [decision] Use Rust\n\n## Recent Sessions\n### handoffs/a.md\n## Summary\n\nDid it.\n\n## Linked Pages\n- Sync (sync.md)\n\n## Project Note\nLine one.\nLine two runs on, well past the note saying the briefing was cut.\n"
            ),
        );
    }

    #[test]
    fn a_tight_budget_cuts_the_overflowing_section_and_stops() {
        let full = briefing(1000);
        let cut_at = full[..full.find("Line two").unwrap()].chars().count();
        // Room for everything up to the note's first line, plus the cut note.
        let tokens = (cut_at + CUT_NOTE.chars().count()).div_ceil(CHARS_PER_TOKEN);
        let cut = briefing(tokens);
        assert!(
            cut.ends_with(&format!("## Project Note\nLine one.\n{CUT_NOTE}")),
            "{cut}"
        );
        assert!(cut.chars().count() <= tokens * CHARS_PER_TOKEN);

        let tiny = briefing(1);
        assert!(tiny.starts_with("# CortexMD\n"));
        assert!(tiny.ends_with(CUT_NOTE));
        assert!(!tiny.contains("## "), "{tiny}");
    }
}
