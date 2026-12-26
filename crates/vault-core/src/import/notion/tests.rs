mod pictures;
mod rows;
mod values;

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use serde_norway::{Mapping, Value};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::*;
use crate::attachments::text_extractor::TextExtractor;
use crate::notes::actor::ActorKind;
use crate::notes::envelope::Envelope;

const DATE: &str = "2026-12-08";
const IMPORT: &str = "notion-import-2026-12-08";
const HOME_ID: &str = "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d";
const CHILD_ID: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";
const TASKS_ID: &str = "aaaabbbbccccddddeeeeffff00001111";
const ROW_ID: &str = "22223333444455556666777788889999";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really an image";

struct Fixture {
    _dirs: (tempfile::TempDir, tempfile::TempDir),
    vault: Vault,
    zips: PathBuf,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let zips = tempfile::tempdir().unwrap();
    let cache = zips.path().join("index-cache");
    let vault = Vault::open_with(root.path(), TextExtractor::InProcess, &cache).unwrap();
    let path = zips.path().to_path_buf();
    Fixture {
        _dirs: (root, zips),
        vault,
        zips: path,
    }
}

fn human() -> Actor {
    Actor::new("me", ActorKind::Human)
}

// A zip of `entries`, each stored as given; a `None` body makes a zeroed file of that size,
// deflated, so a huge file stays small on disk.
fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

impl Fixture {
    fn zip(&self, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = self.zips.join(name);
        std::fs::write(&path, zip_bytes(entries)).unwrap();
        path
    }

    fn import(&mut self, zip: &Path) -> NotionImported {
        import_notion(&mut self.vault, zip, DATE, &human(), |_, _| {}).unwrap()
    }

    fn text(&self, path: &str) -> String {
        let (bytes, _) = self.vault.read(&VaultPath::parse(path).unwrap()).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    fn body(&self, path: &str) -> String {
        let text = self.text(path);
        Envelope::split(&text).body.to_owned()
    }

    fn properties(&self, path: &str) -> Mapping {
        Envelope::split(&self.text(path)).frontmatter_map().unwrap()
    }

    fn paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self
            .vault
            .notes()
            .unwrap()
            .into_iter()
            .map(|note| note.path)
            .collect();
        paths.sort();
        paths
    }
}

fn md(title: &str, id: &str) -> String {
    format!("{title} {id}.md")
}

fn value(text: &str) -> Value {
    Value::String(text.to_owned())
}

#[test]
fn pages_and_sub_pages_go_under_one_new_import_page() {
    let mut f = fixture();
    let home = md("Home", HOME_ID);
    let child = format!("Home {HOME_ID}/{}", md("Child", CHILD_ID));
    let zip = f.zip(
        "export.zip",
        &[
            (
                &home,
                format!(
                    "# Home\n\nWelcome. See [Child](Home%20{HOME_ID}/Child%20{CHILD_ID}.md).\n"
                )
                .as_bytes(),
            ),
            (
                &child,
                format!("# Child\n\nBack to [Home](../Home%20{HOME_ID}.md).\n").as_bytes(),
            ),
        ],
    );
    let imported = f.import(&zip);

    assert_eq!(imported.page.as_str(), format!("{IMPORT}.md"));
    assert_eq!(
        (imported.pages, imported.unresolved, imported.left_out),
        (2, 0, 0)
    );
    assert_eq!(
        f.paths(),
        [
            format!("{IMPORT}.md"),
            format!("{IMPORT}/home.md"),
            format!("{IMPORT}/home/child.md"),
        ]
    );
    let page = f.properties(&format!("{IMPORT}.md"));
    assert_eq!(page.get("title"), Some(&value("Notion import, 8 Dec 2026")));
    assert!(
        f.body(&format!("{IMPORT}.md"))
            .starts_with(&format!("[[{IMPORT}/home|Home]]\n\n## Report\n"))
    );

    let home = f.properties(&format!("{IMPORT}/home.md"));
    assert_eq!(home.get("title"), Some(&value("Home")));
    assert_eq!(home.get("type"), Some(&value("entity")));
    assert_eq!(home.get("author"), Some(&value("human")));
    assert_eq!(home.get("write_policy"), Some(&value("hybrid")));
    // The title is in frontmatter, so the export's `# Home` line is gone.
    assert_eq!(
        f.body(&format!("{IMPORT}/home.md")),
        format!("Welcome. See [[{IMPORT}/home/child|Child]].\n")
    );
    assert_eq!(
        f.body(&format!("{IMPORT}/home/child.md")),
        format!("Back to [[{IMPORT}/home|Home]].\n")
    );
}

