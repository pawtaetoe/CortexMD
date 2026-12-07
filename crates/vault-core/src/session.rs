use crate::vault::{LocalTime, single_line};

// Where a project note keeps one bullet per session (docs/02 §3, kb_log_session).
pub(crate) const SESSION_LOG_HEADING: &str = "## Session Log";

// One agent session, as `Vault::log_session` records it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionLog {
    pub project: String,
    pub summary: String,
    pub changes: Vec<String>,
    pub decisions: Vec<String>,
    pub blockers: Vec<String>,
    pub next_steps: Vec<String>,
}

impl SessionLog {
    // `handoffs/YYYY-MM-DD-HHMM-<project>-<device>`, the handoff note's path without `.md`.
    pub(crate) fn handoff_slug(&self, at: LocalTime, device: &str) -> String {
        let time = at.time.replace(':', "");
        format!("handoffs/{}-{time}-{}-{device}", at.date, self.project)
    }

    // The handoff note's body: the summary, then a list for each kind given.
    pub(crate) fn handoff_body(&self) -> String {
        let mut body = format!("## Summary\n\n{}\n", self.summary.trim());
        let lists = [
            ("Changes", &self.changes),
            ("Decisions", &self.decisions),
            ("Blockers", &self.blockers),
            ("Next Steps", &self.next_steps),
        ];
        for (heading, items) in lists {
            if items.is_empty() {
                continue;
            }
            body.push_str(&format!("\n## {heading}\n\n"));
            for item in items {
                body.push_str(&format!("- {}\n", single_line(item)));
            }
        }
        body
    }

    // The project note's dated bullet, linking to the handoff.
    pub(crate) fn log_line(&self, at: LocalTime, handoff_slug: &str) -> String {
        let summary = single_line(&self.summary);
        format!("- {} {} {summary} ([[{handoff_slug}]])", at.date, at.time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: LocalTime = LocalTime {
        date: "2026-12-07",
        time: "09:05",
    };

    fn log() -> SessionLog {
        SessionLog {
            project: "cortexmd".to_owned(),
            summary: "Built the\nMCP crate.".to_owned(),
            changes: vec!["Added tools".to_owned(), "Wrote  tests".to_owned()],
            decisions: Vec::new(),
            blockers: Vec::new(),
            next_steps: vec!["Mount it".to_owned()],
        }
    }

    #[test]
    fn handoff_slug_carries_the_local_minute_project_and_device() {
        assert_eq!(
            log().handoff_slug(AT, "alice-laptop"),
            "handoffs/2026-12-07-0905-cortexmd-alice-laptop",
        );
    }

    #[test]
    fn handoff_body_lists_only_the_kinds_given() {
        assert_eq!(
            log().handoff_body(),
            "## Summary\n\nBuilt the\nMCP crate.\n\n## Changes\n\n- Added tools\n- Wrote tests\n\n## Next Steps\n\n- Mount it\n",
        );
    }

    #[test]
    fn log_line_is_one_dated_bullet_linking_the_handoff() {
        assert_eq!(
            log().log_line(AT, "handoffs/x"),
            "- 2026-12-07 09:05 Built the MCP crate. ([[handoffs/x]])",
        );
    }
}
