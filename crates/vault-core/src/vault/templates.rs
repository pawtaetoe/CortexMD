// New pages from `templates/` notes and the Today note (docs/01 §1, docs/03 §4 item 7).

use std::path::Path;
use std::{fs, io};

use serde_norway::Mapping;

use super::{LocalTime, NoteDraft, Vault, note_markdown, taken, titled_paths};
use crate::error::{Result, VaultError};
use crate::notes::actor::Actor;
use crate::notes::path::{VaultPath, fold};
use crate::notes::policy::is_template;
use crate::notes::template::Placeholders;
use crate::store::hash::RevHash;
use crate::store::writer::{Change, read_file};

// Today's note, when present, starts from this template, matched in any case.
const DAILY_DIR: &str = "templates";
const DAILY_FILE: &str = "daily.md";

impl Vault {
    // The text of the template at `template`, a note under `templates/`.
    pub fn template_text(&self, template: &VaultPath) -> Result<String> {
        if !template.is_note() || !is_template(template) {
            return Err(VaultError::PathInvalid {
                path: template.as_str().to_owned(),
                reason: "only notes under templates/ are templates",
            });
        }
        Ok(self.read_text(template)?.0)
    }

    // A new page titled `title` in `folder` ('' for the top level) from a template's `text`
    // (`template_text`, from either side's vault), its placeholders filled for `title` and
    // `at`; named from the title, with `-2`, `-3`, … if taken.
    pub fn create_from_template(
        &mut self,
        text: &str,
        folder: &str,
        title: &str,
        at: LocalTime,
        actor: &Actor,
    ) -> Result<(VaultPath, RevHash)> {
        let page = Placeholders {
            title,
            date: at.date,
            time: at.time,
        }
        .instantiate(text);
        for path in titled_paths(folder, title) {
            let path = path?;
            match self.save(&path, page.as_bytes(), None, actor) {
                Err(VaultError::AlreadyExists(_)) => continue,
                result => return result.map(|rev| (path, rev)),
            }
        }
        Err(taken(folder, title))
    }