#[test]
fn a_page_link_in_a_table_stays_in_its_cell() {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[
            (
                &md("Home", HOME_ID),
                format!(
                    "# Home\n\n| A | B |\n| --- | --- |\n| [Child](Child%20{CHILD_ID}.md) | 1 |\n"
                )
                .as_bytes(),
            ),
            (&md("Child", CHILD_ID), b"# Child\n"),
        ],
    );
    f.import(&zip);
    assert_eq!(
        f.body(&format!("{IMPORT}/home.md")),
        format!("| A | B |\n| --- | --- |\n| [[{IMPORT}/child\\|Child]] | 1 |\n")
    );
}

#[test]
fn links_resolve_by_the_last_page_id_never_by_title() {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[
            (
                &md("Home", HOME_ID),
                format!(
                    "# Home\n\n[Old name](Elsewhere/Renamed%20{CHILD_ID}.md)\n\n[Gone](Gone%20{ROW_ID}.md)\n\n[Child](Child.md)\n\n[Web](https://example.com/Child%20{CHILD_ID}.md)\n"
                )
                .as_bytes(),
            ),
            (&md("Child", CHILD_ID), b"# Child\n"),
        ],
    );
    let imported = f.import(&zip);

    let body = f.body(&format!("{IMPORT}/home.md"));
    assert!(
        body.contains(&format!("[[{IMPORT}/child|Old name]]")),
        "{body}"
    );
    // An id the export doesn't have, and a name with no id, stay as written and are listed.
    assert!(
        body.contains(&format!("[Gone](Gone%20{ROW_ID}.md)")),
        "{body}"
    );
    assert!(body.contains("[Child](Child.md)"), "{body}");
    assert!(body.contains(&format!("[Web](https://example.com/Child%20{CHILD_ID}.md)")));
    assert_eq!(imported.unresolved, 2);
    let report = f.body(&format!("{IMPORT}.md"));
    assert!(
        report.contains(&format!(
            "### Unresolved links\n\n- [[{IMPORT}/home|Home]]: `Gone {ROW_ID}.md`\n- [[{IMPORT}/home|Home]]: `Child.md`\n"
        )),
        "{report}"
    );
}

