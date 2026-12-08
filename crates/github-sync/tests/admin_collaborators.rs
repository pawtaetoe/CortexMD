mod common;

use common::{answer, repo, sent_body};
use github_sync::{Admin, Collaborator, FixtureApi, Invitation, Method, Role};
use serde_json::{Value, json};

const NOW: i64 = 1_765_000_000;

#[test]
fn collaborators_are_listed_with_their_role() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/collaborators?affiliation=direct&per_page=100&page=1",
        200,
        json!([
            { "login": "ana", "role_name": "admin", "permissions": { "admin": true } },
            { "login": "bo", "role_name": "triage" },
        ]),
    );

    let listed = Admin::new(&api, NOW).collaborators(&repo()).unwrap();

    let expected = vec![
        Collaborator {
            login: "ana".to_owned(),
            role: "admin".to_owned(),
        },
        Collaborator {
            login: "bo".to_owned(),
            role: "triage".to_owned(),
        },
    ];
    assert_eq!(listed, expected);
}

#[test]
fn invitations_keep_an_email_invite_without_a_login() {
    let api = FixtureApi::new();
    answer(
        &api,
        "GET",
        "/repos/o/r/invitations?per_page=100&page=1",
        200,
        json!([
            { "id": 7, "invitee": { "login": "cy" }, "permissions": "write", "created_at": "2026-03-01T00:00:00Z" },
            { "id": 8, "invitee": null, "permissions": "read", "created_at": "2026-03-02T00:00:00Z" },
        ]),
    );

    let listed = Admin::new(&api, NOW).invitations(&repo()).unwrap();

    assert_eq!(
        listed[0],
        Invitation {
            id: 7,
            login: Some("cy".to_owned()),
            role: "write".to_owned(),
            created_at: "2026-03-01T00:00:00Z".to_owned(),
        }
    );
    assert_eq!(listed[1].login, None);
    let shown = serde_json::to_value(&listed[0]).unwrap();
    assert_eq!(shown["createdAt"], "2026-03-01T00:00:00Z");
}

#[test]
fn each_role_is_sent_as_the_permission_github_names_it() {
    let api = FixtureApi::new();
    let roles = [
        (Role::Read, "pull"),
        (Role::Triage, "triage"),
        (Role::Write, "push"),
        (Role::Maintain, "maintain"),
        (Role::Admin, "admin"),
    ];
    for _ in roles {
        answer(
            &api,
            "PUT",
            "/repos/o/r/collaborators/dee",
            201,
            json!({ "id": 1 }),
        );
    }

    let admin = Admin::new(&api, NOW);
    for (index, (role, permission)) in roles.into_iter().enumerate() {
        admin.invite(&repo(), "dee", role).unwrap();
        assert_eq!(sent_body(&api, index), json!({ "permission": permission }));
    }
}

#[test]
fn changing_a_role_puts_the_collaborator_again() {
    let api = FixtureApi::new();
    answer(
        &api,
        "PUT",
        "/repos/o/r/collaborators/ana",
        204,
        Value::Null,
    );

    Admin::new(&api, NOW)
        .set_role(&repo(), "ana", Role::Maintain)
        .unwrap();

    assert_eq!(sent_body(&api, 0), json!({ "permission": "maintain" }));
}

#[test]
fn removing_and_cancelling_send_deletes() {
    let api = FixtureApi::new();
    answer(
        &api,
        "DELETE",
        "/repos/o/r/collaborators/bo",
        204,
        Value::Null,
    );
    answer(&api, "DELETE", "/repos/o/r/invitations/8", 204, Value::Null);

    let admin = Admin::new(&api, NOW);
    admin.remove_collaborator(&repo(), "bo").unwrap();
    admin.cancel_invitation(&repo(), 8).unwrap();

    let methods: Vec<Method> = api.requests().iter().map(|sent| sent.method).collect();
    assert_eq!(methods, vec![Method::Delete, Method::Delete]);
}

#[test]
fn a_login_with_a_slash_stays_one_path_segment() {
    let api = FixtureApi::new();
    answer(
        &api,
        "DELETE",
        "/repos/o/r/collaborators/a%2Fb",
        404,
        json!({}),
    );

    let error = Admin::new(&api, NOW).remove_collaborator(&repo(), "a/b");

    assert!(error.is_err());
    assert_eq!(api.pending(), 0);
}
