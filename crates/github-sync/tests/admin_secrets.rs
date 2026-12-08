mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{answer, repo, sent_body};
use crypto_box::SecretKey;
use crypto_box::aead::OsRng;
use github_sync::{
    Admin, AdminError, FixtureApi, Method, SecretEntry, SecretKind, SecretScope, SecretText,
    Variable,
};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;
const PLAINTEXT: &str = "hunter2-very-secret";

fn actions(environment: Option<&str>) -> SecretScope {
    SecretScope {
        kind: SecretKind::Actions,
        environment: environment.map(str::to_owned),
    }
}

fn dependabot() -> SecretScope {
    SecretScope {
        kind: SecretKind::Dependabot,
        environment: None,
    }
}

#[test]
fn environment_secrets_are_listed_by_name_under_the_encoded_environment() {
    let api = FixtureApi::new();
    let body = json!({ "total_count": 1, "secrets": [
        { "name": "DEPLOY_KEY", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-02-01T00:00:00Z" },
    ] });
    answer(
        &api,
        "GET",
        "/repos/o/r/environments/Prod%20env/secrets?per_page=100&page=1",
        200,
        body,
    );

    let listed = Admin::new(&api, NOW)
        .secrets(&repo(), &actions(Some("Prod env")))
        .unwrap();

    let expected = vec![SecretEntry {
        name: "DEPLOY_KEY".to_owned(),
        updated_at: "2026-02-01T00:00:00Z".to_owned(),
    }];
    assert_eq!(listed, expected);
    let shown = serde_json::to_value(&listed).unwrap();
    assert_eq!(
        shown,
        json!([{ "name": "DEPLOY_KEY", "updatedAt": "2026-02-01T00:00:00Z" }])
    );
}

#[test]
fn a_secret_is_sealed_with_the_repository_key_and_opens_with_its_secret_half() {
    let api = FixtureApi::new();
    let secret_key = SecretKey::generate(&mut OsRng);
    let public = STANDARD.encode(secret_key.public_key().as_bytes());
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/secrets/public-key",
        200,
        json!({ "key_id": "568250167242549743", "key": public }),
    );
    answer(
        &api,
        "PUT",
        "/repos/o/r/actions/secrets/API_TOKEN",
        201,
        Value::Null,
    );

    let value = SecretText::new(PLAINTEXT.to_owned());
    Admin::new(&api, NOW)
        .set_secret(&repo(), &actions(None), "API_TOKEN", value)
        .unwrap();

    let body = sent_body(&api, 1);
    assert_eq!(body["key_id"], "568250167242549743");
    assert!(!body.to_string().contains(PLAINTEXT));
    let sealed = STANDARD
        .decode(body["encrypted_value"].as_str().unwrap())
        .unwrap();
    // A sealed box is the sender's 32-byte key, the message and a 16-byte tag.
    assert_eq!(sealed.len(), 32 + PLAINTEXT.len() + 16);
    let opened = secret_key.unseal(&sealed).unwrap();
    assert_eq!(opened, PLAINTEXT.as_bytes());
}

#[test]
fn a_key_github_sends_that_isnt_32_bytes_stops_before_anything_is_written() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/dependabot/secrets/public-key",
        200,
        json!({ "key_id": "1", "key": STANDARD.encode([7u8; 31]) }),
    );

    let error = Admin::new(&api, NOW)
        .set_secret(
            &repo(),
            &dependabot(),
            "NPM_TOKEN",
            SecretText::new(PLAINTEXT.to_owned()),
        )
        .unwrap_err();

    assert!(matches!(error, AdminError::Invalid(_)));
    assert_eq!(api.requests().len(), 1);
}

#[test]
fn dependabot_secrets_have_no_environments_and_nothing_is_sent() {
    let api = FixtureApi::new();
    let scope = SecretScope {
        kind: SecretKind::Dependabot,
        environment: Some("prod".to_owned()),
    };

    let error = Admin::new(&api, NOW).secrets(&repo(), &scope).unwrap_err();

    assert_eq!(
        error,
        AdminError::Refused("Dependabot secrets have no environments.".to_owned())
    );
    assert!(api.requests().is_empty());
}

#[test]
fn deleting_a_dependabot_secret_sends_a_delete() {
    let api = FixtureApi::new();
    answer(
        &api,
        "DELETE",
        "/repos/o/r/dependabot/secrets/NPM_TOKEN",
        204,
        Value::Null,
    );

    Admin::new(&api, NOW)
        .delete_secret(&repo(), &dependabot(), "NPM_TOKEN")
        .unwrap();

    assert_eq!(api.requests()[0].method, Method::Delete);
}

#[test]
fn a_name_that_would_climb_out_of_the_path_is_refused() {
    let api = FixtureApi::new();

    let error = Admin::new(&api, NOW)
        .delete_secret(&repo(), &actions(None), "..")
        .unwrap_err();

    assert!(matches!(error, AdminError::Refused(_)));
    assert!(api.requests().is_empty());
}

#[test]
fn secret_text_never_prints_its_value() {
    let text = SecretText::new(PLAINTEXT.to_owned());
    assert_eq!(format!("{text:?}"), "SecretText(..)");
}

#[test]
fn variables_read_every_full_page_of_thirty() {
    let api = FixtureApi::new();
    let variable = |n: usize| json!({ "name": format!("V{n}"), "value": "x", "created_at": "c", "updated_at": "u" });
    let full: Vec<Value> = (0..30).map(variable).collect();
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/variables?per_page=30&page=1",
        200,
        json!({ "total_count": 31, "variables": full }),
    );
    answer(
        &api,
        "GET",
        "/repos/o/r/actions/variables?per_page=30&page=2",
        200,
        json!({ "total_count": 31, "variables": [variable(30)] }),
    );

    let listed = Admin::new(&api, NOW).variables(&repo(), None).unwrap();

    assert_eq!(listed.len(), 31);
    assert_eq!(
        listed[30],
        Variable {
            name: "V30".to_owned(),
            value: "x".to_owned(),
            updated_at: "u".to_owned(),
        }
    );
    assert_eq!(api.pending(), 0);
}

#[test]
fn setting_a_new_variable_updates_first_then_creates_it() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PATCH",
        "/repos/o/r/environments/prod/variables/REGION",
        404,
        json!({ "message": "Not Found" }),
    );
    answer(
        &api,
        "POST",
        "/repos/o/r/environments/prod/variables",
        201,
        json!({}),
    );

    Admin::new(&api, NOW)
        .set_variable(&repo(), Some("prod"), "REGION", "eu-west-1")
        .unwrap();

    let expected = json!({ "name": "REGION", "value": "eu-west-1" });
    assert_eq!(sent_body(&api, 0), expected);
    assert_eq!(sent_body(&api, 1), expected);
}

#[test]
fn setting_an_existing_variable_updates_it_only() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PATCH",
        "/repos/o/r/actions/variables/REGION",
        204,
        Value::Null,
    );

    Admin::new(&api, NOW)
        .set_variable(&repo(), None, "REGION", "us-east-1")
        .unwrap();

    assert_eq!(api.requests().len(), 1);
}

#[test]
fn environments_are_listed_by_name() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/environments?per_page=100&page=1",
        200,
        json!({ "total_count": 2, "environments": [{ "name": "prod" }, { "name": "staging" }] }),
    );

    let listed = Admin::new(&api, NOW).environments(&repo()).unwrap();

    assert_eq!(listed, vec!["prod".to_owned(), "staging".to_owned()]);
}