#[test]
fn a_database_becomes_a_page_whose_rows_are_typed_sub_pages() {
    let mut f = fixture();
    let csv = "Name,Due\nWrite spec,\"December 8, 2026\"\n";
    let all = "\u{feff}Name,Due,Done,Estimate,Notes,Status,Flag\n\
        Write spec,\"December 8, 2026\",Yes,3,\"Draft it, then \"\"ship\"\"\",In progress,Yes\n\
        Ship,\"Dec 10, 2026 3:00 PM → December 12, 2026\",No,2.5,,Done,Maybe\n\
        Plan,,No,-1,later,,\n";
    let row = "# Write spec\n\nDue: December 8, 2026\nDone: Yes\nEstimate: 3\nStatus: In progress\n\nThe body.\n";
    let zip = f.zip(
        "export.zip",
        &[
            (
                &md("Home", HOME_ID),
                format!("# Home\n\n[Tasks](Tasks%20{TASKS_ID}.csv)\n").as_bytes(),
            ),
            (&format!("Tasks {TASKS_ID}.csv"), csv.as_bytes()),
            (&format!("Tasks {TASKS_ID}_all.csv"), all.as_bytes()),
            (
                &format!("Tasks {TASKS_ID}/{}", md("Write spec", ROW_ID)),
                row.as_bytes(),
            ),
        ],
    );
    let imported = f.import(&zip);

    assert_eq!(imported.pages, 5);
    assert_eq!(
        f.body(&format!("{IMPORT}/home.md")),
        format!("[[{IMPORT}/tasks|Tasks]]\n")
    );
    let spec = f.properties(&format!("{IMPORT}/tasks/write-spec.md"));
    assert_eq!(spec.get("title"), Some(&value("Write spec")));
    assert_eq!(spec.get("due"), Some(&value("2026-12-08")));
    assert_eq!(spec.get("done"), Some(&Value::Bool(true)));
    assert_eq!(spec.get("estimate"), Some(&Value::from(3)));
    assert_eq!(spec.get("notes"), Some(&value("Draft it, then \"ship\"")));
    // `status` means something else in CortexMD, so Notion's is kept apart.
    assert_eq!(spec.get("notion-status"), Some(&value("In progress")));
    assert_eq!(spec.get("status"), None);
    // Yes and Maybe in one column: text.
    assert_eq!(spec.get("flag"), Some(&value("Yes")));
    // The repeated property lines are dropped.
    assert_eq!(
        f.body(&format!("{IMPORT}/tasks/write-spec.md")),
        "The body.\n"
    );

    // A row with no page of its own still becomes one; a range keeps its start.
    let ship = f.properties(&format!("{IMPORT}/tasks/ship.md"));
    assert_eq!(ship.get("due"), Some(&value("2026-12-10")));
    assert_eq!(ship.get("done"), Some(&Value::Bool(false)));
    assert_eq!(ship.get("estimate"), Some(&Value::from(2.5)));
    assert_eq!(ship.get("notes"), None);
    let plan = f.properties(&format!("{IMPORT}/tasks/plan.md"));
    assert_eq!(plan.get("due"), None);
    assert_eq!(plan.get("estimate"), Some(&Value::from(-1)));
}

#[test]
fn a_column_with_any_value_that_isnt_a_date_stays_text() {
    let mut f = fixture();
    // 2028 is a leap year, 2027 isn't.
    let all = "Name,Leap,Not leap\nA,\"February 29, 2028\",\"February 28, 2027\"\nB,2028-02-29,\"February 29, 2027\"\n";
    let zip = f.zip(
        "export.zip",
        &[(&format!("Days {TASKS_ID}_all.csv"), all.as_bytes())],
    );
    f.import(&zip);

    let b = f.properties(&format!("{IMPORT}/days/b.md"));
    assert_eq!(b.get("leap"), Some(&value("2028-02-29")));
    assert_eq!(b.get("not-leap"), Some(&value("February 29, 2027")));
    let a = f.properties(&format!("{IMPORT}/days/a.md"));
    assert_eq!(a.get("not-leap"), Some(&value("February 28, 2027")));
}

#[test]
fn siblings_with_one_title_get_numbered_slugs() {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[
            (&md("Notes", HOME_ID), b"# Notes\n\nFirst.\n"),
            (&md("Notes", CHILD_ID), b"# Notes\n\nSecond.\n"),
            (
                &format!("Notes {HOME_ID}/{}", md("Notes", ROW_ID)),
                b"Inner.\n",
            ),
        ],
    );
    f.import(&zip);

    assert_eq!(
        f.paths()[1..],
        [
            format!("{IMPORT}/notes-2.md"),
            format!("{IMPORT}/notes-2/notes.md"),
            format!("{IMPORT}/notes.md"),
        ]
    );
    // Planned in file name order, so the page whose id sorts first keeps the plain slug, and
    // a slug in another folder needs no number.
    assert_eq!(f.body(&format!("{IMPORT}/notes.md")), "Second.\n");
    assert_eq!(f.body(&format!("{IMPORT}/notes-2.md")), "First.\n");
    assert_eq!(f.body(&format!("{IMPORT}/notes-2/notes.md")), "Inner.\n");
}

