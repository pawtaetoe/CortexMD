use std::fmt;

use serde_norway::Mapping;

use crate::error::{Result, VaultError};
use crate::notes::actor::{Actor, ActorKind};
use crate::notes::envelope::{Envelope, WRITE_POLICY_KEY, frontmatter_str};
use crate::notes::path::VaultPath;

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
    const ALL: [Self; 5] = [
        Self::HumanLocked,
        Self::ReviewOnly,
        Self::AppendOnly,
        Self::Hybrid,
        Self::AgentManaged,
    ];
    // The `write_policy` values, in `ALL` order.
    pub(crate) const NAMES: &'static [&'static str] = &[
        "human_locked",
        "review_only",
        "append_only",
        "hybrid",
        "agent_managed",
    ];

    pub(crate) fn parse(value: &str) -> Option<Self> {
        let index = Self::NAMES.iter().position(|name| *name == value)?;
        Some(Self::ALL[index])
    }

    pub fn as_str(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    pub fn of_note(path: &VaultPath, text: &str) -> Self {
        Self::from_frontmatter(path, Envelope::split(text).frontmatter_map().as_ref())
    }

    // Missing or invalid frontmatter, AGENTS.md, and templates are locked (docs/01 §2).
    pub(crate) fn from_frontmatter(path: &VaultPath, frontmatter: Option<&Mapping>) -> Self {
        if always_locked(path) {
            return Self::HumanLocked;
        }
        frontmatter
            .and_then(|map| frontmatter_str(map, WRITE_POLICY_KEY))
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

// Checks one change against `current`, the file as the write lock finds it:
// - `op: None` marks a change outside the matrix (a capture, a copy, a Bin restore).
// - A create has no policy yet, but agents never create an always-locked note.
pub(crate) fn authorize_change(
    actor: &Actor,
    op: Option<AgentOp>,
    path: &VaultPath,
    current: Option<&[u8]>,
) -> Result<()> {
    if actor.kind != ActorKind::Agent || !path.is_note() {
        return Ok(());
    }
    match (current, op) {
        (Some(bytes), Some(op)) => {
            let policy = WritePolicy::of_note(path, &String::from_utf8_lossy(bytes));
            authorize(actor, op, path, policy)
        }
        (None, _) if always_locked(path) => Err(VaultError::PolicyDenied {
            path: path.as_str().to_owned(),
            policy: WritePolicy::HumanLocked,
        }),
        _ => Ok(()),
    }
}

// Notes an agent may never change, so it can never plant persistent instructions.
// Folded, so a case variant can't reach them on a case-insensitive filesystem.
fn always_locked(path: &VaultPath) -> bool {
    is_template(path) || path.fold_key() == "agents.md"
}

// Under the root `templates/` folder, ignoring case (docs/01 §1).
pub(crate) fn is_template(path: &VaultPath) -> bool {
    path.fold_key().starts_with("templates/")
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
        for path in ["templates/daily.md", "agents.md", "Templates/daily.md"] {
            assert_eq!(
                WritePolicy::of_note(&note(path), &text),
                WritePolicy::HumanLocked,
                "{path}"
            );
        }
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
