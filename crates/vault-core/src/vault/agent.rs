// Note operations made for the MCP tools (docs/02 §3); every write goes through the writer.
use serde_norway::{Mapping, Value};

use super::{
    LocalTime, MAX_WRITE_ATTEMPTS, NoteDraft, Vault, is_kebab, note_markdown, slug_of,
    with_properties,
};
use crate::agent::briefing::{self, BriefingParts};
use crate::agent::session::{SESSION_LOG_HEADING, SessionLog};
use crate::error::{Result, VaultError};
use crate::index::extract::NoteFacts;
use crate::index::index_db::NoteListing;
use crate::index::links::link_line;
use crate::notes::actor::Actor;
use crate::notes::calendar::{EventDates, days_between, shifted_date};
use crate::notes::envelope::{Envelope, frontmatter_str};
use crate::notes::passage::replace_passage;
use crate::notes::path::VaultPath;
use crate::notes::policy::{AgentOp, WritePolicy, authorize};
use crate::notes::property_defs::name_problem;
use crate::notes::schema::check_frontmatter;
use crate::notes::section::{self, Heading, SectionMode, slice_lines};
use crate::store::hash::RevHash;
use crate::store::writer::Change;

// The built-in properties agents may change.
const AGENT_KEYS: [&str; 2] = ["tags", "status"];

// Where project notes and session handoffs live (docs/02 §3).
const PROJECTS_DIR: &str = "projects";
const HANDOFFS_DIR: &str = "handoffs";
// Handoffs a briefing includes.
const BRIEFING_SESSIONS: usize = 2;
const BRIEFING_TAGS: [&str; 2] = ["decision", "constraint"];

// A note's structure for an agent to inspect before reading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub rev_hash: RevHash,
    pub headings: Vec<Heading>,
    pub backlinks: Vec<OutlineLink>,
}

// A page linking to the outlined note; `line` is 1-based in that page's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineLink {
    pub path: String,
    pub title: String,
    pub line: usize,
    pub snippet: String,
}

// Lines of a note, or of an attachment's extracted text, with the whole file's hash.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteSlice {
    pub text: String,
    // None for attachments and notes without readable frontmatter.
    pub frontmatter: Option<Mapping>,
    pub rev_hash: RevHash,
    pub start_line: usize,
    pub end_line: usize,
    pub total_lines: usize,
}

// The two notes a session log wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggedSession {
    pub handoff: VaultPath,
    pub project: VaultPath,
    pub project_rev: RevHash,
}

impl Vault {
    // The note's `#`–`###` headings and the pages linking to it, by title.
    pub fn outline(&self, path: &VaultPath) -> Result<Outline> {
        let (text, rev_hash) = self.read_text(path)?;
        let mut backlinks = Vec::new();
        for link in self.linked_from(path)? {
            let referrer = VaultPath::parse(&link.path)?;
            // A page deleted since it was indexed no longer links here.
            let referrer_text = match self.read_text(&referrer) {
                Err(VaultError::NotFound(_)) => continue,
                result => result?.0,
            };
            let envelope = Envelope::split(&referrer_text);
            if let Some(line) = link_line(envelope.body, slug_of(path)) {
                backlinks.push(OutlineLink {
                    path: link.path,
                    title: link.title,
                    line: envelope.body_line() + line - 1,
                    snippet: link.snippet,
                });
            }
        }
        Ok(Outline {
            rev_hash,
            headings: section::outline(&text),
            backlinks,
        })
    }