#[test]
fn a_sub_page_folder_named_by_title_alone_nests_under_its_page() {
    let mut f = fixture();
    // A teamspace folder is a bare id with no page of its own; files sit in `attachments/`.
    let team = format!("Team/{TASKS_ID}");
    let zip = f.zip(
        "export.zip",
        &[
            (
                &format!("{team}/{}", md("Trip", HOME_ID)),
                b"# Trip\n\n![Untitled](../../attachments/0a1b-2c3d/Untitled.png)\n",
            ),
            (
                &format!("{team}/Trip/{}", md("Day 1", CHILD_ID)),
                b"# Day 1\n",
            ),
            ("attachments/0a1b-2c3d/Untitled.png", PNG),
        ],
    );
    let imported = f.import(&zip);

    assert_eq!((imported.pages, imported.left_out), (2, 0));
    assert_eq!(
        f.paths(),
        [
            format!("{IMPORT}.md"),
            format!("{IMPORT}/trip.md"),
            format!("{IMPORT}/trip/day-1.md"),
        ]
    );
    let id = &RevHash::of(PNG).as_str()[..12].to_owned();
    assert_eq!(
        f.body(&format!("{IMPORT}/trip.md")),
        format!("![[{id}.png|Untitled.png]]\n")
    );
}

#[test]
fn a_folder_with_a_shortened_id_nests_under_the_sibling_with_that_id() {
    let mut f = fixture();
    // Two pages share a title, so each folder names its page by the id's first and last 4.
    let other = "e0952fb524db494a97dbf932a762b863";
    let zip = f.zip(
        "export.zip",
        &[
            (&md("Standup", HOME_ID), b"# Standup\n\nFirst.\n"),
            (&md("Standup", other), b"# Standup\n\nSecond.\n"),
            (
                &format!("Standup 1a2b-5c6d/{}", md("Note", CHILD_ID)),
                b"# Note\n",
            ),
            (
                &format!("Standup E095-B863/{}", md("Other", ROW_ID)),
                b"# Other\n",
            ),
        ],
    );
    f.import(&zip);

    assert_eq!(
        f.paths()[1..],
        [
            format!("{IMPORT}/standup-2.md"),
            format!("{IMPORT}/standup-2/other.md"),
            format!("{IMPORT}/standup.md"),
            format!("{IMPORT}/standup/note.md"),
        ]
    );
    assert_eq!(f.body(&format!("{IMPORT}/standup.md")), "First.\n");
    assert_eq!(f.body(&format!("{IMPORT}/standup-2.md")), "Second.\n");
}

#[test]
fn database_rows_in_a_folder_named_by_title_or_untitled_join_their_database() {
    let mut f = fixture();
    let untitled_row = "33334444555566667777888899990000";
    let zip = f.zip(
        "export.zip",
        &[
            (&md("Meeting", HOME_ID), b"# Meeting\n"),
            (
                &format!("Meeting/Matters Arising {TASKS_ID}_all.csv"),
                b"Name\nFix login\n",
            ),
            (
                &format!("Meeting/Matters Arising/{}", md("Fix login", ROW_ID)),
                b"# Fix login\n\nDetails.\n",
            ),
            (
                &format!("Meeting/Untitled Database {CHILD_ID}_all.csv"),
                b"Name\nAdd chart\n",
            ),
            (
                &format!("Meeting/Untitled/{}", md("Add chart", untitled_row)),
                b"# Add chart\n\nChart.\n",
            ),
        ],
    );
    let imported = f.import(&zip);

    assert_eq!(imported.pages, 5);
    assert_eq!(
        f.paths()[1..],
        [
            format!("{IMPORT}/meeting.md"),
            format!("{IMPORT}/meeting/matters-arising.md"),
            format!("{IMPORT}/meeting/matters-arising/fix-login.md"),
            format!("{IMPORT}/meeting/untitled-database.md"),
            format!("{IMPORT}/meeting/untitled-database/add-chart.md"),
        ]
    );
    // Each row's page is matched to its CSV row, not written a second time.
    assert_eq!(
        f.body(&format!("{IMPORT}/meeting/matters-arising/fix-login.md")),
        "Details.\n"
    );
    assert_eq!(
        f.body(&format!("{IMPORT}/meeting/untitled-database/add-chart.md")),
        "Chart.\n"
    );
}

