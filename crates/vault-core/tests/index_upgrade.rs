// Opening a vault whose index an older build made.
use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, Instant, UNIX_EPOCH};

use vault_core::{Actor, ActorKind, TextExtractor, Vault, VaultPath};

// Built by the version 12 code from the two notes below, with their times and sizes.
const INDEX_V12: &[u8] = include_bytes!("fixtures/index-v12.db");
const NOTES: [(&str, &str); 2] = [("a.md", "It\\`s [[b]] isn\\`t\n"), ("b.md", "Text\n")];
const NOTES_CHANGED: Duration = Duration::from_secs(1_700_000_000);

fn note(path: &str) -> VaultPath {
    VaultPath::parse(path).unwrap()
}

fn open(root: &Path) -> Vault {
    let cache = root.with_extension("cache");
    Vault::open_with(root, TextExtractor::Disabled, &cache).unwrap()
}

#[test]
fn a_version_12_index_is_rebuilt_and_loses_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    let actor = Actor::new("me", ActorKind::Human);
    let mut vault = open(&root);
    let gone = note("gone.md");
    let rev = vault.save(&gone, b"Gone\n", None, &actor).unwrap();
    vault.bin_page(&gone, &rev, &actor).unwrap();
    drop(vault);
    for (name, text) in NOTES {
        fs::write(root.join(name), text).unwrap();
        let file = File::options().write(true).open(root.join(name)).unwrap();
        file.set_modified(UNIX_EPOCH + NOTES_CHANGED).unwrap();
    }
    fs::write(root.join(".cortex/index.db"), INDEX_V12).unwrap();

    let mut vault = open(&root);
    assert_eq!(vault.backlinks(&note("b.md")).unwrap(), ["a.md"]);
    let (_, rev) = vault.read(&note("b.md")).unwrap();
    vault
        .move_note(&note("b.md"), &note("c.md"), &rev, &actor)
        .unwrap();
    let (text, _) = vault.read(&note("a.md")).unwrap();
    assert_eq!(text, "It\\`s [[c]] isn\\`t\n".as_bytes());
    // Kept in the state database: the Bin and history.
    let batch = vault.bin_entries().unwrap()[0].batch;
    assert_eq!(vault.restore_binned(batch, &actor).unwrap(), gone);
    assert_eq!(vault.read(&gone).unwrap().0, b"Gone\n");
}

#[test]
fn a_version_13_index_counts_agent_threads_once_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    let text = "Body x\n\n<!-- cortex-review:start -->\n## Agent Review\n\n\
                ### [c1] \u{201c}x\u{201d} (`mode: comment_only` \u{b7} `status: open`)\n\
                > **Agent:** Why?\n\
                <!-- cortex-review:end -->\n";
    let actor = Actor::new("me", ActorKind::Human);
    let mut vault = open(&root);
    vault
        .save(&note("a.md"), text.as_bytes(), None, &actor)
        .unwrap();
    drop(vault);
    // Version 13 had no such column.
    let index = rusqlite::Connection::open(root.join(".cortex/index.db")).unwrap();
    index
        .execute_batch("ALTER TABLE notes DROP COLUMN agent_threads; PRAGMA user_version = 13;")
        .unwrap();
    drop(index);

    let vault = open(&root);
    assert_eq!(vault.notes().unwrap()[0].agent_threads, 1);
    assert_eq!(vault.read(&note("a.md")).unwrap().0, text.as_bytes());
}

#[test]
fn a_page_with_frontmatter_too_much_to_read_is_indexed_quickly() {
    let time_for = |lines: usize| {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        fs::create_dir(&root).unwrap();
        let text = format!(
            "---\n{}---\n# Deep\n\nTo [[b]].\n",
            "x: [[[\n".repeat(lines)
        );
        fs::write(root.join("a.md"), &text).unwrap();
        fs::write(root.join("b.md"), "Text\n").unwrap();
        let started = Instant::now();
        let vault = open(&root);
        let took = started.elapsed();
        assert_eq!(vault.backlinks(&note("b.md")).unwrap(), ["a.md"]);
        assert_eq!(vault.read(&note("a.md")).unwrap().0, text.as_bytes());
        took
    };
    // Four times the lines take at most about 4 times as long; reading them all would take 16.
    // A busy machine slows both sizes; the quickest of a few rounds count.
    let mut quickest = [Duration::MAX; 2];
    let quick = (0..5).any(|_| {
        for _ in 0..2 {
            quickest[0] = quickest[0].min(time_for(3_750));
        }
        quickest[1] = quickest[1].min(time_for(15_000));
        quickest[1] < quickest[0] * 8
    });
    assert!(quick, "a quarter and the whole took {quickest:?}");
}
