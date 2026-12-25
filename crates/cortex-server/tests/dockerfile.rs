// The server image builds each crate from stub sources first, for the layer cache
// (deploy/Dockerfile), so a crate it forgets fails only in a fresh checkout.
use std::path::Path;

// `text` of the stage `name`, up to the next one.
fn stage<'a>(dockerfile: &'a str, name: &str) -> &'a str {
    let (_, rest) = dockerfile.split_once(&format!(" AS {name}\n")).unwrap();
    rest.split("\nFROM ").next().unwrap()
}

#[test]
fn the_image_builds_every_workspace_crate_from_its_real_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let (manifest, dockerfile) = (read("Cargo.toml"), read("deploy/Dockerfile"));
    let (_, members) = manifest.split_once("members = [").unwrap();
    let members: Vec<&str> = members
        .split(']')
        .next()
        .unwrap()
        .split(',')
        .map(|member| member.trim().trim_matches('"'))
        .filter(|member| !member.is_empty())
        .collect();
    assert!(members.contains(&"crates/md-codec"), "{members:?}");
    for name in ["codec", "build"] {
        let stage = stage(&dockerfile, name);
        for member in &members {
            let manifest = format!("COPY {member}/Cargo.toml {member}/\n");
            let whole = format!("COPY {member} {member}\n");
            assert!(
                stage.contains(&manifest) || stage.contains(&whole),
                "{name} lacks {member}"
            );
        }
        assert!(
            stage.contains("for crate in crates/*/;"),
            "{name} has no stubs"
        );
    }
    let (_, real) = stage(&dockerfile, "build")
        .split_once("\nCOPY crates crates\n")
        .unwrap();
    let touched = real.find("find crates -name '*.rs' -exec touch {} +");
    assert!(
        touched.is_some_and(|at| real[at..].contains("cargo build")),
        "Every crate's source must be newer than its stub's output"
    );
}
