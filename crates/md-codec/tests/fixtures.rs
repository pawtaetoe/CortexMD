// The JS codec's golden fixtures, read in place, round-trip byte for byte.

use std::fs;
use std::path::Path;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src/editor/__tests__/fixtures"
);

#[test]
fn every_fixture_round_trips_byte_for_byte() {
    let mut names: Vec<String> = fs::read_dir(FIXTURES)
        .expect("fixtures directory")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no fixtures found in {FIXTURES}");

    let failures: Vec<String> = names
        .iter()
        .filter_map(|name| {
            let markdown = fs::read_to_string(Path::new(FIXTURES).join(name)).expect("fixture");
            let output = md_codec::serialize(&md_codec::parse(&markdown));
            (output != markdown)
                .then(|| format!("{name}:\n--- expected\n{markdown}\n--- got\n{output}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} fixtures differ:\n{}",
        failures.len(),
        names.len(),
        failures.join("\n")
    );
}

#[test]
fn document_json_survives_a_json_round_trip() {
    for entry in fs::read_dir(FIXTURES)
        .expect("fixtures directory")
        .filter_map(Result::ok)
    {
        let markdown = fs::read_to_string(entry.path()).expect("fixture");
        let json = md_codec::parse_to_json(&markdown);
        assert_eq!(
            md_codec::serialize_json(&json).expect("valid JSON"),
            markdown,
            "{:?}",
            entry.file_name()
        );
    }
}
