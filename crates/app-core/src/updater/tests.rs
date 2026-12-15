use std::net::Ipv4Addr;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

use super::*;

const PLATFORM_KEY: &str = "linux-x86_64";
const PAGE: &str = "https://github.com/o/r/releases/tag/v1.3.0";

// A throwaway signing key, made for each test.
struct TestKey(Ed25519KeyPair);

impl TestKey {
    fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Self(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
    }

    fn public(&self) -> [u8; 32] {
        self.0.public_key().as_ref().try_into().unwrap()
    }

    // As CI writes latest.json.sig: base64 of the raw signature, with a newline.
    fn sign(&self, body: &[u8]) -> Vec<u8> {
        format!("{}\n", STANDARD.encode(self.0.sign(body).as_ref())).into_bytes()
    }
}

fn manifest(version: &str, url: &str, asset: &[u8]) -> Vec<u8> {
    serde_json::json!({
        "version": version,
        "release_page": PAGE,
        "platforms": {
            PLATFORM_KEY: {
                "url": url,
                "sha256": hex(&Sha256::digest(asset)),
                "size": asset.len(),
            },
        },
    })
    .to_string()
    .into_bytes()
}

// A port on this machine and its address.
async fn listen() -> (tokio::net::TcpListener, String) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    (listener, root)
}

