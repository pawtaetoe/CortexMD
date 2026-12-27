// Sync over the real routes and a real socket, with `cortex-sync-client` (docs/02 §4).

mod common;

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{ADMIN, TestServer, idle_worker, json};
use cortex_sync_client::HttpTransport;
use serde_json::Value;
use vault_core::{
    ActorKind, Manifest, ManifestEntry, RevHash, SyncDevice, SyncReport, SyncTransport,
    TextExtractor, Vault, VaultPath, sync_once,
};

struct Device {
    id: &'static str,
    vault: Vault,
    _dir: tempfile::TempDir,
}

impl Device {
    fn new(id: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut cache = dir.path().as_os_str().to_owned();
        cache.push("-index");
        let vault =
            Vault::open_with(dir.path(), TextExtractor::Disabled, Path::new(&cache)).unwrap();
        Self {
            id,
            vault,
            _dir: dir,
        }
    }

    fn sync(&mut self, transport: &HttpTransport) -> SyncReport {
        let device = SyncDevice {
            device_id: self.id,
            user: ADMIN,
        };
        sync_once(&mut self.vault, transport, device).unwrap()
    }

    fn put(&mut self, at: &str, body: &str) {
        let path = VaultPath::parse(at).unwrap();
        let current = self.vault.read(&path).ok().map(|(_, rev)| rev);
        let actor = vault_core::Actor::new(ADMIN, ActorKind::Human);
        self.vault
            .save(&path, body.as_bytes(), current.as_ref(), &actor)
            .unwrap();
    }

    fn text(&self, at: &str) -> String {
        let (bytes, _) = self.vault.read(&VaultPath::parse(at).unwrap()).unwrap();
        String::from_utf8(bytes).unwrap()
    }
}

// The server on a loopback port, in its own runtime, so the blocking client runs here.
struct Running {
    runtime: tokio::runtime::Runtime,
    server: TestServer,
    address: String,
}

impl Running {
    fn start() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (server, address) = runtime.block_on(async {
            let server = TestServer::start(&[], idle_worker()).await;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(axum::serve(listener, server.app.clone()).into_future());
            (server, address)
        });
        Self {
            runtime,
            server,
            address,
        }
    }

    fn transport(&self, device: &str) -> HttpTransport {
        let token = self
            .runtime
            .block_on(self.server.paired_token(ADMIN, device));
        HttpTransport::new(&self.address, &self.server.admin.vault_id, &token).unwrap()
    }

    // Closes the server's vault, gives its folder to `work`, and serves it again with its index
    // in `index`.
    fn while_closed(&self, index: &Path, work: impl FnOnce(&Path) + Send + 'static) {
        let index = index.to_owned();
        let vault_id = &self.server.admin.vault_id;
        let hosted = self.server.vaults.get(vault_id).unwrap();
        let reopened = hosted.service.run(move |vault| {
            let open = |root: &Path, cache: &Path| {
                Vault::open_with(root, TextExtractor::Disabled, cache).unwrap()
            };
            let root = vault.root().to_path_buf();
            let spare = tempfile::tempdir().unwrap();
            let [aside, cache] = ["aside", "cache"].map(|name| spare.path().join(name));
            std::fs::create_dir(&aside).unwrap();
            drop(std::mem::replace(vault, open(&aside, &cache)));
            work(&root);
            *vault = open(&root, &index);
            vault.serve_sync().unwrap();
        });
        self.runtime.block_on(reopened).unwrap();
    }

    // The status and JSON of a manifest request with `asks` in its query, as `token`.
    fn manifest(&self, token: &str, asks: &str) -> (StatusCode, Value) {
        let vault_id = &self.server.admin.vault_id;
        let uri = format!("/api/v1/vaults/{vault_id}/sync/manifest?{asks}");
        self.runtime.block_on(async {
            let response = self.server.get(&uri, Some(token)).await;
            (response.status(), json(response).await)
        })
    }
}

