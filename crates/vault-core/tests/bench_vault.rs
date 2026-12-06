// The benchmark's vault generator (examples/bench): deterministic, nested, and linked.
#[path = "../examples/bench/generate.rs"]
mod generate;

use std::fs;
use std::path::Path;

use generate::{CJK_PHRASES, generate};
use vault_core::{TextExtractor, Vault, VaultPath};

const NOTES: usize = 300;
const SEED: u64 = 7;

// Every file under `dir`, as (relative path, bytes), sorted.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                found.push((relative, fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn same_seed_writes_the_same_vault() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    generate(first.path(), NOTES, SEED).unwrap();
    generate(second.path(), NOTES, SEED).unwrap();
    assert_eq!(files(first.path()), files(second.path()));
}

#[test]
fn another_seed_writes_another_vault() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    generate(first.path(), NOTES, SEED).unwrap();
    generate(second.path(), NOTES, SEED + 1).unwrap();
    assert_ne!(files(first.path()), files(second.path()));
}

#[test]
fn pages_nest_up_to_the_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let generated = generate(dir.path(), NOTES, SEED).unwrap();
    let depths: Vec<usize> = generated
        .paths
        .iter()
        .map(|path| path.split('/').count())
        .collect();
    assert_eq!(files(dir.path()).len(), NOTES);
    assert!(depths.contains(&1));
    assert!(depths.iter().any(|&depth| depth > 2));
    assert!(depths.iter().all(|&depth| depth <= 5));
}

#[test]
fn every_note_indexes_and_links_resolve() {
    let dir = tempfile::tempdir().unwrap();
    let generated = generate(dir.path(), NOTES, SEED).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let vault = Vault::open_with(dir.path(), TextExtractor::Disabled, cache.path()).unwrap();
    assert_eq!(vault.notes().unwrap().len(), NOTES);
    for (path, inbound) in generated.paths.iter().zip(&generated.inbound) {
        let path = VaultPath::parse(path).unwrap();
        assert_eq!(vault.backlinks(&path).unwrap().len(), *inbound, "{path:?}");
    }
    assert!(generated.inbound.iter().any(|&inbound| inbound > 1));
}

#[test]
fn cjk_text_is_searchable() {
    let dir = tempfile::tempdir().unwrap();
    generate(dir.path(), NOTES, SEED).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let vault = Vault::open_with(dir.path(), TextExtractor::Disabled, cache.path()).unwrap();
    let found = CJK_PHRASES
        .iter()
        .filter(|phrase| !vault.search(phrase, 1).unwrap().is_empty())
        .count();
    assert_eq!(found, CJK_PHRASES.len());
}