// Serves `latest.json`, its `.sig` and `asset` from `listener`.
fn serve_on(listener: tokio::net::TcpListener, body: Vec<u8>, signature: Vec<u8>, asset: Vec<u8>) {
    let app = Router::new()
        .route("/latest.json", get(move || async move { body }))
        .route("/latest.json.sig", get(move || async move { signature }))
        .route("/asset", get(move || async move { asset }))
        .route("/missing", get(|| async { StatusCode::NOT_FOUND }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
}

async fn serve(body: Vec<u8>, signature: Vec<u8>, asset: Vec<u8>) -> String {
    let (listener, root) = listen().await;
    serve_on(listener, body, signature, asset);
    root
}

fn updater(root: &str, key: [u8; 32], current: &str, install: Install) -> Updater {
    Updater::with(UpdateConfig {
        manifest_url: format!("{root}/latest.json"),
        public_key: key,
        current: Version::parse(current).unwrap(),
        platform: Some(PLATFORM_KEY),
        install,
    })
}

// A signed release at `version` whose asset is `served`, its manifest describing `described`.
async fn serve_release(key: &TestKey, version: &str, described: &[u8], served: &[u8]) -> String {
    let (listener, root) = listen().await;
    let body = manifest(version, &format!("{root}/asset"), described);
    let signature = key.sign(&body);
    serve_on(listener, body, signature, served.to_vec());
    root
}

#[test]
fn the_release_key_is_the_published_ed25519_key() {
    let der = STANDARD.decode(PUBLIC_KEY).unwrap();
    assert_eq!(der.len(), 44);
    assert_eq!(release_key().as_slice(), &der[12..]);
}

// Made as CI makes them, with a throwaway key: `openssl pkey -pubout -outform DER | base64`,
// then `openssl pkeyutl -sign -rawin` over the manifest and `base64 -w0`.
const OPENSSL_KEY: &str = "MCowBQYDK2VwAyEATWndzXN8bU129EHy0sMLXiuQSb9XNYHHJly4D5XuYT8=";
const OPENSSL_MANIFEST: &str = "{\"version\":\"9.9.9\",\"release_page\":\
    \"https://github.com/o/r/releases/tag/v9.9.9\",\"platforms\":{}}\n";
const OPENSSL_SIGNATURE: &str =
    "jjEeva+e/ew2MoRTcv4veIvYuydWVhhRPin9S1A5QMYBuBv6gzmfiNVWEmQtliPlMLfbHVAOsh41oGdyNFzBAg==";

#[test]
fn a_manifest_signed_by_openssl_as_ci_signs_reads() {
    let key = spki_key(OPENSSL_KEY).unwrap();
    let read = verified(
        OPENSSL_MANIFEST.as_bytes(),
        OPENSSL_SIGNATURE.as_bytes(),
        &key,
    )
    .unwrap();
    assert_eq!(read.version, "9.9.9");
    let refused = verified(
        OPENSSL_MANIFEST.replace("9.9.9", "9.9.8").as_bytes(),
        OPENSSL_SIGNATURE.as_bytes(),
        &key,
    );
    assert!(matches!(refused, Err(UpdateError::Untrusted)));
}

#[test]
fn a_key_that_isnt_an_ed25519_spki_is_refused() {
    for bad in [
        "",
        "not base64!",
        "MCowBQYDK2VwAyEA",
        &STANDARD.encode([0u8; 44]),
    ] {
        assert_eq!(spki_key(bad), None, "{bad}");
    }
}

#[test]
fn the_version_is_the_apps_without_its_build_number() {
    let version = Version::parse(APP_VERSION).unwrap();
    assert!(version.build.is_empty());
    assert!(!APP_VERSION.contains('+'));
}

#[test]
fn a_manifest_signed_with_the_key_reads() {
    let key = TestKey::new();
    let body = manifest("1.3.0", "https://example.com/a", b"app");
    let read = verified(&body, &key.sign(&body), &key.public()).unwrap();
    assert_eq!(read.version, "1.3.0");
    assert_eq!(read.release_page, PAGE);
    assert_eq!(read.platforms[PLATFORM_KEY].size, 3);
}

#[test]
fn a_manifest_signed_with_another_key_is_refused() {
    let key = TestKey::new();
    let other = TestKey::new();
    let body = manifest("1.3.0", "https://example.com/a", b"app");
    let refused = verified(&body, &other.sign(&body), &key.public()).unwrap_err();
    assert!(matches!(refused, UpdateError::Untrusted));
}

#[test]
fn a_manifest_changed_after_signing_is_refused() {
    let key = TestKey::new();
    let body = manifest("1.3.0", "https://example.com/a", b"app");
    let signature = key.sign(&body);
    let tampered = String::from_utf8(body).unwrap().replace("1.3.0", "9.3.0");
    let refused = verified(tampered.as_bytes(), &signature, &key.public()).unwrap_err();
    assert!(matches!(refused, UpdateError::Untrusted));
}

#[test]
fn a_signature_that_isnt_base64_is_refused() {
    let key = TestKey::new();
    let body = manifest("1.3.0", "https://example.com/a", b"app");
    let refused = verified(&body, b"not a signature!", &key.public()).unwrap_err();
    assert!(matches!(refused, UpdateError::Untrusted));
}

#[test]
fn a_signed_body_that_isnt_a_manifest_is_unreadable() {
    let key = TestKey::new();
    let body = b"{\"version\": 3}".to_vec();
    let refused = verified(&body, &key.sign(&body), &key.public()).unwrap_err();
    assert!(matches!(refused, UpdateError::Unreadable));
}

#[tokio::test]
async fn only_a_newer_version_is_offered() {
    let key = TestKey::new();
    let root = serve_release(&key, "1.3.0", b"app", b"app").await;
    let dir = tempfile::tempdir().unwrap();
    let install = Install::Setup(dir.path().to_owned());
    for (current, offered) in [("1.2.9", true), ("1.3.0", false), ("1.3.1", false)] {
        let found = updater(&root, key.public(), current, install.clone())
            .check()
            .await
            .unwrap();
        assert_eq!(found.is_some(), offered, "from {current}");
    }
    let offer = updater(&root, key.public(), "1.2.9", install)
        .check()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        offer,
        Offer {
            version: "1.3.0".to_owned(),
            release_page: PAGE.to_owned(),
            installs_here: true,
        }
    );
}

#[tokio::test]
async fn a_copy_installed_by_hand_is_only_told() {
    let key = TestKey::new();
    let root = serve_release(&key, "1.3.0", b"app", b"app").await;
    let updater = updater(&root, key.public(), "1.2.0", Install::ByHand);
    let offer = updater.check().await.unwrap().unwrap();
    assert!(!offer.installs_here);
    assert!(matches!(
        updater.download().await.unwrap_err(),
        UpdateError::NothingReady
    ));
}

#[tokio::test]
async fn a_platform_the_release_lacks_is_only_told() {
    let key = TestKey::new();
    let root = serve_release(&key, "1.3.0", b"app", b"app").await;
    let dir = tempfile::tempdir().unwrap();
    let mut updater = updater(
        &root,
        key.public(),
        "1.2.0",
        Install::Setup(dir.path().to_owned()),
    );
    updater.config.platform = Some("windows-x86_64");
    assert!(!updater.check().await.unwrap().unwrap().installs_here);
}

#[tokio::test]
async fn a_verified_download_waits_beside_its_target() {
    let key = TestKey::new();
    let asset = b"#!/bin/sh\necho new\n".repeat(1000);
    let root = serve_release(&key, "1.3.0", &asset, &asset).await;
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("CortexMD.AppImage");
    std::fs::write(&target, b"old").unwrap();
    let updater = updater(
        &root,
        key.public(),
        "1.2.0",
        Install::AppImage(target.clone()),
    );
    // A download from a version since replaced is cleared.
    let stale = dir.path().join(format!("{STAGE_PREFIX}1.1.0.AppImage"));
    std::fs::write(&stale, b"stale").unwrap();
    assert!(updater.check().await.unwrap().unwrap().installs_here);
    updater.download().await.unwrap();
    let staged = updater.staged().unwrap();
    assert_eq!(staged.parent(), Some(dir.path()));
    assert_eq!(std::fs::read(&staged).unwrap(), asset);
    assert!(!stale.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&staged).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    // Restarting puts it over the AppImage, leaving nothing beside it.
    updater.replace(&target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), asset);
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1);
    assert!(matches!(
        updater.staged().unwrap_err(),
        UpdateError::NothingReady
    ));
}