#[test]
fn a_title_cut_short_in_its_file_name_is_read_from_the_page_heading() {
    let mut f = fixture();
    let all = "Name,Owner\nFix the login page so it remembers the last user,Bea\n";
    let zip = f.zip(
        "export.zip",
        &[
            (
                &md("Standup 14 00 → 15 00", HOME_ID),
                b"# Standup 14:00 \xe2\x86\x92 15:00\n\nNotes.\n",
            ),
            (&format!("Bugs {TASKS_ID}_all.csv"), all.as_bytes()),
            (
                &format!("Bugs/{}", md("Fix the login page so it remembers", ROW_ID)),
                b"# Fix the login page so it remembers the last user\n\nOwner: Bea\n\nSteps.\n",
            ),
        ],
    );
    let imported = f.import(&zip);

    // The row's page matches its CSV row, so no second copy is made.
    assert_eq!(imported.pages, 3);
    let standup = format!("{IMPORT}/standup-14-00-15-00.md");
    assert_eq!(
        f.properties(&standup).get("title"),
        Some(&value("Standup 14:00 → 15:00"))
    );
    assert_eq!(f.body(&standup), "Notes.\n");
    let row = format!("{IMPORT}/bugs/fix-the-login-page-so-it-remembers-the-last-user.md");
    let properties = f.properties(&row);
    assert_eq!(
        properties.get("title"),
        Some(&value("Fix the login page so it remembers the last user"))
    );
    assert_eq!(properties.get("owner"), Some(&value("Bea")));
    assert_eq!(f.body(&row), "Steps.\n");
}

#[test]
fn pages_nested_past_the_path_limit_are_shortened_then_left_out() {
    let mut f = fixture();
    let title = |level: usize| format!("{level} {}", "word ".repeat(20).trim_end());
    let ids = [HOME_ID, CHILD_ID, TASKS_ID, ROW_ID];
    let mut folder = String::new();
    let mut entries = Vec::new();
    for (level, id) in ids.iter().enumerate() {
        let name = format!("{} {id}", title(level));
        entries.push((
            format!("{folder}{name}.md"),
            format!("# {}\n", title(level)),
        ));
        folder.push_str(&format!("{name}/"));
    }
    let borrowed: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    let zip = f.zip("export.zip", &borrowed);
    let imported = f.import(&zip);

    let paths = f.paths();
    assert_eq!(paths.len(), 4, "{paths:?}");
    let deepest = paths.iter().max_by_key(|path| path.len()).unwrap();
    assert!(deepest.chars().count() <= 240, "{deepest}");
    assert_eq!(imported.left_out, 1);
    let report = f.body(&format!("{IMPORT}.md"));
    assert!(
        report.contains(&format!("the page “{}”, nested too deeply", title(3))),
        "{report}"
    );
}

#[test]
fn files_are_stored_and_embedded_unless_too_large_or_missing() {
    let mut f = fixture();
    let folder = format!("Home {HOME_ID}");
    let big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
    let page = format!(
        "# Home\n\n![photo.png](Home%20{HOME_ID}/photo.png)\n\nSee [big.mov](Home%20{HOME_ID}/big.mov) and ![missing.png](Home%20{HOME_ID}/missing.png) here.\n\nAgain ![photo.png](Home%20{HOME_ID}/photo.png)\n"
    );
    let zip = f.zip(
        "export.zip",
        &[
            (&md("Home", HOME_ID), page.as_bytes()),
            (&format!("{folder}/photo.png"), PNG),
            (&format!("{folder}/big.mov"), big.as_slice()),
        ],
    );
    let imported = f.import(&zip);

    let hash = RevHash::of(PNG);
    let id = &hash.as_str()[..12];
    let stored = format!(".attachments/{id}.png");
    assert_eq!(
        f.vault.read(&VaultPath::parse(&stored).unwrap()).unwrap().0,
        PNG
    );
    assert_eq!(
        f.body(&format!("{IMPORT}/home.md")),
        format!(
            "![[{id}.png|photo.png]]\n\nSee [big.mov](Home%20{HOME_ID}/big.mov) and [missing.png](Home%20{HOME_ID}/missing.png) here.\n\nAgain\n\n![[{id}.png|photo.png]]\n"
        )
    );
    assert_eq!(imported.left_out, 2);
    let report = f.body(&format!("{IMPORT}.md"));
    assert!(
        report.contains(&format!(
            "### Left out\n\n- [[{IMPORT}/home|Home]]: big.mov, over the 100 MB limit\n- [[{IMPORT}/home|Home]]: missing.png, missing from the zip\n"
        )),
        "{report}"
    );
}