#[test]
fn two_devices_sync_edits_merges_conflicts_and_moves_through_the_routes() {
    let running = Running::start();
    let (one, two) = (running.transport("one"), running.transport("two"));
    let (mut a, mut b) = (Device::new("one"), Device::new("two"));
    running.runtime.block_on(running.server.write(
        "from-server.md",
        b"# Server\n",
        ActorKind::Human,
    ));
    a.put("inbox.md", "# Inbox\n- one\n");
    a.put(".attachments/abc123.png", "png bytes");

    let report = a.sync(&one);
    assert!(report.full);
    assert_eq!(report.pulled, ["from-server.md"]);
    b.sync(&two);
    assert_eq!(b.text("inbox.md"), "# Inbox\n- one\n");
    assert_eq!(b.text(".attachments/abc123.png"), "png bytes");

    // Concurrent appends merge on the server; the merged file comes back.
    a.put("inbox.md", "# Inbox\n- one\n- from a\n");
    b.put("inbox.md", "# Inbox\n- one\n- from b\n");
    a.sync(&one);
    let report = b.sync(&two);
    assert_eq!(report.merged, ["inbox.md"]);
    assert_eq!(b.text("inbox.md"), "# Inbox\n- one\n- from a\n- from b\n");

    // Overlapping edits keep the server's version and a conflict copy.
    a.sync(&one);
    a.put("inbox.md", "# Mine\n- one\n- from a\n- from b\n");
    b.put("inbox.md", "# Theirs\n- one\n- from a\n- from b\n");
    a.sync(&one);
    let report = b.sync(&two);
    assert_eq!(report.conflict_copies, ["inbox.conflict-two.md"]);

    // A move is sent before files, and the other device follows it.
    let rev = a
        .vault
        .read(&VaultPath::parse("from-server.md").unwrap())
        .unwrap()
        .1;
    let actor = vault_core::Actor::new(ADMIN, ActorKind::Human);
    a.vault
        .move_note(
            &VaultPath::parse("from-server.md").unwrap(),
            &VaultPath::parse("moved.md").unwrap(),
            &rev,
            &actor,
        )
        .unwrap();
    a.sync(&one);
    let report = b.sync(&two);
    assert_eq!(
        report.moved_here,
        [("from-server.md".to_owned(), "moved.md".to_owned())],
    );
    for _ in 0..3 {
        a.sync(&one);
        b.sync(&two);
    }
    assert!(a.sync(&one).is_quiet() && b.sync(&two).is_quiet());
    for path in [
        "inbox.md",
        "inbox.conflict-two.md",
        "moved.md",
        ".attachments/abc123.png",
    ] {
        assert_eq!(a.text(path), b.text(path), "{path}");
    }
}

