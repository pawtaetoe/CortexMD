mod common;

use common::{answer, repo, sent_body};
use github_sync::{Admin, FixtureApi, RepoChanges, RepoName, Visibility};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

fn rest_repo(description: &str, visibility: &str) -> Value {
    json!({
        "full_name": "o/r", "description": description, "topics": ["notes"],
        "visibility": visibility, "default_branch": "main",
        "has_issues": true, "has_wiki": false, "has_projects": true, "has_discussions": false,
        "allow_merge_commit": false, "allow_squash_merge": true, "allow_rebase_merge": true,
        "delete_branch_on_merge": true, "archived": false,
    })
}

fn branches(api: &FixtureApi) {
    answer(
        api,
        "GET",
        "/repos/o/r/branches?per_page=100",
        200,
        json!([{ "name": "main" }, { "name": "dev" }]),
    );
}

#[test]
fn settings_hold_the_repository_and_its_branch_names() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r",
        200,
        rest_repo("Notes app", "private"),
    );
    branches(&api);

    let settings = Admin::new(&api, NOW).repo_settings(&repo()).unwrap();

    let shown = serde_json::to_value(&settings).unwrap();
    let expected = json!({
        "description": "Notes app", "topics": ["notes"], "visibility": "private",
        "defaultBranch": "main", "branches": ["main", "dev"],
        "hasIssues": true, "hasWiki": false, "hasProjects": true, "hasDiscussions": false,
        "allowMergeCommit": false, "allowSquashMerge": true, "allowRebaseMerge": true,
        "deleteBranchOnMerge": true, "archived": false,
    });
    assert_eq!(shown, expected);
}

#[test]
fn an_update_sends_only_the_fields_changed_and_answers_the_settings_after() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PATCH",
        "/repos/o/r",
        200,
        rest_repo("Public notes", "public"),
    );
    branches(&api);
    let changes: RepoChanges = serde_json::from_value(json!({
        "description": "Public notes",
        "visibility": "public",
        "deleteBranchOnMerge": true,
    }))
    .unwrap();

    let after = Admin::new(&api, NOW)
        .update_repo(&repo(), &changes)
        .unwrap();

    assert_eq!(
        sent_body(&api, 0),
        json!({ "description": "Public notes", "visibility": "public", "delete_branch_on_merge": true })
    );
    assert_eq!(after.visibility, Visibility::Public);
    assert_eq!(after.description.as_deref(), Some("Public notes"));
}

#[test]
fn topics_are_replaced_whole_and_archiving_patches_the_repository() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/topics",
        200,
        json!({ "names": ["a", "b"] }),
    );
    answer(&api, "PATCH", "/repos/o/r", 200, rest_repo("x", "public"));

    let admin = Admin::new(&api, NOW);
    admin
        .set_topics(&repo(), &["a".to_owned(), "b".to_owned()])
        .unwrap();
    admin.archive(&repo()).unwrap();

    assert_eq!(sent_body(&api, 0), json!({ "names": ["a", "b"] }));
    assert_eq!(sent_body(&api, 1), json!({ "archived": true }));
}

#[test]
fn deploy_keys_are_listed_added_and_deleted() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/keys?per_page=100&page=1",
        200,
        json!([{ "id": 3, "title": "ci", "key": "ssh-ed25519 AAAA", "read_only": true,
                 "created_at": "2026-01-01T00:00:00Z", "verified": true }]),
    );
    answer(&api, "POST", "/repos/o/r/keys", 201, json!({ "id": 4 }));
    answer(&api, "DELETE", "/repos/o/r/keys/3", 204, Value::Null);

    let admin = Admin::new(&api, NOW);
    let listed = admin.deploy_keys(&repo()).unwrap();
    let id = admin
        .add_deploy_key(&repo(), "deploy", " ssh-ed25519 AAAAC3 me\n", false)
        .unwrap();
    admin.delete_deploy_key(&repo(), 3).unwrap();

    assert_eq!(
        serde_json::to_value(&listed).unwrap(),
        json!([{ "id": 3, "title": "ci", "readOnly": true, "createdAt": "2026-01-01T00:00:00Z" }])
    );
    assert_eq!(id, 4);
    assert_eq!(
        sent_body(&api, 1),
        json!({ "title": "deploy", "key": "ssh-ed25519 AAAAC3 me", "read_only": false })
    );
}

#[test]
fn the_picker_lists_only_repositories_with_admin_rights() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100&page=1",
        200,
        json!([
            { "full_name": "o/mine", "private": true, "description": "Mine", "permissions": { "admin": true } },
            { "full_name": "o/theirs", "private": false, "permissions": { "admin": false, "push": true } },
            { "full_name": "o/old", "private": false, "archived": true, "permissions": { "admin": true } },
        ]),
    );

    let listed = Admin::new(&api, NOW).repos().unwrap();

    let names: Vec<RepoName> = listed.into_iter().map(|repo| repo.name).collect();
    assert_eq!(
        names,
        vec![
            RepoName::parse("o/mine").unwrap(),
            RepoName::parse("o/old").unwrap(),
        ]
    );
}

#[test]
fn the_tokens_user_is_read_from_github() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/user",
        200,
        json!({ "login": "ana", "id": 1 }),
    );

    assert_eq!(Admin::new(&api, NOW).login().unwrap(), "ana");
}