    // Lines `start` to `end` (1-based, inclusive) of a note or a page's views file, or of an
    // attachment's text as the index extracted it, `[page N]` markers included (docs/02 §3,
    // kb_read).
    pub fn read_lines(
        &self,
        path: &VaultPath,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Result<NoteSlice> {
        let (text, rev_hash, frontmatter) = if path.is_note() {
            let (text, rev) = self.read_text(path)?;
            let frontmatter = Envelope::split(&text).frontmatter_map();
            (text, rev, frontmatter)
        } else if path.is_views() {
            let (text, rev) = self.read_text(path)?;
            (text, rev, None)
        } else {
            let (text, rev) = self.indexer.attachment_text(path)?.ok_or_else(|| {
                VaultError::NotFound(format!("the extracted text of {}", path.as_str()))
            })?;
            (text, rev, None)
        };
        let slice = slice_lines(&text, start, end);
        Ok(NoteSlice {
            text: slice.text.to_owned(),
            frontmatter,
            rev_hash,
            start_line: slice.start,
            end_line: slice.end,
            total_lines: slice.total,
        })
    }

    // Replaces or appends to the section under `heading` of the note read at `expected`, as
    // the policy matrix allows (docs/01 §2); see `section::patch_section`.
    pub fn patch_section(
        &mut self,
        path: &VaultPath,
        heading: &str,
        content: &str,
        mode: SectionMode,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only notes have sections",
            });
        }
        let op = match mode {
            SectionMode::Replace => AgentOp::PatchReplace,
            SectionMode::Append => AgentOp::PatchAppend { heading },
        };
        let text = self.read_for_edit(path, op, expected, actor)?;
        let patched = section::patch_section(&text, heading, content, mode).ok_or_else(|| {
            VaultError::NotFound(format!("the heading “{heading}” in {}", path.as_str()))
        })?;
        let change = Change::Write {
            path: path.clone(),
            bytes: patched.into_bytes(),
            expected: Some(expected.clone()),
            op: Some(op),
        };
        self.commit(vec![change], actor)?
            .into_iter()
            .flatten()
            .next()
            .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))
    }

    // Replaces the one place the body of the note read at `expected` holds `old`; see
    // `passage::replace_passage`.
    pub fn replace_text(
        &mut self,
        path: &VaultPath,
        old: &str,
        new: &str,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        if !path.is_note() {
            return Err(VaultError::PathInvalid {
                path: path.as_str().to_owned(),
                reason: "only a note's text can be replaced",
            });
        }
        let text = self.read_for_edit(path, AgentOp::PatchReplace, expected, actor)?;
        let edited = replace_passage(path.as_str(), &text, old, new)?;
        self.save(path, edited.as_bytes(), Some(expected), actor)
    }

    // Writes the session's handoff note and a dated bullet under the project note's
    // `## Session Log`, in one commit (docs/02 §3, kb_log_session). The project note must
    // exist. `device` tells endpoints' handoffs apart: a device id, or `server`.
    pub fn log_session(
        &mut self,
        log: &SessionLog,
        at: LocalTime,
        device: &str,
        actor: &Actor,
    ) -> Result<LoggedSession> {
        let project = project_path(&log.project)?;
        if device.is_empty() || device.contains('/') {
            return Err(VaultError::PathInvalid {
                path: device.to_owned(),
                reason: "a device id is one path segment",
            });
        }
        let handoff_slug = log.handoff_slug(at, device);
        let handoff = VaultPath::parse(&format!("{handoff_slug}.md"))?;
        let mut properties = Mapping::new();
        properties.insert(Value::from("project"), Value::from(log.project.as_str()));
        let draft = NoteDraft {
            title: format!("{} session {} {}", log.project, at.date, at.time),
            note_type: Some("handoff".to_owned()),
            body: log.handoff_body(),
            tags: Vec::new(),
            properties,
        };
        let handoff_text = note_markdown(&draft, actor)?;
        check_frontmatter(&handoff, &handoff_text, None)?;
        let line = log.log_line(at, &handoff_slug);
        let op = AgentOp::LogSessionAppend;

        let mut last_error = None;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let (text, rev) = self.read_text(&project)?;
            authorize(actor, op, &project, WritePolicy::of_note(&project, &text))?;
            let logged =
                section::patch_section(&text, SESSION_LOG_HEADING, &line, SectionMode::Append)
                    .ok_or_else(|| VaultError::NotFound(project.as_str().to_owned()))?;
            let changes = vec![
                // A new file outside the matrix: creating needs no policy.
                Change::Write {
                    path: handoff.clone(),
                    bytes: handoff_text.clone().into_bytes(),
                    expected: None,
                    op: None,
                },
                Change::Write {
                    path: project.clone(),
                    bytes: logged.into_bytes(),
                    expected: Some(rev),
                    op: Some(op),
                },
            ];
            match self.commit(changes, actor) {
                Err(error @ VaultError::StaleRev { .. }) => last_error = Some(error),
                result => {
                    let project_rev = result?.pop().flatten();
                    let project_rev = project_rev
                        .ok_or_else(|| VaultError::NotFound(project.as_str().to_owned()))?;
                    return Ok(LoggedSession {
                        handoff,
                        project,
                        project_rev,
                    });
                }
            }
        }
        Err(last_error.unwrap_or_else(|| VaultError::NotFound(project.as_str().to_owned())))
    }

    // The project's briefing as Markdown within about `max_tokens` (docs/02 §3, kb_briefing):
    // its `[decision]`/`[constraint]` bullets, newest handoffs, linked pages and note. Every
    // path it names starts with `prefix`, an endpoint's name for this vault.
    pub fn briefing(&self, project: &str, max_tokens: usize, prefix: &str) -> Result<String> {
        let path = project_path(project)?;
        let (text, rev_hash) = self.read_text(&path)?;
        let facts = NoteFacts::extract(&path, &text);
        let parts = BriefingParts {
            prefix,
            title: &facts.title,
            path: path.as_str(),
            rev_hash: &rev_hash,
            observations: facts
                .observations
                .iter()
                .filter(|observation| BRIEFING_TAGS.contains(&observation.tag.as_str()))
                .collect(),
            sessions: self.recent_sessions(project)?,
            linked: self.linked_pages(&path)?,
            body: Envelope::split(&text).body,
        };
        Ok(briefing::assemble(&parts, max_tokens))
    }

    // A new event page: `create_note` with the event's date properties (docs/01 §7).
    // Dates that don't fit are refused with FRONTMATTER_INVALID, never dropped.
    pub fn create_event(
        &mut self,
        slug_path: &str,
        title: &str,
        dates: &EventDates,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        if let Some(problem) = dates.problem() {
            return Err(VaultError::FrontmatterRejected {
                path: format!("{slug_path}.md"),
                problem: problem.to_owned(),
            });
        }
        let draft = NoteDraft {
            title: title.to_owned(),
            note_type: None,
            body: String::new(),
            tags: Vec::new(),
            properties: dates.properties(),
        };
        self.create_note(slug_path, &draft, actor)
    }

    // Moves the event read at `expected` to start on `date`, its `end` shifted by as many
    // days so it keeps its length; its times stay.
    pub fn move_event(
        &mut self,
        path: &VaultPath,
        date: &str,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        let text = self.read_for_edit(path, AgentOp::PatchReplace, expected, actor)?;
        let edited = moved_event(path, &text, date)?;
        self.save(path, edited.as_bytes(), Some(expected), actor)
    }

    // Gives the note read at `expected` a new shown title; its path, and so links to it, stay.
    pub fn rename_note(
        &mut self,
        path: &VaultPath,
        title: &str,
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        let text = self.read_for_edit(path, AgentOp::PatchReplace, expected, actor)?;
        let edited = renamed(path, &text, title)?;
        self.save(path, edited.as_bytes(), Some(expected), actor)
    }

    // Sets (`Some`) or removes (`None`) the properties an agent may change on the note read at
    // `expected`.
    pub fn set_properties(
        &mut self,
        path: &VaultPath,
        edits: &[(&str, Option<Value>)],
        expected: &RevHash,
        actor: &Actor,
    ) -> Result<RevHash> {
        let text = self.read_for_edit(path, AgentOp::PatchReplace, expected, actor)?;
        let edited = with_agent_properties(path, &text, edits)?;
        self.save(path, edited.as_bytes(), Some(expected), actor)
    }

    // The project's newest handoffs as (path, body), newest first: notes under `handoffs/`
    // whose `project` property names it.
    fn recent_sessions(&self, project: &str) -> Result<Vec<(String, String)>> {
        let marker = format!("-{project}-");
        let mut sessions = Vec::new();
        for path in self.indexer.note_paths_under(HANDOFFS_DIR)? {
            if sessions.len() == BRIEFING_SESSIONS {
                break;
            }
            // Cheap name check first; the property settles names like `a-b-device`.
            if !path.contains(&marker) {
                continue;
            }
            let note = VaultPath::parse(&path)?;
            let text = match self.read_text(&note) {
                Err(VaultError::NotFound(_)) => continue,
                result => result?.0,
            };
            let envelope = Envelope::split(&text);
            let frontmatter = envelope.frontmatter_map();
            if frontmatter
                .as_ref()
                .and_then(|map| frontmatter_str(map, "project"))
                == Some(project)
            {
                sessions.push((path, envelope.body.to_owned()));
            }
        }
        Ok(sessions)
    }

    // Pages the note links to or is linked from, by title; handoffs are left out, as the
    // session log links every one.
    fn linked_pages(&self, path: &VaultPath) -> Result<Vec<NoteListing>> {
        let incoming = self.linked_from(path)?.into_iter().map(|link| NoteListing {
            path: link.path,
            title: link.title,
            icon: None,
            // A briefing lists no counts.
            agent_threads: 0,
        });
        let mut pages: Vec<NoteListing> = self.indexer.linked_notes(path)?;
        pages.extend(incoming);
        let handoffs = format!("{HANDOFFS_DIR}/");
        pages.retain(|page| !page.path.starts_with(&handoffs) && page.path != path.as_str());
        pages.sort_by_cached_key(|page| (page.title.to_lowercase(), page.path.clone()));
        pages.dedup_by(|a, b| a.path == b.path);
        Ok(pages)
    }
}

