// Shared set-up: a mirror over recorded GitHub exchanges (`tests/fixtures`).

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use github_sync::{FixtureApi, IssueRef, Mirror, RepoName};
use serde_json::{Value, json};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

pub fn repo() -> RepoName {
    RepoName::parse("o/r").unwrap()
}

pub fn issue(text: &str) -> IssueRef {
    IssueRef::parse(text).unwrap()
}

pub fn open(api: &FixtureApi) -> (tempfile::TempDir, Mirror) {
    let dir = tempfile::tempdir().unwrap();
    let mirror = Mirror::open(&dir.path().join("github.db"), Some(Box::new(api.clone()))).unwrap();
    (dir, mirror)
}

// Queues the exchanges of `tests/fixtures/<name>.json`, each `{{key}}` filled from `vars`.
pub fn push(api: &FixtureApi, name: &str, vars: &[(&str, &str)]) {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}.json"));
    let mut json = fs::read_to_string(&file).unwrap();
    for (key, value) in vars {
        json = json.replace(&format!("{{{{{key}}}}}"), value);
    }
    api.push_json(&json).unwrap();
}

// Queues one exchange: `method` on `path`, answered with `status` and `body`.
pub fn answer(api: &FixtureApi, method: &str, path: &str, status: u16, body: Value) {
    answer_with(api, method, path, json!({ "status": status, "body": body }));
}

// Queues one exchange answered with `response`, headers included.
pub fn answer_with(api: &FixtureApi, method: &str, path: &str, response: Value) {
    let exchange = json!([{ "method": method, "path": path, "response": response }]);
    api.push_json(&exchange.to_string()).unwrap();
}

// The body of the `index`th request sent.
pub fn sent_body(api: &FixtureApi, index: usize) -> Value {
    api.requests()[index].body.clone().unwrap_or(Value::Null)
}

// A mirror holding `o/r` as first refreshed: open #1 "First" (bug, Todo on Roadmap) and
// closed #2 "Second" (docs), its sub-issue.
pub fn seeded() -> (tempfile::TempDir, Mirror, FixtureApi) {
    let api = FixtureApi::new();
    let (dir, mut mirror) = open(&api);
    push(&api, "repo_meta", &[]);
    push(&api, "issues_first", &[]);
    push(&api, "items_first", &[]);
    let report = mirror.refresh(&[repo()]).unwrap();
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(api.pending(), 0);
    (dir, mirror, api)
}
