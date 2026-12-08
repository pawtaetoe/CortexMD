mod common;

use common::{answer, answer_with, repo, sent_body};
use github_sync::{
    Admin, AdminError, Delivery, FixtureApi, Hook, HookContentType, NewHook, SecretText,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

#[test]
fn hooks_are_listed_with_their_last_delivery_status() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/hooks?per_page=100&page=1",
        200,
        json!([
            { "id": 1, "active": true, "events": ["push"],
              "config": { "url": "https://ci.example/hook", "content_type": "json" },
              "last_response": { "code": 200, "status": "active", "message": "OK" } },
            { "id": 2, "active": false, "events": ["issues"],
              "config": { "url": "https://old.example/hook", "content_type": "form" },
              "last_response": { "code": null, "status": "unused", "message": null } },
        ]),
    );

    let listed = Admin::new(&api, NOW).hooks(&repo()).unwrap();

    assert_eq!(
        listed[0],
        Hook {
            id: 1,
            url: Some("https://ci.example/hook".to_owned()),
            events: vec!["push".to_owned()],
            active: true,
            content_type: Some(HookContentType::Json),
            last_status: Some(200),
        }
    );
    assert_eq!(listed[1].last_status, None);
    let shown = serde_json::to_value(&listed[1]).unwrap();
    assert_eq!(shown["contentType"], "form");
    assert_eq!(shown["lastStatus"], Value::Null);
}

#[test]
fn a_new_hook_sends_its_secret_once_in_the_config() {
    let api = FixtureApi::new();
    answer(&api, "POST", "/repos/o/r/hooks", 201, json!({ "id": 12 }));
    let hook = NewHook {
        url: "https://ci.example/hook".to_owned(),
        content_type: HookContentType::Json,
        secret: Some(SecretText::new("s3cret-signing".to_owned())),
        events: vec!["push".to_owned(), "pull_request".to_owned()],
    };
    assert!(!format!("{hook:?}").contains("s3cret-signing"));

    let id = Admin::new(&api, NOW).add_hook(&repo(), hook).unwrap();

    assert_eq!(id, 12);
    let expected = json!({
        "name": "web",
        "active": true,
        "events": ["push", "pull_request"],
        "config": {
            "url": "https://ci.example/hook",
            "content_type": "json",
            "insecure_ssl": "0",
            "secret": "s3cret-signing",
        },
    });
    assert_eq!(sent_body(&api, 0), expected);
}

#[test]
fn a_hook_without_a_secret_sends_none() {
    let api = FixtureApi::new();
    answer(&api, "POST", "/repos/o/r/hooks", 201, json!({ "id": 13 }));
    let hook = NewHook {
        url: "https://ci.example/hook".to_owned(),
        content_type: HookContentType::Form,
        secret: None,
        events: vec!["push".to_owned()],
    };

    Admin::new(&api, NOW).add_hook(&repo(), hook).unwrap();

    assert_eq!(sent_body(&api, 0)["config"].get("secret"), None);
}

#[test]
fn deleting_pinging_and_redelivering_reach_the_hook() {
    let api = FixtureApi::new();
    answer(&api, "DELETE", "/repos/o/r/hooks/1", 204, Value::Null);
    answer(&api, "POST", "/repos/o/r/hooks/2/pings", 204, Value::Null);
    answer(
        &api,
        "POST",
        "/repos/o/r/hooks/2/deliveries/900/attempts",
        202,
        json!({}),
    );

    let admin = Admin::new(&api, NOW);
    admin.delete_hook(&repo(), 1).unwrap();
    admin.ping_hook(&repo(), 2).unwrap();
    admin.redeliver(&repo(), 2, 900).unwrap();

    assert_eq!(api.pending(), 0);
}

#[test]
fn the_newest_thirty_deliveries_are_listed() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/hooks/2/deliveries?per_page=30",
        200,
        json!([{ "id": 900, "guid": "g", "event": "push", "status_code": 502,
                 "delivered_at": "2026-05-01T00:00:00Z", "redelivery": false }]),
    );

    let listed = Admin::new(&api, NOW).deliveries(&repo(), 2).unwrap();

    let expected = vec![Delivery {
        id: 900,
        event: "push".to_owned(),
        status_code: Some(502),
        delivered_at: "2026-05-01T00:00:00Z".to_owned(),
        redelivery: false,
    }];
    assert_eq!(listed, expected);
    let shown = serde_json::to_value(&listed).unwrap();
    assert_eq!(shown[0]["statusCode"], 502);
    assert_eq!(shown[0]["deliveredAt"], "2026-05-01T00:00:00Z");
}

#[test]
fn a_token_without_the_hook_scope_is_told_which_scope_it_needs() {
    let api = FixtureApi::new();
    answer_with(
        &api,
        "GET",
        "/repos/o/r/hooks?per_page=100&page=1",
        json!({
            "status": 404,
            "body": { "message": "Not Found" },
            "oauth_scopes": "read:user, gist",
            "accepted_scopes": "admin:repo_hook, read:repo_hook, repo, write:repo_hook",
        }),
    );

    let error = Admin::new(&api, NOW).hooks(&repo()).unwrap_err();

    assert_eq!(
        error,
        AdminError::Denied("This needs the admin token's admin:repo_hook scope.".to_owned())
    );
}
