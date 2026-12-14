mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{answer, repo};
use github_sync::{
    ApiError, EntryKind, FILE_LIMIT, FileKind, FixtureApi, GitHubLive, TagInfo, TreeEntry,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

fn commit(sha: &str, message: &str) -> Value {
    json!({
        "sha": sha, "html_url": format!("https://github.com/o/r/commit/{sha}"),
        "author": { "login": "ada" },
        "commit": { "message": message, "author": { "name": "Ada", "date": "2026-12-14T08:00:00Z" } },
    })
}

#[test]
fn commits_page_by_thirty_on_a_slashed_branch() {
    let api = FixtureApi::new();
    let full: Vec<Value> = (0..30)
        .map(|n| commit(&format!("c{n}"), "Work\n\nMore"))
        .collect();
    answer(
        &api,
        "GET",
        "/repos/o/r/commits?sha=feature%2Fx&per_page=30&page=1",
        200,
        json!(full),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/commits?sha=feature%2Fx&per_page=30&page=2",
        200,
        json!([commit("c30", "Last")]),
    );
    let live = GitHubLive::new(&api, NOW);

    let first = live.commits(&repo(), "feature/x", 1).unwrap();
    let second = live.commits(&repo(), "feature/x", 2).unwrap();

    assert!(first.more);
    assert_eq!(first.commits.len(), 30);
    assert_eq!(first.commits[0].title, "Work");
    assert_eq!(first.commits[0].message, "Work\n\nMore");
    assert_eq!(first.commits[0].url, "https://github.com/o/r/commit/c0");
    assert!(!second.more);
}

#[test]
fn a_commit_reads_its_parents_totals_and_parsed_files() {
    let api = FixtureApi::new();
    let mut detail = commit("abc", "Fix it");
    detail["parents"] = json!([{ "sha": "p1" }, { "sha": "p2" }]);
    detail["stats"] = json!({ "additions": 3, "deletions": 1, "total": 4 });
    detail["files"] = json!([
        { "filename": "a.rs", "status": "modified", "additions": 3, "deletions": 1, "changes": 4,
          "patch": "@@ -1,2 +1,4 @@\n a\n-b\n+c\n+d\n+e", "blob_url": "https://github.com/o/r/blob/abc/a.rs" },
        { "filename": "logo.png", "status": "added", "additions": 0, "deletions": 0, "changes": 0,
          "blob_url": "https://github.com/o/r/blob/abc/logo.png" },
    ]);
    answer(&api, "GET", "/repos/o/r/commits/abc", 200, detail);

    let found = GitHubLive::new(&api, NOW).commit(&repo(), "abc").unwrap();

    assert_eq!(found.info.sha, "abc");
    assert_eq!(found.parents, ["p1", "p2"]);
    assert_eq!((found.additions, found.deletions), (3, 1));
    assert_eq!(found.files[0].line_count, 5);
    assert_eq!(found.files[0].hunks[0].lines[4].new, Some(4));
    assert!(found.files[1].binary);
}

fn folder_answer(api: &FixtureApi, expression: &str, object: Value) {
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query Folder", format!("\"expression\":\"{expression}\"")],
        "response": { "status": 200, "body": { "data": { "repository": { "object": object } } } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

fn root() -> Value {
    json!({ "oid": "tree1", "entries": [
        { "name": "src", "type": "tree", "mode": 16384, "object": {} },
        { "name": "README.md", "type": "blob", "mode": 33188, "object": { "byteSize": 12 } },
        { "name": "link", "type": "blob", "mode": 40960, "object": { "byteSize": 4 } },
        { "name": "vendor", "type": "commit", "mode": 57344, "object": null },
    ] })
}

fn entry(path: &str, kind: EntryKind, size: Option<i64>) -> TreeEntry {
    TreeEntry {
        path: path.to_owned(),
        kind,
        size,
    }
}

#[test]
fn the_whole_tree_comes_in_one_listing() {
    let api = FixtureApi::new();
    folder_answer(&api, "feature/x:", root());
    answer(
        &api,
        "GET",
        "/repos/o/r/git/trees/tree1?recursive=1",
        200,
        json!({ "sha": "tree1", "truncated": false, "tree": [
            { "path": "README.md", "mode": "100644", "type": "blob", "size": 12 },
            { "path": "src", "mode": "040000", "type": "tree" },
            { "path": "src/main.rs", "mode": "100644", "type": "blob", "size": 40 },
            { "path": "link", "mode": "120000", "type": "blob", "size": 4 },
            { "path": "vendor", "mode": "160000", "type": "commit" },
        ] }),
    );

    let tree = GitHubLive::new(&api, NOW)
        .tree(&repo(), "feature/x", None)
        .unwrap();

    assert_eq!(tree.sha, "tree1");
    assert!(!tree.truncated);
    assert_eq!(
        tree.entries,
        [
            entry("README.md", EntryKind::File, Some(12)),
            entry("src", EntryKind::Dir, None),
            entry("src/main.rs", EntryKind::File, Some(40)),
            entry("link", EntryKind::Symlink, Some(4)),
            entry("vendor", EntryKind::Submodule, None),
        ]
    );
}

#[test]
fn a_truncated_tree_falls_back_to_the_root_folder() {
    let api = FixtureApi::new();
    folder_answer(&api, "main:", root());
    answer(
        &api,
        "GET",
        "/repos/o/r/git/trees/tree1?recursive=1",
        200,
        json!({ "sha": "tree1", "truncated": true, "tree": [] }),
    );

    let tree = GitHubLive::new(&api, NOW)
        .tree(&repo(), "main", None)
        .unwrap();

    assert!(tree.truncated);
    assert_eq!(
        tree.entries,
        [
            entry("src", EntryKind::Dir, None),
            entry("README.md", EntryKind::File, Some(12)),
            entry("link", EntryKind::Symlink, Some(4)),
            entry("vendor", EntryKind::Submodule, None),
        ]
    );
}

#[test]
fn one_folder_lists_its_children_from_the_root() {
    let api = FixtureApi::new();
    folder_answer(
        &api,
        "main:src/ui",
        json!({ "oid": "tree9", "entries": [
            { "name": "view.rs", "type": "blob", "mode": 33188, "object": { "byteSize": 7 } },
        ] }),
    );

    let tree = GitHubLive::new(&api, NOW)
        .tree(&repo(), "main", Some("/src/ui/"))
        .unwrap();

    assert_eq!(api.pending(), 0);
    assert_eq!(tree.sha, "tree9");
    assert!(!tree.truncated);
    assert_eq!(
        tree.entries,
        [entry("src/ui/view.rs", EntryKind::File, Some(7))]
    );
}

#[test]
fn a_missing_branch_or_folder_is_not_found() {
    let api = FixtureApi::new();
    folder_answer(&api, "gone:", Value::Null);

    let error = GitHubLive::new(&api, NOW)
        .tree(&repo(), "gone", None)
        .unwrap_err();

    assert!(matches!(error, ApiError::Refused { status: 404, .. }));
}

// GitHub's base64 wraps every 60 characters.
fn content(path: &str, bytes: &[u8]) -> Value {
    let encoded = STANDARD.encode(bytes);
    let wrapped: Vec<String> = encoded
        .as_bytes()
        .chunks(60)
        .map(|line| String::from_utf8(line.to_vec()).unwrap())
        .collect();
    json!({
        "type": "file", "path": path, "size": bytes.len(), "encoding": "base64",
        "content": wrapped.join("\n"), "html_url": format!("https://github.com/o/r/blob/main/{path}"),
    })
}

#[test]
fn files_come_decoded_as_text_markdown_image_or_binary() {
    let api = FixtureApi::new();
    let long_text = "fn main() {}\n".repeat(20);
    let cases: [(&str, &[u8]); 4] = [
        ("src/main.rs", long_text.as_bytes()),
        ("docs/Guide.md", b"# Guide"),
        ("logo.png", &[0x89, b'P', b'N', b'G', 0, 1]),
        ("tool.bin", &[0x7f, b'E', 0, 0]),
    ];
    for (path, bytes) in cases {
        answer(
            &api,
            "GET",
            &format!("/repos/o/r/contents/{path}?ref=feature%2Fx"),
            200,
            content(path, bytes),
        );
    }
    let live = GitHubLive::new(&api, NOW);

    let read: Vec<_> = cases
        .iter()
        .map(|(path, _)| live.file(&repo(), "feature/x", path).unwrap())
        .collect();

    assert_eq!(read[0].kind, FileKind::Text);
    assert_eq!(read[0].text.as_deref(), Some(long_text.as_str()));
    assert_eq!(read[1].kind, FileKind::Markdown);
    assert_eq!(read[1].text.as_deref(), Some("# Guide"));
    assert_eq!(read[2].kind, FileKind::Image);
    assert_eq!(
        read[2].bytes.as_deref(),
        Some(&[0x89, b'P', b'N', b'G', 0, 1][..])
    );
    assert_eq!(read[3].kind, FileKind::Binary);
    assert_eq!((read[3].text.clone(), read[3].bytes.clone()), (None, None));
    assert_eq!(read[3].url, "https://github.com/o/r/blob/main/tool.bin");
}

#[test]
fn a_file_over_the_limit_is_only_linked_and_a_folder_refused() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/big.json?ref=main",
        200,
        json!({ "type": "file", "path": "big.json", "size": FILE_LIMIT + 1, "encoding": "none",
            "content": "", "html_url": "https://github.com/o/r/blob/main/big.json" }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/at.json?ref=main",
        200,
        json!({ "type": "file", "path": "at.json", "size": FILE_LIMIT, "encoding": "base64",
            "content": STANDARD.encode("{}"), "html_url": "https://github.com/o/r/blob/main/at.json" }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/contents/src?ref=main",
        200,
        json!([]),
    );
    let live = GitHubLive::new(&api, NOW);

    let big = live.file(&repo(), "main", "big.json").unwrap();
    let at_limit = live.file(&repo(), "main", "at.json").unwrap();
    let folder = live.file(&repo(), "main", "src").unwrap_err();

    assert_eq!(big.kind, FileKind::TooLarge);
    assert_eq!(big.text, None);
    assert_eq!(at_limit.kind, FileKind::Text);
    assert!(matches!(folder, ApiError::Refused { status: 422, .. }));
}

#[test]
fn releases_name_themselves_by_tag_when_unnamed_and_drafts_have_no_date() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/releases?per_page=30",
        200,
        json!([
            { "name": "", "tag_name": "v0.4.0", "published_at": "2026-12-14T00:00:00Z", "draft": true,
              "prerelease": false, "body": null, "html_url": "https://github.com/o/r/releases/v0.4.0", "assets": [] },
            { "name": "Notion import", "tag_name": "v0.3.1", "published_at": "2026-12-10T00:00:00Z",
              "draft": false, "prerelease": true, "body": "## Added\n- Import",
              "html_url": "https://github.com/o/r/releases/tag/v0.3.1",
              "assets": [{ "name": "app.dmg", "size": 2048,
                "browser_download_url": "https://github.com/o/r/releases/download/v0.3.1/app.dmg" }] },
        ]),
    );

    let releases = GitHubLive::new(&api, NOW).releases(&repo()).unwrap();

    assert_eq!(releases[0].name, "v0.4.0");
    assert_eq!(releases[0].published_at, None);
    assert_eq!(releases[0].notes, "");
    assert_eq!(releases[1].name, "Notion import");
    assert!(releases[1].prerelease);
    assert_eq!(releases[1].assets[0].size, 2048);
    let shown = serde_json::to_value(&releases[1].assets[0]).unwrap();
    assert_eq!(
        shown["url"],
        "https://github.com/o/r/releases/download/v0.3.1/app.dmg"
    );
}

