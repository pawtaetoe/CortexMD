// Sync over the real routes and a real socket, with `cortex-sync-client` (docs/02 §4).

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{ADMIN, TestServer, bytes, idle_worker, json};
use cortex_server::db::ServerDb;
use cortex_sync_client::HttpTransport;
use rusqlite::Connection;
use serde_json::{Value, json};
use vault_core::{
    ActorKind, Manifest, ManifestEntry, RevHash, SyncDevice, SyncReport, SyncTransport,
    TextExtractor, Vault, VaultPath, sync_once,
};

const MEMBER: &str = "bob";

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

    fn pages(&self) -> BTreeSet<String> {
        let pages = self.vault.notes().unwrap().into_iter();
        pages.map(|page| page.path).collect()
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
        Self::start_with(&[])
    }

    // `start`, with users `extra` beside the admin.
    fn start_with(extra: &[&str]) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (server, address) = runtime.block_on(async {
            let server = TestServer::start(extra, idle_worker()).await;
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

// A space of the admin's, which `MEMBER` joins late.
struct Space {
    running: Running,
    vault_id: String,
    owner: String,
    member: String,
}

impl Space {
    fn new() -> Self {
        let running = Running::start_with(&[MEMBER]);
        let (server, runtime) = (&running.server, &running.runtime);
        let owner = runtime.block_on(server.paired_token(ADMIN, "Laptop"));
        let member = runtime.block_on(server.paired_token(MEMBER, "Phone"));
        let made = runtime.block_on(async {
            let named = json!({ "name": "Team" });
            let spaces = "/api/v1/spaces";
            json(
                server
                    .call(Method::POST, spaces, Some(&owner), Some(named))
                    .await,
            )
            .await
        });
        let vault_id = made["vaultId"].as_str().unwrap().to_owned();
        let space = Self {
            running,
            vault_id,
            owner,
            member,
        };
        space.shift_joined(ADMIN, -100);
        space
    }

    fn root(&self) -> std::path::PathBuf {
        let host = &self.running.server.vaults;
        let vault = self
            .running
            .runtime
            .block_on(host.get_or_open(&self.vault_id));
        vault.unwrap().root.clone()
    }

    // The space's `state.db`, with its log.
    fn log(&self) -> Connection {
        Connection::open(self.root().join(".cortex/state.db")).unwrap()
    }

    fn shift_joined(&self, user: &str, secs: i64) {
        let server = &self.running.server;
        let user = server.directory.user(user).unwrap();
        let db = ServerDb::open(&server.data.server_db()).unwrap();
        let changed = db.conn().execute(
            "UPDATE members SET added_at = added_at + ?1 WHERE user_id = ?2",
            [secs, user.id],
        );
        assert_eq!(changed.unwrap(), 1);
    }

    fn as_owner(&self, method: Method, at: &str, body: Option<Value>) {
        let uri = format!("/api/v1/vaults/{}/{at}", self.vault_id);
        let call = self
            .running
            .server
            .call(method, &uri, Some(&self.owner), body);
        assert!(self.running.runtime.block_on(call).status().is_success());
    }

    // Every change so far is from before `MEMBER` joins, and every later one from after.
    fn joins(&self) {
        let older = "UPDATE changes SET committed_at = committed_at - 10";
        self.log().execute(older, []).unwrap();
        let member = json!({ "user": MEMBER, "role": "editor" });
        self.as_owner(Method::POST, "members", Some(member));
        self.shift_joined(MEMBER, -5);
    }

    fn leaves(&self) {
        self.as_owner(Method::DELETE, &format!("members/{MEMBER}"), None);
    }

    fn transport(&self, token: &str) -> HttpTransport {
        HttpTransport::new(&self.running.address, &self.vault_id, token).unwrap()
    }

    // The owner writes, deletes and moves pages from another device.
    fn write(&self, at: &str, text: &str) {
        let (owner, path) = (self.transport(&self.owner), VaultPath::parse(at).unwrap());
        let base = owner.get_file(&path).ok().map(|file| file.hash);
        owner
            .put_file(&path, text.as_bytes(), base.as_ref())
            .unwrap();
    }

    fn delete(&self, at: &str) {
        let (owner, path) = (self.transport(&self.owner), VaultPath::parse(at).unwrap());
        let base = owner.get_file(&path).unwrap().hash;
        owner.delete_file(&path, &base).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        let [from, to] = [from, to].map(|at| VaultPath::parse(at).unwrap());
        self.transport(&self.owner).move_file(&from, &to).unwrap();
    }

    // The status and body of a manifest request with `asks` in its query, as `token`.
    fn ask(&self, token: &str, asks: &str) -> (StatusCode, String) {
        let uri = format!("/api/v1/vaults/{}/sync/manifest?{asks}", self.vault_id);
        self.running.runtime.block_on(async {
            let response = self.running.server.get(&uri, Some(token)).await;
            let status = response.status();
            (status, String::from_utf8(bytes(response).await).unwrap())
        })
    }

    fn full(&self, token: &str) -> Manifest {
        let (status, body) = self.ask(token, "since=0");
        assert_eq!(status, StatusCode::OK);
        serde_json::from_str(&body).unwrap()
    }

    // Syncs `MEMBER`'s `device`, expecting it to resync or not.
    fn sync(&self, device: &mut Device, resyncs: bool) -> SyncReport {
        let report = device.sync(&self.transport(&self.member));
        assert_eq!(report.full, resyncs, "{report:?}");
        assert!(!report.went_back, "{report:?}");
        assert!(
            report.held.is_empty() && report.failed.is_empty(),
            "{report:?}"
        );
        report
    }

    // `device` has just what the server has, and its next rounds change nothing nor resync.
    fn assert_settled(&self, device: &mut Device) {
        for _ in 0..3 {
            assert!(self.sync(device, false).is_quiet());
        }
        let live = self.full(&self.owner).entries;
        let live: BTreeSet<String> = live
            .into_iter()
            .filter(|entry| !entry.deleted)
            .map(|entry| entry.path)
            .collect();
        assert_eq!(device.pages(), live);
    }
}

fn names(manifest: &Manifest) -> Vec<(&str, bool)> {
    let entries = manifest.entries.iter();
    entries.map(|entry| (&*entry.path, entry.deleted)).collect()
}

#[test]
fn a_late_member_never_hears_the_names_of_pages_gone_before_they_joined() {
    let space = Space::new();
    space.write("keep.md", "kept\n"); // Row 1.
    space.write("gone.md", "gone\n"); // Row 2.
    space.delete("gone.md"); // Row 3.
    space.write("old.md", "moved\n"); // Row 4.
    space.rename("old.md", "new.md"); // Rows 5 and 6, the new name first.
    space.write("last.md", "last\n"); // Row 7.
    space.joins();

    let all = space.full(&space.owner);
    let told = [
        ("keep.md", false),
        ("gone.md", true),
        ("new.md", false),
        ("old.md", true),
        ("last.md", false),
    ];
    assert_eq!(names(&all), told);
    let seen = space.full(&space.member);
    let live = [("keep.md", false), ("new.md", false), ("last.md", false)];
    assert_eq!(names(&seen), live);
    assert_eq!((seen.seq, &seen.epoch), (7, &all.epoch));

    for asks in ["", "&case_moves=1"] {
        for since in -1..=8 {
            let (status, body) = space.ask(&space.member, &format!("since={since}{asks}"));
            let expected = match since {
                // Past the log's end at 8, as for anyone.
                1..=5 | 8 => StatusCode::GONE,
                _ => StatusCode::OK,
            };
            assert_eq!(status, expected, "{since}");
            for name in ["gone.md", "old.md"] {
                assert!(!body.contains(name), "{since}: {body}");
            }
        }
        let (status, body) = space.ask(&space.owner, &format!("since=1{asks}"));
        assert_eq!(status, StatusCode::OK);
        let changes: Manifest = serde_json::from_str(&body).unwrap();
        assert_eq!(names(&changes), told[1..]);
        assert_eq!(changes.moves[0].from, "old.md");
    }
}

#[test]
fn a_page_deleted_in_the_second_a_member_joined_is_hidden_and_one_after_it_told() {
    let space = Space::new();
    space.write("keep.md", "kept\n");
    space.write("gone.md", "gone\n");
    space.joins();
    space.delete("gone.md");
    let server = &space.running.server;
    let member = server.directory.user(MEMBER).unwrap();
    let joined = server.directory.joined(&member, &space.vault_id);
    let joined = joined.unwrap().unwrap();

    let kept = ("keep.md", false);
    let gone = ("gone.md", true);
    for (after, told) in [
        (-1, vec![kept]),
        (0, vec![kept]),
        (1, vec![kept, gone]),
        (2, vec![kept, gone]),
    ] {
        space
            .log()
            .execute(
                "UPDATE changes SET committed_at = ?1 WHERE deleted = 1",
                [joined + after],
            )
            .unwrap();
        assert_eq!(names(&space.full(&space.member)), told, "{after}");
        let (status, body) = space.ask(&space.member, "since=2");
        let is_told = told.contains(&gone);
        assert_eq!(status == StatusCode::OK, is_told, "{after}");
        assert_eq!(body.contains("gone.md"), is_told, "{after}");
    }
}

// Apps ask again for the row at their cursor, here one from before they joined.
#[test]
fn a_new_member_of_a_quiet_space_resyncs_only_once() {
    for last_is_a_deletion in [false, true] {
        let space = Space::new();
        space.write("gone.md", "gone\n");
        space.write("keep.md", "kept\n");
        if last_is_a_deletion {
            space.delete("gone.md");
        }
        space.joins();
        let mut phone = Device::new("phone");
        let report = space.sync(&mut phone, true);
        assert!(report.pulled.contains(&"keep.md".to_owned()));
        space.assert_settled(&mut phone);

        // Deletions from then on arrive as before.
        space.delete("keep.md");
        assert_eq!(space.sync(&mut phone, false).removed, ["keep.md"]);
        space.assert_settled(&mut phone);
    }
}

// As left by a server from before it hid such names, which answered a member like the owner.
#[test]
fn a_device_whose_cursor_is_at_a_deletion_from_before_joining_resyncs_only_once() {
    let space = Space::new();
    space.write("keep.md", "kept\n");
    space.write("gone.md", "gone\n");
    space.delete("gone.md");
    space.joins();
    let mut phone = Device::new("phone");
    assert!(phone.sync(&space.transport(&space.owner)).full);

    // Refused only as the phone asks for the deletion's row again.
    assert!(space.sync(&mut phone, true).is_quiet());
    space.assert_settled(&mut phone);
}

#[test]
fn a_member_back_with_an_old_copy_loses_no_edit_and_resyncs_once() {
    let space = Space::new();
    for page in ["keep.md", "gone.md", "edited.md", "old.md", "retitled.md"] {
        space.write(page, &format!("{page}\n"));
    }
    space.joins();
    let mut phone = Device::new("phone");
    space.sync(&mut phone, true);
    space.assert_settled(&mut phone);

    space.leaves();
    space.delete("gone.md");
    space.delete("edited.md");
    space.rename("old.md", "new.md");
    space.rename("retitled.md", "renamed.md");
    space.write("last.md", "last\n");
    phone.put("edited.md", "edited.md\nunsent\n");
    phone.put("retitled.md", "retitled.md\nunsent\n");
    space.joins();

    let report = space.sync(&mut phone, true);
    assert_eq!(report.removed, ["gone.md", "old.md"]);
    // An unsent edit to a page moved away comes back as a page of its own.
    assert_eq!(report.pushed, ["edited.md", "retitled.md"]);
    assert_eq!(report.pulled, ["last.md", "new.md", "renamed.md"]);
    assert!(report.conflict_copies.is_empty());
    assert_eq!(phone.text("edited.md"), "edited.md\nunsent\n");
    assert_eq!(phone.text("retitled.md"), "retitled.md\nunsent\n");
    assert_eq!(phone.text("new.md"), "old.md\n");
    space.assert_settled(&mut phone);
}

#[test]
fn a_member_back_follows_a_rename_in_case_and_keeps_a_new_page_at_a_hidden_name() {
    let space = Space::new();
    space.write("plan.md", "plan\n");
    space.write("plan/sub.md", "sub\n");
    space.write("plan/gone.md", "gone\n");
    space.write("todo.md", "todo\n");
    space.joins();
    let mut phone = Device::new("phone");
    space.sync(&mut phone, true);

    space.leaves();
    space.write("secret.md", "theirs\n");
    space.delete("secret.md");
    space.delete("plan/gone.md");
    space.rename("plan.md", "Plan.md");
    space.rename("todo.md", "Todo.md");
    phone.put("secret.md", "mine\n");
    phone.put("todo.md", "todo\nunsent\n");
    space.joins();

    let report = space.sync(&mut phone, true);
    for renamed in [("plan.md", "Plan.md"), ("todo.md", "Todo.md")] {
        let renamed = (renamed.0.to_owned(), renamed.1.to_owned());
        assert!(report.moved_here.contains(&renamed), "{report:?}");
    }
    // Under its folder's new name by then.
    assert_eq!(report.removed, ["Plan/gone.md"]);
    assert_eq!(report.pushed, ["Todo.md", "secret.md"]);
    assert!(report.conflict_copies.is_empty());
    assert_eq!(phone.text("secret.md"), "mine\n");
    assert_eq!(phone.text("Plan.md"), "plan\n");
    assert_eq!(phone.text("Todo.md"), "todo\nunsent\n");
    space.assert_settled(&mut phone);
}

// The owner's answers are the ones every member got before.
#[test]
fn a_member_offline_for_long_is_answered_as_before() {
    let space = Space::new();
    space.write("keep.md", "kept\n");
    space.write("old.md", "moved\n");
    space.joins();
    let joined_at = space.full(&space.owner).seq;
    space.rename("old.md", "new.md");
    space.write("gone.md", "gone\n");
    space.delete("gone.md");
    space.rename("keep.md", "Keep.md");
    let last = space.full(&space.owner).seq;
    assert!(last > joined_at + 5);

    let epoch = space.full(&space.owner).epoch;
    for since in std::iter::once(0).chain(joined_at..=last + 1) {
        for asks in ["", "&case_moves=1", &format!("&epoch={epoch}")] {
            let asks = format!("since={since}{asks}");
            let answer = space.ask(&space.member, &asks);
            assert_eq!(answer, space.ask(&space.owner, &asks), "{asks}");
        }
    }
}

#[test]
fn a_transfer_shows_the_new_owner_every_name_and_resyncs_neither() {
    let space = Space::new();
    space.write("keep.md", "kept\n");
    space.write("gone.md", "gone\n");
    space.delete("gone.md");
    space.joins();
    let (mut laptop, mut phone) = (Device::new("laptop"), Device::new("phone"));
    laptop.sync(&space.transport(&space.owner));
    space.sync(&mut phone, true);
    let all = space.ask(&space.owner, "since=0");
    assert_ne!(space.ask(&space.member, "since=0"), all);

    space.as_owner(Method::POST, "transfer", Some(json!({ "user": MEMBER })));
    assert_eq!(space.ask(&space.member, "since=0"), all);
    // There since before the deletion.
    assert_eq!(space.ask(&space.owner, "since=0"), all);
    assert!(!laptop.sync(&space.transport(&space.owner)).full);
    assert!(space.sync(&mut phone, false).is_quiet());
}

// An app up to 0.5.1, going by its requests: exactly its cursor, no `newest` or `case_moves`,
// and the whole vault without an epoch once refused.
#[test]
fn an_older_app_back_in_a_space_is_refused_once_then_goes_on_from_the_full_manifest() {
    let space = Space::new();
    space.write("keep.md", "kept\n");
    space.write("gone.md", "gone\n");
    space.joins();
    let before = space.full(&space.member);
    space.leaves();
    space.delete("gone.md");
    space.joins();

    let since = |seq: i64| format!("since={seq}&epoch={}", before.epoch);
    let (status, body) = space.ask(&space.member, &since(before.seq));
    assert_eq!(status, StatusCode::GONE);
    let refusal: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(refusal["code"], "RESYNC_REQUIRED");
    assert!(!body.contains("gone.md"));

    let (_, body) = space.ask(&space.member, "since=0");
    let fields: Value = serde_json::from_str(&body).unwrap();
    let fields: BTreeSet<&str> = fields
        .as_object()
        .unwrap()
        .keys()
        .map(|key| &**key)
        .collect();
    let known = [
        "entries",
        "epoch",
        "full",
        "min_client_version",
        "moves",
        "seq",
        "server_version",
    ];
    assert_eq!(fields, BTreeSet::from(known));
    let full: Manifest = serde_json::from_str(&body).unwrap();
    assert_eq!(names(&full), [("keep.md", false)]);

    let (status, body) = space.ask(&space.member, &since(full.seq));
    assert_eq!(status, StatusCode::OK);
    let next: Manifest = serde_json::from_str(&body).unwrap();
    assert!(!next.full && next.entries.is_empty() && next.moves.is_empty());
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