// Event note `text` moved to start on `date`, its `end` shifted by as many days.
pub(super) fn moved_event(path: &VaultPath, text: &str, date: &str) -> Result<String> {
    let frontmatter = Envelope::split(text).frontmatter_map().unwrap_or_default();
    let current = EventDates::from_frontmatter(&frontmatter)
        .ok_or_else(|| VaultError::NotFound(format!("an event date on {}", path.as_str())))?;
    let rejected = |problem: &str| VaultError::FrontmatterRejected {
        path: path.as_str().to_owned(),
        problem: problem.to_owned(),
    };
    let shift = days_between(&current.date, date)
        .ok_or_else(|| rejected("would set date to something other than a YYYY-MM-DD day"))?;
    let mut edits = vec![("date", Some(Value::from(date)))];
    if frontmatter.contains_key("end") {
        let end = shifted_date(&current.end, shift)
            .ok_or_else(|| rejected("would set end past the year 9999"))?;
        edits.push(("end", Some(Value::from(end))));
    }
    with_properties(path, text, &edits)
}

// Note `text` with `title` as its title, which must be one line with something on it.
pub(super) fn renamed(path: &VaultPath, text: &str, title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() || title.contains(char::is_control) {
        return Err(VaultError::FrontmatterRejected {
            path: path.as_str().to_owned(),
            problem: "would set title to something other than one line of text".to_owned(),
        });
    }
    with_properties(path, text, &[("title", Some(Value::from(title)))])
}

