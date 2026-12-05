use std::fmt;

use serde_norway::Mapping;

use crate::actor::{Actor, ActorKind};
use crate::envelope::{Envelope, frontmatter_str};
use crate::error::{Result, VaultError};
use crate::path::VaultPath;

const APPEND_ONLY_HEADINGS: &[&str] = &["Session Log", "Decisions"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritePolicy {
    HumanLocked,
    ReviewOnly,
    AppendOnly,
    Hybrid,
    AgentManaged,
}

impl WritePolicy {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "human_locked" => Some(Self::HumanLocked),
            "review_only" => Some(Self::ReviewOnly),
            "append_only" => Some(Self::AppendOnly),
            "hybrid" => Some(Self::Hybrid),
            "agent_managed" => Some(Self::AgentManaged),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::HumanLocked => "human_locked",
            Self::ReviewOnly => "review_only",
            Self::AppendOnly => "append_only",
            Self::Hybrid => "hybrid",
            Self::AgentManaged => "agent_managed",
        }
    }

    pub fn of_note(path: &VaultPath, text: &str) -> Self {
        Self::from_frontmatter(path, Envelope::split(text).frontmatter_map().as_ref())
    }

    // Missing or invalid frontmatter, AGENTS.md, and templates are locked (docs/01 §2).
    pub(crate) fn from_frontmatter(path: &VaultPath, frontmatter: Option<&Mapping>) -> Self {
        let always_locked = path.as_str() == "AGENTS.md" || path.as_str().starts_with("templates/");
        if always_locked {
            return Self::HumanLocked;
        }
        frontmatter
            .and_then(|map| frontmatter_str(map, "write_policy"))
            .and_then(Self::parse)
            .unwrap_or(Self::HumanLocked)
    }
}

impl fmt::Display for WritePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// Agent changes gated by the policy matrix; reads are always allowed.
#[derive(Clone, Copy, Debug)]
pub enum AgentOp<'a> {
    PatchReplace,
    PatchAppend { heading: &'a str },
    Review,
    MoveSubject,
    MoveReferrer,
    LogSessionAppend,
}

// Humans and sync are never restricted; agents follow docs/01 §2.
pub fn authorize(actor: &Actor, op: AgentOp, path: &VaultPath, policy: WritePolicy) -> Result<()> {
    if actor.kind != ActorKind::Agent || agent_allowed(op, policy) {
        return Ok(());
    }
    Err(VaultError::PolicyDenied {
        path: path.as_str().to_owned(),
        policy,
    })
}

fn agent_allowed(op: AgentOp, policy: WritePolicy) -> bool {
    use WritePolicy::*;
    match policy {
        HumanLocked => false,
        Hybrid | AgentManaged => true,
        ReviewOnly => matches!(op, AgentOp::Review),
        AppendOnly => match op {
            AgentOp::PatchAppend { heading } => {
                APPEND_ONLY_HEADINGS.contains(&heading.trim_start_matches('#').trim())
            }
            AgentOp::Review | AgentOp::MoveReferrer | AgentOp::LogSessionAppend => true,
            AgentOp::PatchReplace | AgentOp::MoveSubject => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn with_policy(policy: &str) -> String {
        format!("---\ntitle: T\nwrite_policy: {policy}\n---\nBody\n")
    }

    #[test]
    fn reads_policy_from_frontmatter() {
        let path = note("essays/draft.md");
        assert_eq!(
            WritePolicy::of_note(&path, &with_policy("review_only")),
            WritePolicy::ReviewOnly
        );
        assert_eq!(
            WritePolicy::of_note(&path, &with_policy("hybrid")),
            WritePolicy::Hybrid
        );
    }

    #[test]
    fn defaults_to_locked() {
        let path = note("essays/draft.md");
        for text in [
            "No frontmatter.\n",
            "---\ntitle: T\n---\nNo policy key.\n",
            "---\nwrite_policy: wide_open\n---\n",
            "---\nwrite_policy: [unbalanced\n---\n",
        ] {
            assert_eq!(
                WritePolicy::of_note(&path, text),
                WritePolicy::HumanLocked,
                "{text:?}"
            );
        }
    }

    #[test]
    fn agents_md_and_templates_always_locked() {
        let text = with_policy("agent_managed");
        assert_eq!(
            WritePolicy::of_note(&note("AGENTS.md"), &text),
            WritePolicy::HumanLocked
        );
        assert_eq!(
            WritePolicy::of_note(&note("templates/daily.md"), &text),
            WritePolicy::HumanLocked
        );
    }

    #[test]
    fn policy_matrix() {
        use AgentOp::*;
        use WritePolicy::*;
        let path = note("projects/x.md");
        let agent = Actor::new("me", ActorKind::Agent);
        let cases = [
            (PatchReplace, HumanLocked, false),
            (PatchReplace, ReviewOnly, false),
            (PatchReplace, AppendOnly, false),
            (PatchReplace, Hybrid, true),
            (
                PatchAppend {
                    heading: "## Session Log",
                },
                AppendOnly,
                true,
            ),
            (
                PatchAppend {
                    heading: "Decisions",
                },
                AppendOnly,
                true,
            ),
            (PatchAppend { heading: "Notes" }, AppendOnly, false),
            (PatchAppend { heading: "Notes" }, ReviewOnly, false),
            (Review, HumanLocked, false),
            (Review, ReviewOnly, true),
            (Review, AppendOnly, true),
            (MoveSubject, AppendOnly, false),
            (MoveSubject, AgentManaged, true),
            (MoveReferrer, ReviewOnly, false),
            (MoveReferrer, AppendOnly, true),
            (LogSessionAppend, ReviewOnly, false),
            (LogSessionAppend, AppendOnly, true),
        ];
        for (op, policy, allowed) in cases {
            let result = authorize(&agent, op, &path, policy);
            assert_eq!(result.is_ok(), allowed, "{op:?} on {policy}");
        }
    }

    #[test]
    fn humans_are_never_restricted() {
        let human = Actor::new("me", ActorKind::Human);
        let path = note("AGENTS.md");
        assert!(
            authorize(
                &human,
                AgentOp::PatchReplace,
                &path,
                WritePolicy::HumanLocked
            )
            .is_ok()
        );
    }
}