// Apps up to 0.5.1 don't ask, and stop syncing at such a move.
#[test]
fn a_rename_in_case_is_told_as_a_move_only_to_an_app_that_asks() {
    let running = Running::start();
    let (one, two) = (running.transport("one"), running.transport("two"));
    let (mut a, mut b) = (Device::new("one"), Device::new("two"));
    a.put("plan.md", "# Plan\n");
    a.put("old.md", "# Old\n");
    a.sync(&one);
    b.sync(&two);
    let since = one.manifest(0, None, &[]).unwrap().seq;
    let actor = vault_core::Actor::new(ADMIN, ActorKind::Human);
    let renames = [("plan.md", "Plan.md"), ("old.md", "new.md")];
    for (from, to) in renames.map(|(from, to)| {
        let parse = |at| VaultPath::parse(at).unwrap();
        (parse(from), parse(to))
    }) {
        let (_, rev) = a.vault.read(&from).unwrap();
        a.vault.move_note(&from, &to, &rev, &actor).unwrap();
    }
    a.sync(&one);

    let runtime = &running.runtime;
    let server = &running.server;
    let token = runtime.block_on(server.paired_token(ADMIN, "phone"));
    let vault_id = &server.admin.vault_id;
    let told = |asks: &str| {
        let request = Request::get(format!(
            "/api/v1/vaults/{vault_id}/sync/manifest?since={since}{asks}"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
        let response = runtime.block_on(server.send(request));
        assert_eq!(response.status(), StatusCode::OK);
        let manifest: Manifest = serde_json::from_value(runtime.block_on(json(response))).unwrap();
        // The rename in case is in the entries either way, as a delete and a create.
        for (at, deleted) in [("plan.md", true), ("Plan.md", false)] {
            let named = |entry: &&ManifestEntry| entry.path == at;
            let entry = manifest.entries.iter().find(named).unwrap();
            assert_eq!(entry.deleted, deleted, "{at}");
        }
        let moves = manifest.moves.into_iter();
        moves.map(|moved| moved.to).collect::<Vec<_>>()
    };
    assert_eq!(told(""), ["new.md"]);
    assert_eq!(told("&case_moves=0"), ["new.md"]);
    assert_eq!(told("&case_moves=1"), ["Plan.md", "new.md"]);

    let moved = renames.map(|(from, to)| (from.to_owned(), to.to_owned()));
    assert_eq!(b.sync(&two).moved_here, moved);
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => std::fs::copy(entry.path(), target).map(drop).unwrap(),
        }
    }
}

// The phone changes the page twice after the restore, so the log is past all the laptop knows.
#[test]
fn an_edit_a_restored_server_lost_is_kept_over_http() {
    let home = tempfile::tempdir().unwrap();
    let index = home.path().join("index");
    let backup = home.path().join("backup");
    let running = Running::start();
    let (one, two) = (running.transport("one"), running.transport("two"));
    let (mut laptop, mut phone) = (Device::new("one"), Device::new("two"));
    laptop.put("plan.md", "v1\n");
    laptop.sync(&one);
    phone.sync(&two);
    let to = backup.clone();
    running.while_closed(&index, move |root| copy_folder(root, &to));
    laptop.put("plan.md", "from the laptop\n");
    for _ in 0..2 {
        assert!(!laptop.sync(&one).went_back);
    }

    running.while_closed(&index, move |root| {
        std::fs::remove_dir_all(root).unwrap();
        copy_folder(&backup, root);
    });
    for text in ["from the phone\n", "from the phone again\n"] {
        phone.put("plan.md", text);
        assert!(!phone.sync(&two).went_back);
    }
    let report = laptop.sync(&one);
    assert!(report.went_back);
    assert_eq!(report.conflict_copies, ["plan.conflict-one.md"]);
    assert_eq!(laptop.text("plan.md"), "from the phone again\n");
    assert_eq!(laptop.text("plan.conflict-one.md"), "from the laptop\n");
}

// The answer to an app up to 0.5.1, which doesn't ask, is the one it always got.
#[test]
fn a_manifest_tells_of_a_lost_version_only_to_an_app_that_asks_and_nothing_of_its_row() {
    const CHANGES: usize = 40;
    let running = Running::start();
    let write = |at: &str, text: &str| {
        let text = text.as_bytes();
        let written = running.server.write(at, text, ActorKind::Human);
        running.runtime.block_on(written)
    };
    let first = write("plan.md", "change 0\n");
    for n in 1..=CHANGES {
        write("plan.md", &format!("change {n}\n"));
    }
    let token = running.server.paired_token(ADMIN, "phone");
    let token = running.runtime.block_on(token);
    let (_, all) = running.manifest(&token, "since=0");
    let last = all["seq"].as_i64().unwrap();
    let (since, first_seq) = (last - 5, last - i64::try_from(CHANGES).unwrap());
    let other = RevHash::of(b"never here");

    for since in [0, since] {
        let (status, unasked) = running.manifest(&token, &format!("since={since}"));
        assert_eq!(status, StatusCode::OK);
        assert!(unasked.get("base_lost").is_none());
        let kept = format!("{first_seq}-{}", first.as_str());
        let asked = |newest: &str| {
            let (status, body) =
                running.manifest(&token, &format!("since={since}&newest={newest}"));
            assert_eq!(status, StatusCode::OK);
            body
        };
        // Replaced long since, but in the log.
        assert_eq!(asked(&kept), unasked);
        // Lost, whichever row is there now: the same answer and one flag, however long the log.
        let mut told = unasked.clone();
        told["base_lost"] = true.into();
        for seq in [first_seq, first_seq + 7, last, last + 1] {
            let lost = format!("{seq}-{}", other.as_str());
            assert_eq!(asked(&lost), told, "{seq}");
            assert_eq!(asked(&format!("{kept}.{lost}")), told, "{seq}");
        }
    }
    for malformed in ["", "1", "1-short", "x-y"] {
        let (status, _) = running.manifest(&token, &format!("since=0&newest={malformed}"));
        assert_eq!(status, StatusCode::BAD_REQUEST, "{malformed}");
    }
}