// Note `text` with `edits` made, each to a key agents may change:
// - `tags`, `status`, or a name CortexMD gives no meaning of its own.
// - A value is text, a number, a yes or no, or a list of those.
pub(super) fn with_agent_properties(
    path: &VaultPath,
    text: &str,
    edits: &[(&str, Option<Value>)],
) -> Result<String> {
    let rejected = |problem: String| VaultError::FrontmatterRejected {
        path: path.as_str().to_owned(),
        problem,
    };
    if edits.is_empty() {
        return Err(rejected("were given no property to change".to_owned()));
    }
    for (key, value) in edits {
        let own = key.trim() == *key
            && !key.contains(char::is_control)
            && name_problem(key, &[]).is_none();
        if !own && !AGENT_KEYS.contains(key) {
            return Err(rejected(format!(
                "would set {key:?}, which isn't a property agents can change"
            )));
        }
        let fits = value.as_ref().is_none_or(|value| match value {
            Value::Sequence(items) => items.iter().all(is_plain),
            value => is_plain(value),
        });
        if !fits {
            return Err(rejected(format!(
                "would set `{key}` to something other than text, a number, true or false, or a list of those"
            )));
        }
    }
    with_properties(path, text, edits)
}

fn is_plain(value: &Value) -> bool {
    value.is_string() || value.is_number() || value.is_bool()
}

