use github_sync::{
    ApiError, AvailableRepo, Error, FixtureApi, RepoName, available_repos, viewer_login,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

fn page_path(page: usize) -> String {
    format!(
        "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100&page={page}",
    )
}

fn repo(name: &str) -> Value {
    json!({ "full_name": name, "private": false, "description": null, "archived": false })
}

fn reply(api: &FixtureApi, page: usize, status: u16, body: Value) {
    let exchange = json!([{
        "method": "GET",
        "path": page_path(page),
        "response": { "status": status, "body": body },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

fn full_page(page: usize) -> Value {
    Value::Array((0..100).map(|n| repo(&format!("o/r{page}-{n}"))).collect())
}

#[test]
fn a_short_page_is_the_last_and_archived_repositories_are_left_out() {
    let api = FixtureApi::new();
    let body = json!([
        { "full_name": "o/app", "private": true, "description": "The app", "archived": false },
        { "full_name": "o/old", "private": false, "description": null, "archived": true },
        { "full_name": "team/site", "private": false, "description": "  ", "archived": false },
    ]);
    reply(&api, 1, 200, body);

    let found = available_repos(&api, NOW).unwrap();

    let expected = vec![
        AvailableRepo {
            name: RepoName::parse("o/app").unwrap(),
            private: true,
            description: Some("The app".to_owned()),
        },
        AvailableRepo {
            name: RepoName::parse("team/site").unwrap(),
            private: false,
            description: None,
        },
    ];
    assert_eq!(found.repos, expected);
    assert!(!found.more);
    assert_eq!(api.requests().len(), 1);
}

#[test]
fn a_full_page_reads_the_next_and_an_empty_one_ends_it() {
    let api = FixtureApi::new();
    reply(&api, 1, 200, full_page(1));
    reply(&api, 2, 200, json!([]));

    let found = available_repos(&api, NOW).unwrap();

    assert_eq!(found.repos.len(), 100);
    assert!(!found.more);
    assert_eq!(api.pending(), 0);
}

#[test]
fn five_full_pages_stop_reading_and_say_there_are_more() {
    let api = FixtureApi::new();
    for page in 1..=5 {
        reply(&api, page, 200, full_page(page));
    }

    let found = available_repos(&api, NOW).unwrap();

    assert_eq!(found.repos.len(), 500);
    assert!(found.more);
    assert_eq!(api.requests().len(), 5);
}

#[test]
fn a_refused_token_fails_the_listing() {
    let api = FixtureApi::new();
    reply(&api, 1, 401, json!({ "message": "Bad credentials" }));

    let error = available_repos(&api, NOW).unwrap_err();

    assert!(matches!(error, Error::Api(ApiError::Unauthorized)));
}

fn user_reply(api: &FixtureApi, status: u16, body: Value) {
    let exchange = json!([{
        "method": "GET",
        "path": "/user",
        "response": { "status": status, "body": body },
    }]);
    api.push_json(&exchange.to_string()).unwrap();
}

#[test]
fn the_viewer_login_is_read_from_the_user() {
    let api = FixtureApi::new();
    user_reply(&api, 200, json!({ "login": "ada", "id": 7 }));

    assert_eq!(viewer_login(&api, NOW).unwrap(), "ada");
    assert_eq!(api.pending(), 0);
}

#[test]
fn a_refused_token_has_no_login() {
    let api = FixtureApi::new();
    user_reply(&api, 401, json!({ "message": "Bad credentials" }));

    let error = viewer_login(&api, NOW).unwrap_err();

    assert!(matches!(error, Error::Api(ApiError::Unauthorized)));
}