#[test]
fn callouts_and_toggles_become_the_editors_blocks() {
    let mut f = fixture();
    let page = "# 🎯 Goals\n\n<aside>\n💡 Ship it soon.\n\nWith care.\n\n</aside>\n\n<aside>\n<img src=\"icon.png\" alt=\"x\" width=\"40px\" />\n\nCustom icon.\n</aside>\n\n<details>\n<summary>More</summary>\n    Hidden text.\n</details>\n\n<details><summary>Empty</summary></details>\n\n<figure>a</figure>\n\n```html\n<aside>\n<video>\n```\n";
    let zip = f.zip("export.zip", &[(&md("Goals", HOME_ID), page.as_bytes())]);
    let imported = f.import(&zip);

    let path = format!("{IMPORT}/goals.md");
    assert_eq!(f.properties(&path).get("icon"), Some(&value("🎯")));
    assert_eq!(
        f.body(&path),
        "> [!INFO]\n> Ship it soon.\n>\n> With care.\n\n> [!INFO]\n> Custom icon.\n\n<details>\n<summary>More</summary>\n\nHidden text.\n\n</details>\n\n<details>\n<summary>Empty</summary>\n\n</details>\n\n<figure>a</figure>\n\n```html\n<aside>\n<video>\n```\n"
    );
    // Only the figure is unsupported: the code block is left alone.
    assert_eq!(imported.unsupported, 1);
    let report = f.body(&format!("{IMPORT}.md"));
    assert!(
        report.contains(&format!(
            "### Unsupported blocks\n\n- [[{IMPORT}/goals|Goals]]: `<figure>`\n"
        )),
        "{report}"
    );
}

#[test]
fn a_zip_of_zips_reads_as_one_export() {
    let mut f = fixture();
    let part1 = zip_bytes(&[(
        &md("Home", HOME_ID),
        format!("# Home\n\n[Child](Home%20{HOME_ID}/Child%20{CHILD_ID}.md)\n").as_bytes(),
    )]);
    let part2 = zip_bytes(&[(
        &format!("Home {HOME_ID}/{}", md("Child", CHILD_ID)),
        b"# Child\n",
    )]);
    let zip = f.zip(
        "export.zip",
        &[("Export-Part-1.zip", &part1), ("Export-Part-2.zip", &part2)],
    );
    let imported = f.import(&zip);

    assert_eq!((imported.pages, imported.unresolved), (2, 0));
    assert_eq!(
        f.body(&format!("{IMPORT}/home.md")),
        format!("[[{IMPORT}/home/child|Child]]\n")
    );
}

#[test]
fn an_entry_outside_the_export_refuses_the_whole_zip() {
    for name in [
        "../evil.md",
        "/etc/evil.md",
        "a/../../evil.md",
        "C:/evil.md",
    ] {
        let mut f = fixture();
        let zip = f.zip(
            "export.zip",
            &[(&md("Home", HOME_ID), b"# Home\n"), (name, b"# Evil\n")],
        );
        let refused = import_notion(&mut f.vault, &zip, DATE, &human(), |_, _| {});
        assert!(
            matches!(refused, Err(VaultError::ImportRefused(ref message)) if message.contains("outside its own folder")),
            "{name}: {refused:?}"
        );
        assert!(f.paths().is_empty(), "{name}");
    }
}

