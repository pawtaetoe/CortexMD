// Public links end to end (docs/06 §10, Public Links): the owner's device makes, lists,
// copies, changes, renews and revokes links on a real cortex-server, and each address is
// tried on the server's public listener.

use reqwest::StatusCode;
use serde_json::Value;
use vault_core::VaultPath;

use crate::public_links::{FileAddresses, LinkChanges, LinkError, NewLinkSettings, OwnLinks};
use crate::server_link::tests::serve_public;
use crate::shares_e2e_tests::{on_owner, owner, owner_vault};
use crate::spaces_e2e_tests::device;

const ACME: &str = "work/clients/acme.md";
const NOTES: &str = "work/clients/acme/notes.md";

// What `GET <address>/api/tree` answers, and its body when it is JSON.
async fn tree(address: &str) -> (StatusCode, Value) {
    let response = reqwest::get(format!("{address}/api/tree")).await.unwrap();
    let status = response.status();
    (status, response.json().await.unwrap_or(Value::Null))
}

fn settings(level: &str, password: Option<&str>) -> NewLinkSettings {
    NewLinkSettings {
        level: level.to_owned(),
        scope: "anyone".to_owned(),
        password: password.map(str::to_owned),
        ..NewLinkSettings::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_made_copied_changed_renewed_and_revoked() {
    let server = serve_public().await;
    let public = server.public_url.clone().unwrap();
    let alice = device(&server, "alice", "laptop").await;
    for (at, text) in [(ACME, "# Acme\n"), (NOTES, "# Notes\n")] {
        let path = VaultPath::parse(at).unwrap();
        on_owner(&server, move |vault| {
            vault.save(&path, text.as_bytes(), None, &owner()).unwrap()
        })
        .await;
    }
    let here = FileAddresses {
        data_dir: alice.dir.path().join("links"),
    };
    let links = OwnLinks {
        api: alice.link.api(),
        session: alice.session().await,
        vault_id: owner_vault(&server),
        addresses: &here,
    };
    let acme = VaultPath::parse(ACME).unwrap();

    // Made without and with a password; each address works on the public listener.
    let open = links.create(&acme, &settings("read", None)).await.unwrap();
    assert!(
        open.url.starts_with(&format!("{public}/s/acme-")),
        "{}",
        open.url
    );
    let (status, seen) = tree(&open.url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seen["level"], "read");
    let guarded = links
        .create(&acme, &settings("comment", Some("open sesame")))
        .await
        .unwrap();
    assert_eq!(tree(&guarded.url).await.0, StatusCode::UNAUTHORIZED);

    // Listed with Copy here, inherited on the page below, and New code on another device.
    let listed = serde_json::to_value(links.list(&acme).await.unwrap()).unwrap();
    assert_eq!(listed["available"], true);
    assert_eq!(listed["links"].as_array().unwrap().len(), 2);
    assert!(
        listed["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["copyable"] == true)
    );
    assert!(!listed.to_string().contains(&open.url), "{listed}");
    let below =
        serde_json::to_value(links.list(&VaultPath::parse(NOTES).unwrap()).await.unwrap()).unwrap();
    assert_eq!(below["links"][0]["via"]["path"], format!("server:{ACME}"));
    let open_id = open.link.id.clone();
    assert_eq!(links.copy(&open_id).await.unwrap(), open.url);
    let elsewhere_dir = tempfile::tempdir().unwrap();
    let elsewhere = FileAddresses {
        data_dir: elsewhere_dir.path().to_path_buf(),
    };
    let phone = OwnLinks {
        addresses: &elsewhere,
        session: alice.session().await,
        vault_id: owner_vault(&server),
        api: alice.link.api(),
    };
    assert_eq!(phone.copy(&open_id).await, Err(LinkError::NoAddress));
    let on_phone = serde_json::to_value(phone.list(&acme).await.unwrap()).unwrap();
    assert_eq!(on_phone["links"][0]["copyable"], false);

    // A level change holds at once.
    let change: LinkChanges =
        serde_json::from_value(serde_json::json!({ "level": "write" })).unwrap();
    let changed = links.update(&acme, &open_id, &change).await.unwrap();
    assert_eq!(serde_json::to_value(changed).unwrap()["level"], "write");
    assert_eq!(tree(&open.url).await.1["level"], "write");

    // A new code ends the old address and replaces the kept one.
    let renewed = links.new_code(&acme, &open_id).await.unwrap();
    assert_ne!(renewed.url, open.url);
    assert_eq!(tree(&open.url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(tree(&renewed.url).await.0, StatusCode::OK);
    assert_eq!(links.copy(&open_id).await.unwrap(), renewed.url);

    // Revoked, it no longer works and its address is forgotten.
    links.revoke(&acme, &open_id).await.unwrap();
    assert_eq!(tree(&renewed.url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(links.copy(&open_id).await, Err(LinkError::NoAddress));
    let left = serde_json::to_value(links.list(&acme).await.unwrap()).unwrap();
    assert_eq!(left["links"].as_array().unwrap().len(), 1);

    alice.manager.stop();
}