    // Today's inbox note, `inbox/YYYY-MM-DD.md`, made now if it isn't there yet, from
    // `templates/daily.md` when present. Captures go to the same note (`capture`), so
    // whichever comes first makes it and the other finds it.
    pub fn open_today(&mut self, at: LocalTime, actor: &Actor) -> Result<VaultPath> {
        let path = day_note_path(at)?;
        match read_file(&self.root, &path) {
            Ok(_) => return Ok(path),
            Err(VaultError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
        let change = Change::Write {
            path: path.clone(),
            bytes: self.new_day_note(at, actor)?.into_bytes(),
            expected: None,
            op: None,
        };
        match self.commit(vec![change], actor) {
            // A capture made it meanwhile.
            Ok(_) | Err(VaultError::AlreadyExists(_)) => Ok(path),
            Err(error) => Err(error),
        }
    }

    // The text a new day note starts with: the daily template filled for `at`, else a
    // bare page titled with the date.
    pub(super) fn new_day_note(&self, at: LocalTime, actor: &Actor) -> Result<String> {
        match read_daily_template(&self.root) {
            Ok((bytes, _)) => Ok(Placeholders {
                title: at.date,
                date: at.date,
                time: at.time,
            }
            .instantiate(&String::from_utf8_lossy(&bytes))),
            Err(VaultError::NotFound(_)) => {
                let draft = NoteDraft {
                    title: at.date.to_owned(),
                    note_type: Some("inbox".to_owned()),
                    body: String::new(),
                    tags: Vec::new(),
                    properties: Mapping::new(),
                };
                note_markdown(&draft, actor)
            }
            Err(error) => Err(error),
        }
    }
}

// The daily template's bytes: `templates/daily.md` if there exactly, else the same path in
// another case (`Templates/Daily.md`), the first in sort order if several.
fn read_daily_template(root: &Path) -> Result<(Vec<u8>, RevHash)> {
    let exact = VaultPath::parse(&format!("{DAILY_DIR}/{DAILY_FILE}"))?;
    match read_file(root, &exact) {
        Err(VaultError::NotFound(_)) => {}
        found => return found,
    }
    let mut candidates = Vec::new();
    for dir in names_folding_to(root, DAILY_DIR)? {
        for file in names_folding_to(&root.join(&dir), DAILY_FILE)? {
            // Skips names that aren't notes, such as `daily.MD`.
            if let Ok(path) = VaultPath::parse(&format!("{dir}/{file}")) {
                candidates.push(path);
            }
        }
    }
    let Some(path) = candidates
        .into_iter()
        .min_by(|a, b| a.as_str().cmp(b.as_str()))
    else {
        return Err(VaultError::NotFound(exact.as_str().to_owned()));
    };
    read_file(root, &path)
}

// The entries of `dir` whose name folds to `wanted`; none if `dir` isn't there.
fn names_folding_to(dir: &Path, wanted: &str) -> Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error.into()),
    };
    let mut names = Vec::new();
    for entry in entries {
        if let Some(name) = entry?.file_name().to_str()
            && fold(name) == wanted
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

// `inbox/YYYY-MM-DD.md` for `at`'s day.
pub(super) fn day_note_path(at: LocalTime) -> Result<VaultPath> {
    VaultPath::parse(&format!("inbox/{}.md", at.date))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::actor::ActorKind;
    use crate::notes::envelope::Envelope;

    const AT: LocalTime = LocalTime {
        date: "2026-12-08",
        time: "09:05",
    };

    fn me() -> Actor {
        Actor::new("local", ActorKind::Human)
    }

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir(&root).unwrap();
        let vault = Vault::open(&root, &dir.path().join("cache")).unwrap();
        (dir, vault)
    }

    fn put(vault: &mut Vault, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        vault.save(&path, text.as_bytes(), None, &me()).unwrap();
    }

    fn text(vault: &Vault, path: &VaultPath) -> String {
        String::from_utf8(vault.read(path).unwrap().0).unwrap()
    }

    const DAILY: &str =
        "---\ntitle: \"Day {{date}}\"\ntype: daily\n---\n## Plan\n\nStarted {{time}}\n";

    #[test]
    fn new_from_template_fills_placeholders_and_numbers_taken_names() {
        let (_dir, mut vault) = vault();
        put(
            &mut vault,
            "templates/meeting.md",
            "---\ntitle: \"{{title}}\"\nid: 7c1e9a2b4f30\n---\n# {{title}} on {{date}}\n",
        );
        let template = vault
            .template_text(&VaultPath::parse("templates/meeting.md").unwrap())
            .unwrap();
        let (path, _) = vault
            .create_from_template(&template, "", "Sync: Q3", AT, &me())
            .unwrap();
        assert_eq!(path.as_str(), "sync-q3.md");
        let page = text(&vault, &path);
        assert_eq!(
            page,
            "---\ntitle: 'Sync: Q3'\n---\n# Sync: Q3 on 2026-12-08\n"
        );
        let (again, _) = vault
            .create_from_template(&template, "projects", "Sync: Q3", AT, &me())
            .unwrap();
        assert_eq!(again.as_str(), "projects/sync-q3.md");
        let (third, _) = vault
            .create_from_template(&template, "", "Sync: Q3", AT, &me())
            .unwrap();
        assert_eq!(third.as_str(), "sync-q3-2.md");
    }

    #[test]
    fn only_notes_under_templates_are_templates() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "plan.md", "Plan\n");
        put(&mut vault, "Templates/Daily.md", "Day\n");
        let refused = vault.template_text(&VaultPath::parse("plan.md").unwrap());
        assert!(matches!(refused, Err(VaultError::PathInvalid { .. })));
        let any_case = VaultPath::parse("Templates/Daily.md").unwrap();
        assert_eq!(vault.template_text(&any_case).unwrap(), "Day\n");
    }

    #[test]
    fn today_without_a_template_is_a_bare_inbox_page() {
        let (_dir, mut vault) = vault();
        let path = vault.open_today(AT, &me()).unwrap();
        assert_eq!(path.as_str(), "inbox/2026-12-08.md");
        let page = text(&vault, &path);
        let map = Envelope::split(&page).frontmatter_map().unwrap();
        assert_eq!(map["title"], serde_norway::Value::from("2026-12-08"));
        assert_eq!(map["type"], serde_norway::Value::from("inbox"));
    }

    #[test]
    fn today_first_then_capture_share_the_templated_note() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "templates/daily.md", DAILY);
        let path = vault.open_today(AT, &me()).unwrap();
        let made = text(&vault, &path);
        assert_eq!(
            made,
            "---\ntitle: Day 2026-12-08\ntype: daily\n---\n## Plan\n\nStarted 09:05\n"
        );
        // Opening again changes nothing.
        assert_eq!(vault.open_today(AT, &me()).unwrap(), path);
        assert_eq!(text(&vault, &path), made);

        let later = LocalTime {
            time: "10:30",
            ..AT
        };
        assert_eq!(vault.capture("Idea", None, later, &me()).unwrap(), path);
        assert_eq!(text(&vault, &path), format!("{made}- 10:30 Idea\n"));
    }

    #[test]
    fn capture_first_then_today_find_the_same_templated_note() {
        let (_dir, mut vault) = vault();
        put(&mut vault, "templates/daily.md", DAILY);
        let path = vault.capture("Idea", None, AT, &me()).unwrap();
        let captured = text(&vault, &path);
        assert!(
            captured.starts_with("---\ntitle: Day 2026-12-08\n"),
            "{captured}"
        );
        assert!(
            captured.ends_with("Started 09:05\n- 09:05 Idea\n"),
            "{captured}"
        );
        assert_eq!(vault.open_today(AT, &me()).unwrap(), path);
        assert_eq!(text(&vault, &path), captured);
    }

    #[test]
    fn todays_note_uses_a_daily_template_in_any_case() {
        let (_dir, mut capitalised) = vault();
        put(&mut capitalised, "Templates/daily.md", "Marker {{date}}\n");
        let path = capitalised.open_today(AT, &me()).unwrap();
        let made = text(&capitalised, &path);
        assert!(made.ends_with("\nMarker 2026-12-08\n"), "{made}");

        let (_dir, mut shouted) = vault();
        put(&mut shouted, "TEMPLATES/Daily.md", "Shouted {{date}}\n");
        let path = shouted.capture("Idea", None, AT, &me()).unwrap();
        let captured = text(&shouted, &path);
        assert!(
            captured.ends_with("\nShouted 2026-12-08\n- 09:05 Idea\n"),
            "{captured}"
        );
    }

    #[test]
    fn capture_without_a_template_writes_as_before() {
        let (_dir, mut vault) = vault();
        let path = vault.capture("Idea", None, AT, &me()).unwrap();
        let captured = text(&vault, &path);
        assert!(captured.ends_with("---\n- 09:05 Idea\n"), "{captured}");
        assert!(captured.contains("type: inbox\n"));
    }
}