#[test]
fn a_file_that_isnt_an_export_is_refused_plainly() {
    let mut f = fixture();
    let text = f.zips.join("notes.txt");
    std::fs::write(&text, "not a zip").unwrap();
    let refused = import_notion(&mut f.vault, &text, DATE, &human(), |_, _| {});
    assert!(matches!(refused, Err(VaultError::ImportRefused(ref m)) if m.contains("isn’t a zip")));
    let empty = f.zip("empty.zip", &[("readme.txt", b"hi")]);
    let refused = import_notion(&mut f.vault, &empty, DATE, &human(), |_, _| {});
    assert!(
        matches!(refused, Err(VaultError::ImportRefused(ref m)) if m.contains("no Notion pages"))
    );
    assert!(f.paths().is_empty());
}

// Runs writes on the vault until `writes` pages are written, then fails as a crash would.
struct Crashing<'a> {
    vault: &'a mut Vault,
    runs: usize,
    crash_at: usize,
}

impl ImportTarget for Crashing<'_> {
    type Error = VaultError;

    fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.runs += 1;
        if self.runs == self.crash_at {
            return Err(VaultError::NotFound("the app quit".to_owned()));
        }
        work(self.vault)
    }
}

#[test]
fn importing_the_same_zip_again_writes_only_the_missing_pages() {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[
            (&md("Alpha", HOME_ID), b"# Alpha\n\nA.\n"),
            (&md("Beta", CHILD_ID), b"# Beta\n\nB.\n"),
            (&md("Gamma", ROW_ID), b"# Gamma\n\nC.\n"),
        ],
    );
    // Runs: the import page, the free-path check, then one per page; crash before the third.
    let mut crashing = Crashing {
        vault: &mut f.vault,
        runs: 0,
        crash_at: 5,
    };
    assert!(import_notion(&mut crashing, &zip, DATE, &human(), |_, _| {}).is_err());
    assert_eq!(
        f.paths(),
        [
            format!("{IMPORT}.md"),
            format!("{IMPORT}/alpha.md"),
            format!("{IMPORT}/beta.md"),
        ]
    );
    assert_eq!(
        f.body(&format!("{IMPORT}.md")),
        format!("{}\n", report::UNFINISHED)
    );
    // An edit made meanwhile stays.
    let alpha = VaultPath::parse(&format!("{IMPORT}/alpha.md")).unwrap();
    let (bytes, rev) = f.vault.read(&alpha).unwrap();
    let edited = [bytes, b"Mine.\n".to_vec()].concat();
    f.vault.save(&alpha, &edited, Some(&rev), &human()).unwrap();

    let mut heard = Vec::new();
    let imported = import_notion(&mut f.vault, &zip, DATE, &human(), |done, total| {
        heard.push((done, total))
    })
    .unwrap();
    assert_eq!(imported.page.as_str(), format!("{IMPORT}.md"));
    assert_eq!(heard, [(0, 3), (1, 3), (2, 3), (3, 3)]);
    assert_eq!(
        f.paths(),
        [
            format!("{IMPORT}.md"),
            format!("{IMPORT}/alpha.md"),
            format!("{IMPORT}/beta.md"),
            format!("{IMPORT}/gamma.md"),
        ]
    );
    assert_eq!(f.vault.read(&alpha).unwrap().0, edited);
    assert!(f.body(&format!("{IMPORT}.md")).contains("## Report"));
    // A third time changes nothing and still makes no second copy.
    f.import(&zip);
    assert_eq!(f.paths().len(), 4);
}

#[test]
fn existing_notes_are_never_touched() {
    let mut f = fixture();
    let taken = VaultPath::parse(&format!("{IMPORT}.md")).unwrap();
    let mine = VaultPath::parse("home.md").unwrap();
    f.vault
        .save(&taken, b"My own page.\n", None, &human())
        .unwrap();
    f.vault.save(&mine, b"Mine.\n", None, &human()).unwrap();
    let zip = f.zip("export.zip", &[(&md("Home", HOME_ID), b"# Home\n")]);
    let imported = f.import(&zip);

    assert_eq!(imported.page.as_str(), format!("{IMPORT}-2.md"));
    assert_eq!(f.text(&format!("{IMPORT}.md")), "My own page.\n");
    assert_eq!(f.text("home.md"), "Mine.\n");
    assert!(f.paths().contains(&format!("{IMPORT}-2/home.md")));
}