#[test]
fn a_push_must_match_its_checksum_and_stays_in_its_users_vault() {
    let running = Running::start();
    let runtime = &running.runtime;
    let server = &running.server;
    let token = runtime.block_on(server.paired_token(ADMIN, "phone"));
    let vault_id = &server.admin.vault_id;
    let put = |vault: &str, sha: &str| {
        Request::put(format!("/api/v1/vaults/{vault}/sync/file?path=a.md"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header("x-content-sha256", sha)
            .body(Body::from("hello\n"))
            .unwrap()
    };
    let wrong = RevHash::of(b"something else");
    let response = runtime.block_on(server.send(put(vault_id, wrong.as_str())));
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let right = RevHash::of(b"hello\n");
    let response = runtime.block_on(server.send(put("ffffffffffffffff", right.as_str())));
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // Nothing was kept from either, and no upload is left behind.
    let root = &server.vaults.get(vault_id).unwrap().root;
    assert!(!root.join("a.md").exists());
    let uploads = vault_core::sync_upload_dir(root);
    assert!(std::fs::read_dir(&uploads).map_or(true, |mut dir| dir.next().is_none()));

    let response = runtime.block_on(server.send(put(vault_id, right.as_str())));
    assert_eq!(response.status(), StatusCode::OK);
    let reply = runtime.block_on(json(response));
    assert_eq!(reply["hash"], right.as_str());
    assert_eq!(reply["merged"], false);
}

#[test]
fn conflicts_and_stale_cursors_answer_409_and_410() {
    let running = Running::start();
    let runtime = &running.runtime;
    let server = &running.server;
    let token = runtime.block_on(server.paired_token(ADMIN, "phone"));
    let vault_id = &server.admin.vault_id;
    runtime.block_on(server.write("a.md", b"server\n", ActorKind::Human));
    let bearer = format!("Bearer {token}");
    let mine = RevHash::of(b"mine\n");
    let conflict = Request::put(format!("/api/v1/vaults/{vault_id}/sync/file?path=a.md"))
        .header(header::AUTHORIZATION, &bearer)
        .header("x-content-sha256", mine.as_str())
        .body(Body::from("mine\n"))
        .unwrap();
    let response = runtime.block_on(server.send(conflict));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = runtime.block_on(json(response));
    assert_eq!(body["code"], "CONFLICT");
    assert_eq!(body["current_hash"], RevHash::of(b"server\n").as_str());

    let stale = Request::get(format!(
        "/api/v1/vaults/{vault_id}/sync/manifest?since=1&epoch=another"
    ))
    .header(header::AUTHORIZATION, &bearer)
    .body(Body::empty())
    .unwrap();
    let response = runtime.block_on(server.send(stale));
    assert_eq!(response.status(), StatusCode::GONE);
    assert_eq!(runtime.block_on(json(response))["code"], "RESYNC_REQUIRED");
}