#[test]
fn tags_point_at_their_commit_whether_annotated_or_light() {
    let api = FixtureApi::new();
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "body_contains": ["query Tags", "refs/tags/"],
        "response": { "status": 200, "body": { "data": { "repository": { "refs": { "nodes": [
            { "name": "v0.3.1", "target": { "oid": "tagobj", "target": {
                "oid": "c2", "committedDate": "2026-12-10T00:00:00Z" } } },
            { "name": "v0.3.0", "target": { "oid": "c1", "committedDate": "2026-12-01T00:00:00Z" } },
            { "name": "broken", "target": null },
        ] } } } } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();

    let tags = GitHubLive::new(&api, NOW).tags(&repo()).unwrap();

    assert_eq!(
        tags,
        [
            TagInfo {
                name: "v0.3.1".to_owned(),
                sha: "c2".to_owned(),
                date: Some("2026-12-10T00:00:00Z".to_owned()),
            },
            TagInfo {
                name: "v0.3.0".to_owned(),
                sha: "c1".to_owned(),
                date: Some("2026-12-01T00:00:00Z".to_owned()),
            },
        ]
    );
}

#[test]
fn a_repository_graphql_cannot_resolve_is_not_found() {
    let api = FixtureApi::new();
    let exchange = json!([{
        "method": "POST",
        "path": "/graphql",
        "response": { "status": 200, "body": { "data": { "repository": null }, "errors": [{
            "type": "NOT_FOUND", "message": "Could not resolve to a Repository with the name 'o/r'.",
        }] } },
    }]);
    api.push_json(&exchange.to_string()).unwrap();

    let error = GitHubLive::new(&api, NOW).tags(&repo()).unwrap_err();

    assert!(
        matches!(error, ApiError::Refused { status: 404, .. }),
        "{error:?}"
    );
}