// The asset served differs from the manifest's in each case.
#[tokio::test]
async fn a_damaged_download_is_refused_and_removed() {
    let key = TestKey::new();
    let described = b"the real app".to_vec();
    let mut flipped = described.clone();
    flipped[0] ^= 1;
    for served in [
        flipped,
        b"the real ap".to_vec(),
        b"the real app plus more".to_vec(),
    ] {
        let root = serve_release(&key, "1.3.0", &described, &served).await;
        let dir = tempfile::tempdir().unwrap();
        let updater = updater(
            &root,
            key.public(),
            "1.2.0",
            Install::Setup(dir.path().to_owned()),
        );
        updater.check().await.unwrap();
        let refused = updater.download().await.unwrap_err();
        assert!(matches!(refused, UpdateError::Damaged), "{served:?}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(updater.staged().is_err());
    }
}

#[tokio::test]
async fn a_manifest_signed_with_another_key_offers_nothing() {
    let key = TestKey::new();
    let root = serve_release(&TestKey::new(), "1.3.0", b"app", b"app").await;
    let refused = updater(&root, key.public(), "1.2.0", Install::ByHand)
        .check()
        .await
        .unwrap_err();
    assert!(matches!(refused, UpdateError::Untrusted));
}

#[tokio::test]
async fn a_missing_manifest_is_unreadable() {
    let root = serve(Vec::new(), Vec::new(), Vec::new()).await;
    let mut updater = updater(&root, TestKey::new().public(), "1.2.0", Install::ByHand);
    updater.config.manifest_url = format!("{root}/missing");
    assert!(matches!(
        updater.check().await.unwrap_err(),
        UpdateError::Unreadable
    ));
}

#[tokio::test]
async fn a_manifest_over_its_limit_is_unreadable() {
    let key = TestKey::new();
    let body = vec![b' '; MANIFEST_LIMIT as usize + 1];
    let signature = key.sign(&body);
    let root = serve(body, signature, Vec::new()).await;
    let refused = updater(&root, key.public(), "1.2.0", Install::ByHand)
        .check()
        .await
        .unwrap_err();
    assert!(matches!(refused, UpdateError::Unreadable));
}

#[tokio::test]
async fn no_server_is_offline() {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let refused = updater(&root, TestKey::new().public(), "1.2.0", Install::ByHand)
        .check()
        .await
        .unwrap_err();
    assert!(matches!(refused, UpdateError::Offline));
}
