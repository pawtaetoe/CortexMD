// The app's version from app/pubspec.yaml, its one source, as CORTEXMD_VERSION. The updater
// compares releases against it and Settings → About shows it.

use std::path::Path;

fn main() {
    let pubspec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/pubspec.yaml");
    println!("cargo::rerun-if-changed={}", pubspec.display());
    let text = std::fs::read_to_string(&pubspec)
        .unwrap_or_else(|error| panic!("Couldn't read {}: {error}", pubspec.display()));
    // `version: 0.4.0+1` gives 0.4.0; the build number after `+` is Android's alone.
    let version = text
        .lines()
        .find_map(|line| line.strip_prefix("version:"))
        .map(|value| {
            value
                .trim()
                .split('+')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .filter(|version| !version.is_empty())
        .unwrap_or_else(|| panic!("No version line in {}", pubspec.display()));
    println!("cargo::rustc-env=CORTEXMD_VERSION={version}");
}