// `projects/<project>.md` for a kebab-case project name.
fn project_path(project: &str) -> Result<VaultPath> {
    if !is_kebab(project) {
        return Err(VaultError::PathInvalid {
            path: project.to_owned(),
            reason: "project must be lowercase kebab-case",
        });
    }
    VaultPath::parse(&format!("{PROJECTS_DIR}/{project}.md"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::attachments::attachment_text::tests::pdf_with_pages;
    use crate::attachments::text_extractor::TextExtractor;
    use crate::error::ErrorCode;
    use crate::notes::actor::ActorKind;

    const AT: LocalTime = LocalTime {
        date: "2026-12-07",
        time: "09:05",
    };

    fn setup() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index-cache");
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open_with(&root, TextExtractor::InProcess, &cache).unwrap();
        (dir, vault)
    }

    fn note(path: &str) -> VaultPath {
        VaultPath::parse(path).unwrap()
    }

    fn agent() -> Actor {
        Actor::new("me", ActorKind::Agent)
    }

    fn human() -> Actor {
        Actor::new("me", ActorKind::Human)
    }

    // Saves `body` under a frontmatter giving `policy`, as a human.
    fn put(vault: &mut Vault, path: &str, body: &str, policy: &str) -> RevHash {
        let text = format!("---\ntitle: {path}\nwrite_policy: {policy}\n---\n{body}");
        let path = note(path);
        let current = vault.read(&path).ok().map(|(_, rev)| rev);
        vault
            .save(&path, text.as_bytes(), current.as_ref(), &human())
            .unwrap()
    }

    fn text(vault: &Vault, path: &str) -> String {
        String::from_utf8(vault.read(&note(path)).unwrap().0).unwrap()
    }

    fn code<T: std::fmt::Debug>(result: Result<T>) -> ErrorCode {
        result.unwrap_err().code()
    }

    fn exists(vault: &Vault, path: &str) -> bool {
        Path::new(&vault.file_path(&note(path))).exists()
    }

    #[test]
    fn outline_gives_headings_rev_and_backlinks_with_their_file_line() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "plan.md", "# Plan\n\n## Goals\n", "hybrid");
        put(
            &mut vault,
            "notes/a.md",
            "Intro\n\nSee [[plan]] here\n",
            "hybrid",
        );
        put(&mut vault, "notes/b.md", "No link\n", "hybrid");

        let outline = vault.outline(&note("plan.md")).unwrap();
        assert_eq!(outline.rev_hash, rev);
        let headings: Vec<(usize, &str, usize)> = outline
            .headings
            .iter()
            .map(|heading| (heading.level, heading.text.as_str(), heading.line))
            .collect();
        assert_eq!(headings, vec![(1, "Plan", 5), (2, "Goals", 7)]);
        assert_eq!(
            outline.backlinks,
            vec![OutlineLink {
                path: "notes/a.md".to_owned(),
                title: "notes/a.md".to_owned(),
                line: 7,
                snippet: "See [[plan]] here".to_owned(),
            }],
        );
        assert_eq!(code(vault.outline(&note("gone.md"))), ErrorCode::NotFound);
    }

    #[test]
    fn read_lines_slices_a_note_and_gives_its_frontmatter() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "plan.md", "one\ntwo\nthree\n", "hybrid");
        let slice = vault
            .read_lines(&note("plan.md"), Some(5), Some(6))
            .unwrap();
        assert_eq!(slice.text, "one\ntwo\n");
        assert_eq!(
            (slice.start_line, slice.end_line, slice.total_lines),
            (5, 6, 7)
        );
        assert_eq!(slice.rev_hash, rev);
        let frontmatter = slice.frontmatter.unwrap();
        assert_eq!(
            frontmatter_str(&frontmatter, "write_policy"),
            Some("hybrid")
        );
        assert_eq!(
            code(vault.read_lines(&note("gone.md"), None, None)),
            ErrorCode::NotFound
        );
    }

    #[test]
    fn read_lines_gives_an_attachments_extracted_text() {
        let (_dir, mut vault) = setup();
        let rev = put(&mut vault, "plan.md", "Body\n", "hybrid");
        let pdf = pdf_with_pages(&["Quarterly revenue grew", "Costs fell"]);
        let imported = vault
            .import_attachment(
                &note("plan.md"),
                &rev,
                (&pdf, Some("Q3.pdf")),
                None,
                &human(),
            )
            .unwrap();
        vault.flush_attachment_index();

        let slice = vault.read_lines(&imported.path, None, None).unwrap();
        assert!(slice.text.contains("[page 1]"), "{}", slice.text);
        assert!(slice.text.contains("Costs fell"), "{}", slice.text);
        assert_eq!(slice.frontmatter, None);
        assert_eq!(slice.rev_hash, RevHash::of(&pdf));
        let missing = note(".attachments/000000000000.pdf");
        assert_eq!(
            code(vault.read_lines(&missing, None, None)),
            ErrorCode::NotFound
        );
    }

    #[test]
    fn patch_section_replaces_and_appends_as_the_policy_allows() {
        let (_dir, mut vault) = setup();
        let body = "## Notes\n\nOld.\n\n## Decisions\n\n- One\n";
        let rev = put(&mut vault, "hybrid.md", body, "hybrid");
        let path = note("hybrid.md");
        let replace = SectionMode::Replace;
        let new_rev = vault
            .patch_section(&path, "Notes", "New.", replace, &rev, &agent())
            .unwrap();
        assert!(text(&vault, "hybrid.md").contains("## Notes\n\nNew.\n\n## Decisions"));
        assert_eq!(vault.read(&path).unwrap().1, new_rev);

        let rev = put(&mut vault, "append.md", body, "append_only");
        let path = note("append.md");
        let denied = vault.patch_section(&path, "Notes", "x", replace, &rev, &agent());
        assert_eq!(code(denied), ErrorCode::PolicyDenied);
        let append = SectionMode::Append;
        let denied = vault.patch_section(&path, "Notes", "x", append, &rev, &agent());
        assert_eq!(code(denied), ErrorCode::PolicyDenied);
        vault
            .patch_section(&path, "## Decisions", "- Two", append, &rev, &agent())
            .unwrap();
        assert!(text(&vault, "append.md").ends_with("- One\n- Two\n"));
    }

    #[test]
    fn patch_section_refuses_stale_missing_and_non_note_targets() {
        let (_dir, mut vault) = setup();
        let old = put(&mut vault, "plan.md", "## Notes\n\nOld.\n", "hybrid");
        put(&mut vault, "plan.md", "## Notes\n\nNewer.\n", "hybrid");
        let path = note("plan.md");
        let replace = SectionMode::Replace;
        let stale = vault.patch_section(&path, "Notes", "x", replace, &old, &agent());
        assert!(
            matches!(&stale, Err(VaultError::StaleRev { current, .. }) if *current == vault.read(&path).unwrap().1)
        );
        let rev = vault.read(&path).unwrap().1;
        let missing = vault.patch_section(&path, "Risks", "x", replace, &rev, &agent());
        assert_eq!(code(missing), ErrorCode::NotFound);
        let attachment = note(".attachments/000000000000.pdf");
        let refused = vault.patch_section(&attachment, "Notes", "x", replace, &rev, &agent());
        assert_eq!(code(refused), ErrorCode::PathInvalid);
        assert!(text(&vault, "plan.md").contains("Newer."));
    }

    #[test]
    fn a_denied_edit_is_reported_before_a_stale_one() {
        let (_dir, mut vault) = setup();
        let old = put(
            &mut vault,
            "locked.md",
            "## Notes\n\n- [ ] Pay 📅 2026-12-10\n",
            "human_locked",
        );
        put(
            &mut vault,
            "locked.md",
            "## Notes\n\n- [ ] Pay 📅 2026-12-11\n",
            "human_locked",
        );
        let path = note("locked.md");
        let patched =
            vault.patch_section(&path, "Notes", "x", SectionMode::Replace, &old, &agent());
        assert_eq!(code(patched), ErrorCode::PolicyDenied);
        let ticked = vault.set_task_done(&path, 7, &old, true, &agent());
        assert_eq!(code(ticked), ErrorCode::PolicyDenied);
        let moved = vault.move_event(&path, "2026-12-20", &old, &agent());
        assert_eq!(code(moved), ErrorCode::PolicyDenied);
    }

    fn session(project: &str, summary: &str) -> SessionLog {
        SessionLog {
            project: project.to_owned(),
            summary: summary.to_owned(),
            changes: vec!["Added tools".to_owned()],
            ..SessionLog::default()
        }
    }

    #[test]
    fn log_session_writes_the_handoff_and_the_project_bullet_together() {
        let (_dir, mut vault) = setup();
        put(
            &mut vault,
            "projects/cortexmd.md",
            "# CortexMD\n",
            "append_only",
        );
        let logged = vault
            .log_session(&session("cortexmd", "Built it."), AT, "laptop", &agent())
            .unwrap();
        assert_eq!(
            logged.handoff.as_str(),
            "handoffs/2026-12-07-0905-cortexmd-laptop.md"
        );
        let project = text(&vault, "projects/cortexmd.md");
        assert!(
            project.ends_with(
                "# CortexMD\n\n## Session Log\n\n- 2026-12-07 09:05 Built it. ([[handoffs/2026-12-07-0905-cortexmd-laptop]])\n"
            ),
            "{project}"
        );
        assert_eq!(RevHash::of(project.as_bytes()), logged.project_rev);
        let handoff = text(&vault, logged.handoff.as_str());
        assert!(handoff.contains("type: handoff\n"), "{handoff}");
        assert!(handoff.contains("project: cortexmd\n"), "{handoff}");
        assert!(
            handoff.contains("## Changes\n\n- Added tools\n"),
            "{handoff}"
        );
    }

    #[test]
    fn log_session_changes_nothing_when_refused() {
        let (_dir, mut vault) = setup();
        let log = session("cortexmd", "Built it.");
        assert_eq!(
            code(vault.log_session(&log, AT, "laptop", &agent())),
            ErrorCode::NotFound
        );
        put(
            &mut vault,
            "projects/cortexmd.md",
            "# CortexMD\n",
            "review_only",
        );
        assert_eq!(
            code(vault.log_session(&log, AT, "laptop", &agent())),
            ErrorCode::PolicyDenied
        );
        assert!(!exists(
            &vault,
            "handoffs/2026-12-07-0905-cortexmd-laptop.md"
        ));
        let bad_project = session("Cortex MD", "x");
        assert_eq!(
            code(vault.log_session(&bad_project, AT, "laptop", &agent())),
            ErrorCode::PathInvalid
        );
        assert_eq!(
            code(vault.log_session(&log, AT, "a/b", &agent())),
            ErrorCode::PathInvalid
        );
    }

    #[test]
    fn briefing_gathers_decisions_newest_sessions_and_linked_pages() {
        let (_dir, mut vault) = setup();
        let body = "Uses [[sync]].\n\n- [decision] Use Rust\n- [constraint] Offline first\n- [idea] Maybe\n";
        put(&mut vault, "projects/cortexmd.md", body, "hybrid");
        put(&mut vault, "projects/cortexmd-app.md", "App\n", "hybrid");
        put(&mut vault, "sync.md", "Sync design\n", "hybrid");
        put(
            &mut vault,
            "notes/ref.md",
            "About [[projects/cortexmd]]\n",
            "hybrid",
        );
        for (time, summary) in [("09:00", "First"), ("10:00", "Second"), ("11:00", "Third")] {
            let at = LocalTime { time, ..AT };
            vault
                .log_session(&session("cortexmd", summary), at, "laptop", &agent())
                .unwrap();
        }
        vault
            .log_session(
                &session("cortexmd-app", "Other project"),
                AT,
                "laptop",
                &agent(),
            )
            .unwrap();

        let briefing = vault.briefing("cortexmd", 2500, "").unwrap();
        assert!(
            briefing.starts_with("# projects/cortexmd.md\n"),
            "{briefing}"
        );
        assert!(briefing.contains("- [decision] Use Rust\n- [constraint] Offline first\n"));
        assert!(
            !briefing.contains("[idea] Maybe\n\n## Recent"),
            "{briefing}"
        );
        assert!(briefing.contains("### handoffs/2026-12-07-1100-cortexmd-laptop.md\n"));
        assert!(briefing.contains("### handoffs/2026-12-07-1000-cortexmd-laptop.md\n"));
        assert!(
            !briefing.contains("0900-cortexmd-laptop.md\n"),
            "{briefing}"
        );
        assert!(!briefing.contains("Other project"), "{briefing}");
        assert!(
            briefing.contains(
                "## Linked Pages\n- notes/ref.md (notes/ref.md)\n- sync.md (sync.md)\n\n"
            )
        );
        assert_eq!(
            code(vault.briefing("missing", 2500, "")),
            ErrorCode::NotFound
        );

        // An endpoint's prefix goes before every path named.
        let prefixed = vault.briefing("cortexmd", 2500, "@local/").unwrap();
        assert!(prefixed.contains("path: @local/projects/cortexmd.md · "));
        assert!(prefixed.contains("### @local/handoffs/2026-12-07-1100-cortexmd-laptop.md\n"));
        assert!(prefixed.contains("- sync.md (@local/sync.md)\n"));
    }

    #[test]
    fn briefing_and_outline_leave_out_templates() {
        let (_dir, mut vault) = setup();
        let body = "Uses [[templates/kickoff]] and [[sync]].\n";
        put(&mut vault, "projects/cortexmd.md", body, "hybrid");
        put(&mut vault, "sync.md", "Sync\n", "hybrid");
        put(&mut vault, "templates/kickoff.md", "Kickoff\n", "hybrid");
        let linking = "For [[projects/cortexmd]]\n";
        put(&mut vault, "templates/project.md", linking, "hybrid");

        let briefing = vault.briefing("cortexmd", 2500, "").unwrap();
        assert!(
            briefing.contains("## Linked Pages\n- sync.md (sync.md)\n\n"),
            "{briefing}"
        );
        let outline = vault.outline(&note("projects/cortexmd.md")).unwrap();
        assert!(outline.backlinks.is_empty(), "{:?}", outline.backlinks);
    }

    fn dates(date: &str, end: &str, time: Option<&str>) -> EventDates {
        EventDates {
            date: date.to_owned(),
            end: end.to_owned(),
            time: time.map(str::to_owned),
            end_time: None,
        }
    }

    #[test]
    fn create_event_writes_the_date_properties_or_refuses_them() {
        let (_dir, mut vault) = setup();
        let event = dates("2026-12-14", "2026-12-16", Some("09:30"));
        let (path, _) = vault
            .create_event("offsite", "Team offsite", &event, &agent())
            .unwrap();
        let written = text(&vault, path.as_str());
        assert!(
            written.contains("date: 2026-12-14\nend: 2026-12-16\ntime: '09:30'\n"),
            "{written}"
        );
        let (events, _) = vault.calendar("2026-12-15", "2026-12-15").unwrap();
        assert_eq!(events[0].path, "offsite.md");

        let bad = dates("2026-02-30", "2026-02-30", None);
        let refused = vault.create_event("bad", "Bad", &bad, &agent());
        assert_eq!(code(refused), ErrorCode::FrontmatterInvalid);
        assert!(!exists(&vault, "bad.md"));
    }

    #[test]
    fn move_event_shifts_end_with_date_and_keeps_times() {
        let (_dir, mut vault) = setup();
        let event = dates("2026-12-14", "2026-12-16", Some("09:30"));
        let (path, rev) = vault
            .create_event("offsite", "Offsite", &event, &agent())
            .unwrap();
        let rev = vault
            .move_event(&path, "2026-12-30", &rev, &agent())
            .unwrap();
        let moved = text(&vault, "offsite.md");
        assert!(
            moved.contains("date: 2026-12-30\nend: 2027-01-01\ntime: '09:30'\n"),
            "{moved}"
        );

        let one_day = dates("2026-12-14", "2026-12-14", None);
        let (single, single_rev) = vault
            .create_event("call", "Call", &one_day, &agent())
            .unwrap();
        vault
            .move_event(&single, "2026-12-01", &single_rev, &agent())
            .unwrap();
        assert!(!text(&vault, "call.md").contains("end:"));

        let stale = vault.move_event(&path, "2027-01-05", &single_rev, &agent());
        assert_eq!(code(stale), ErrorCode::StaleRev);
        let invalid = vault.move_event(&path, "2027-02-30", &rev, &agent());
        assert_eq!(code(invalid), ErrorCode::FrontmatterInvalid);
        let plain = put(&mut vault, "plain.md", "Text\n", "hybrid");
        let not_event = vault.move_event(&note("plain.md"), "2027-01-05", &plain, &agent());
        assert_eq!(code(not_event), ErrorCode::NotFound);
    }
}
