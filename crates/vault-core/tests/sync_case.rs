// Sync of names that differ only in case (docs/02 §4, Renames). To run devices on a folder
// that ignores case on Linux, name one in CASE_INSENSITIVE_DIR:
//   unshare -Urm; mount -t tmpfs -o casefold tmpfs $M; mkdir $M/ci; chattr +F $M/ci

mod sync_common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use sync_common::{Cluster, USER, files, human, open, path, put, rev, sync_over, text};
use vault_core::{
    Base, DirectTransport, Manifest, Pushed, RemoteError, RemoteFile, RevHash, SyncDevice,
    SyncReport, SyncTransport, Vault, VaultError, VaultPath, sync_once,
};

// Pairs in both orders, as paths sync in order and capitals sort first.
const RENAMES: [(&str, &str); 2] = [("plan.md", "Plan.md"), ("Plan.md", "plan.md")];

// `Cluster::new`, with device 0 on a folder that ignores case, where one is named.
fn cluster_with_device_ignoring_case(devices: usize) -> (Cluster, Option<tempfile::TempDir>) {
    let mut cluster = Cluster::new(devices);
    let dir = std::env::var_os("CASE_INSENSITIVE_DIR").map(|root| {
        let dir = tempfile::tempdir_in(root).unwrap();
        cluster.devices[0].vault = open(dir.path());
        dir
    });
    (cluster, dir)
}

fn try_sync(cluster: &mut Cluster, n: usize) -> Result<SyncReport, String> {
    let device = &mut cluster.devices[n];
    let who = SyncDevice {
        device_id: &device.id,
        user: USER,
    };
    let transport = DirectTransport::new(&cluster.server, USER);
    sync_once(&mut device.vault, &transport, who).map_err(|error| error.to_string())
}

fn move_on(vault: &mut Vault, from: &str, to: &str) {
    let current = rev(vault, from);
    vault
        .move_note(&path(from), &path(to), &current, &human())
        .unwrap();
}

fn move_on_server(cluster: &Cluster, from: &str, to: &str) {
    move_on(&mut cluster.server.lock().unwrap(), from, to);
}

// Renames as another app does on the server, found as it next opens the vault.
fn rename_outside_on_server(cluster: &Cluster, renames: &[(&str, &str)]) {
    let mut server = cluster.server.lock().unwrap();
    let root = server.root().to_path_buf();
    for (from, to) in renames {
        fs::rename(root.join(from), root.join(to)).unwrap();
    }
    server.serve_sync().unwrap();
}

fn bin(vault: &mut Vault, at: &str) {
    let current = rev(vault, at);
    vault.bin_page(&path(at), &current, &human()).unwrap();
}

// The server holds exactly `expected`, and every device the same.
fn assert_everywhere(cluster: &Cluster, expected: &[(&str, &str)]) {
    cluster.assert_converged();
    let server = cluster.server_files();
    let held: Vec<(&str, &str)> = server
        .iter()
        .map(|(path, bytes)| (path.as_str(), std::str::from_utf8(bytes).unwrap()))
        .collect();
    assert_eq!(held, expected);
}

#[test]
fn a_case_only_move_on_the_server_reaches_a_device_and_never_stops_sync() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        put(cluster.device(0), from, "# Plan\n");
        cluster.settle();
        move_on_server(&cluster, from, to);
        put(
            &mut cluster.server.lock().unwrap(),
            "theirs.md",
            "# Theirs\n",
        );
        put(cluster.device(0), "mine.md", "# Mine\n");
        let report = try_sync(&mut cluster, 0).unwrap();
        assert_eq!(report.moved_here, [(from.to_owned(), to.to_owned())]);
        assert_eq!(report.pulled, ["theirs.md"]);
        assert_eq!(report.pushed, ["mine.md"]);
        cluster.settle();
        let mut expected = [
            (to, "# Plan\n"),
            ("mine.md", "# Mine\n"),
            ("theirs.md", "# Theirs\n"),
        ];
        expected.sort();
        assert_everywhere(&cluster, &expected);
    }
}

#[test]
fn a_case_only_move_takes_an_edited_sub_page_and_the_views_along() {
    let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan.views.yaml", "views:\n- name: A\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    cluster.settle();
    move_on_server(&cluster, "plan.md", "Plan.md");
    put(cluster.device(0), "plan/step.md", "# Step\nmine\n");
    put(cluster.device(0), "plan/new.md", "# New\n");
    let report = try_sync(&mut cluster, 0).unwrap();
    assert!(report.conflict_copies.is_empty());
    cluster.settle();
    assert_everywhere(
        &cluster,
        &[
            ("Plan.md", "# Plan\n"),
            ("Plan.views.yaml", "views:\n- name: A\n"),
            ("Plan/new.md", "# New\n"),
            ("Plan/step.md", "# Step\nmine\n"),
        ],
    );
}

#[test]
fn a_case_only_move_and_an_edit_on_both_sides_merge() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        put(cluster.device(0), from, "# Plan\na\nb\nc\n");
        cluster.settle();
        move_on_server(&cluster, from, to);
        put(&mut cluster.server.lock().unwrap(), to, "# Plan\nA\nb\nc\n");
        put(cluster.device(0), from, "# Plan\na\nb\nC\n");
        let report = try_sync(&mut cluster, 0).unwrap();
        assert_eq!(report.merged, [to]);
        cluster.settle();
        assert_everywhere(&cluster, &[(to, "# Plan\nA\nb\nC\n")]);
    }
}

#[test]
fn a_case_only_move_followed_by_another_ends_at_the_last_name() {
    for last in ["plan.md", "other.md"] {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        put(cluster.device(0), "plan.md", "# Plan\n");
        put(cluster.device(0), "plan/step.md", "# Step\n");
        cluster.settle();
        move_on_server(&cluster, "plan.md", "Plan.md");
        move_on_server(&cluster, "Plan.md", last);
        put(cluster.device(0), "plan.md", "# Plan\nmine\n");
        cluster.settle();
        let step = last.replace(".md", "/step.md");
        assert_everywhere(
            &cluster,
            &[(last, "# Plan\nmine\n"), (step.as_str(), "# Step\n")],
        );
    }
}

// The sub-page folder moves whole, so a page deleted there mustn't come back with it.
#[test]
fn a_sub_page_deleted_before_a_case_only_move_stays_deleted_unless_edited() {
    for edited in [false, true] {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        put(cluster.device(0), "plan.md", "# Plan\n");
        put(cluster.device(0), "plan/old.md", "# Old\n");
        put(cluster.device(0), "plan/step.md", "# Step\n");
        cluster.settle();
        bin(&mut cluster.server.lock().unwrap(), "plan/old.md");
        move_on_server(&cluster, "plan.md", "Plan.md");
        let mut expected = vec![("Plan.md", "# Plan\n"), ("Plan/step.md", "# Step\n")];
        if edited {
            put(cluster.device(0), "plan/old.md", "# Old\nmine\n");
            expected.insert(1, ("Plan/old.md", "# Old\nmine\n"));
        }
        cluster.settle();
        assert_everywhere(&cluster, &expected);
    }
}

#[test]
fn a_page_another_app_renamed_in_case_on_the_server_survives_every_device() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        put(cluster.device(0), from, "# Plan\n");
        cluster.settle();
        rename_outside_on_server(&cluster, &[(from, to)]);
        cluster.settle();
        assert_everywhere(&cluster, &[(to, "# Plan\n")]);
    }
}

#[test]
fn an_edit_here_follows_a_page_another_app_renamed_in_case_on_the_server() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        put(cluster.device(0), from, "# Plan\n");
        cluster.settle();
        rename_outside_on_server(&cluster, &[(from, to)]);
        put(cluster.device(0), from, "# Plan\nmine\n");
        cluster.settle();
        assert_everywhere(&cluster, &[(to, "# Plan\nmine\n")]);
    }
}

// Page and folder renamed on their own: whatever spelling each has, no text goes.
#[test]
fn a_folder_another_app_renamed_in_case_on_the_server_keeps_its_pages() {
    let renames = [("plan.md", "Plan.md"), ("plan", "Plan")];
    for renamed in [&renames[..], &renames[..1], &renames[1..]] {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        put(cluster.device(0), "plan.md", "# Plan\n");
        put(cluster.device(0), "plan/step.md", "# Step\n");
        cluster.settle();
        rename_outside_on_server(&cluster, renamed);
        let server = cluster.server_files();
        cluster.settle();
        cluster.assert_converged();
        assert_eq!(cluster.server_files(), server);
    }
}

// A full manifest lists no moves.
#[test]
fn a_case_only_move_reaches_an_edited_page_through_a_full_resync() {
    let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    cluster.settle();
    move_on_server(&cluster, "plan.md", "Plan.md");
    let root = cluster.server.lock().unwrap().root().to_path_buf();
    let elsewhere = tempfile::tempdir().unwrap();
    // The server lost its state, so has a new epoch.
    drop(std::mem::replace(
        &mut *cluster.server.lock().unwrap(),
        open(elsewhere.path()),
    ));
    fs::remove_dir_all(root.join(".cortex")).unwrap();
    let mut server = open(&root);
    server.serve_sync().unwrap();
    *cluster.server.lock().unwrap() = server;
    put(cluster.device(0), "plan/step.md", "# Step\nmine\n");
    assert!(try_sync(&mut cluster, 0).unwrap().full);
    cluster.settle();
    let server = cluster.server_files();
    assert_eq!(
        server.keys().collect::<Vec<_>>(),
        ["Plan.md", "Plan/step.md"]
    );
    assert_eq!(server["Plan/step.md"], b"# Step\nmine\n");
    cluster.assert_converged();
}

#[test]
fn a_case_only_move_on_a_device_and_an_edit_elsewhere_meet_in_one_note() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        put(cluster.device(0), from, "# Plan\na\nb\nc\n");
        cluster.settle();
        put(cluster.device(1), from, "# Plan\nA\nb\nc\n");
        cluster.sync(1);
        move_on(cluster.device(0), from, to);
        put(cluster.device(0), to, "# Plan\na\nb\nC\n");
        cluster.settle();
        assert_everywhere(&cluster, &[(to, "# Plan\nA\nb\nC\n")]);
    }
}

#[test]
fn a_case_only_move_on_a_device_reaches_the_others() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        put(cluster.device(0), from, "# Plan\n");
        cluster.settle();
        move_on(cluster.device(0), from, to);
        cluster.settle();
        assert_everywhere(&cluster, &[(to, "# Plan\n")]);
    }
}

// The cursor is still before the device's own push, so the manifest names the page again.
#[test]
fn a_case_only_move_right_after_a_pushed_edit_is_kept() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        let steps = [from, to].map(|page| page.replace(".md", "/step.md"));
        put(cluster.device(0), from, "# Plan\n");
        put(cluster.device(0), &steps[0], "# Step\n");
        cluster.settle();
        put(cluster.device(0), from, "# Plan\nmore\n");
        put(cluster.device(0), &steps[0], "# Step\nmore\n");
        cluster.sync(0);
        move_on(cluster.device(0), from, to);
        assert_eq!(cluster.sync(0).moved_here, []);
        cluster.settle();
        assert_everywhere(
            &cluster,
            &[(to, "# Plan\nmore\n"), (&steps[1], "# Step\nmore\n")],
        );
    }
}

// A page that keeps failing holds the cursor back for good.
#[test]
fn a_case_only_move_is_kept_while_another_page_keeps_failing() {
    for (from, to) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        // Its path has no room for a conflict copy's name.
        let stuck = format!("{}/{}/plan.md", "x".repeat(110), "y".repeat(110));
        put(cluster.device(0), &stuck, "base\n");
        put(cluster.device(0), from, "# Plan\n");
        cluster.settle();
        put(cluster.device(1), &stuck, "theirs\n");
        cluster.sync(1);
        put(cluster.device(0), &stuck, "mine\n");
        put(cluster.device(0), from, "# Plan\nmore\n");
        cluster.sync(0);
        move_on(cluster.device(0), from, to);
        // One round to delete the old name on the server, one to create the new.
        for _ in 0..2 {
            let report = cluster.sync(0);
            assert_eq!(report.moved_here, []);
            assert!(report.failed.iter().any(|(path, _)| *path == stuck));
        }
        cluster.sync(1);
        let mut page_only = cluster.server_files();
        assert_eq!(files(cluster.device(1)), page_only);
        page_only.remove(&stuck);
        assert_eq!(
            page_only,
            [(to.to_owned(), b"# Plan\nmore\n".to_vec())].into(),
        );
        // The server's own rename still arrives.
        move_on_server(&cluster, to, from);
        let report = cluster.sync(0);
        assert_eq!(report.moved_here, [(to.to_owned(), from.to_owned())]);
        assert_eq!(text(cluster.device(0), &stuck).unwrap(), "mine\n");
    }
}

#[test]
fn case_only_moves_on_two_devices_settle_on_one_name_with_both_texts() {
    for (first, second) in [("Plan.md", "PLAN.md"), ("PLAN.md", "Plan.md")] {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(2);
        put(cluster.device(0), "plan.md", "# Plan\n");
        cluster.settle();
        put(cluster.device(0), "plan.md", "# Plan\nmore\n");
        cluster.sync(0);
        cluster.sync(1);
        move_on(cluster.device(0), "plan.md", first);
        move_on(cluster.device(1), "plan.md", second);
        put(cluster.device(0), first, "# Plan\nmore\nfirst\n");
        put(cluster.device(1), second, "# Plan\nmore\nsecond\n");
        cluster.settle();
        cluster.assert_converged();
        let server = cluster.server_files();
        let is_page = |path: &&String| path.eq_ignore_ascii_case("plan.md");
        assert_eq!(server.keys().filter(is_page).count(), 1);
        let texts = String::from_utf8(server.into_values().flatten().collect()).unwrap();
        assert!(texts.contains("first\n"), "{texts}");
        assert!(texts.contains("second\n"), "{texts}");
    }
}

#[test]
fn new_pages_on_each_side_named_alike_but_for_case_keep_both_texts() {
    for (theirs, mine) in RENAMES {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        cluster.settle();
        put(&mut cluster.server.lock().unwrap(), theirs, "# Theirs\n");
        put(cluster.device(0), mine, "# Mine\n");
        cluster.settle();
        cluster.assert_converged();
        let copy = theirs.replace(".md", ".conflict-alice-d0.md");
        let device = cluster.device(0);
        assert_eq!(text(device, theirs).unwrap(), "# Theirs\n");
        assert_eq!(text(device, &copy).unwrap(), "# Mine\n");
        assert_eq!(cluster.server_files().len(), 2);
    }
}

// The renaming device's connection: `Current`, or as with an app that sends no move for a new
// case (deletes and creates instead), which is also what a refusal of the move leads to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum App {
    Current,
    WithoutCaseMoves,
}

struct Connection<'a>(DirectTransport<'a>, App);

impl SyncTransport for Connection<'_> {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        self.0.manifest(since, epoch, newest)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        self.0.get_file(path)
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        self.0.put_file(path, bytes, base)
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        self.0.delete_file(path, base)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        if self.1 == App::WithoutCaseMoves && from.fold_key() == to.fold_key() {
            return Err(VaultError::AlreadyExists(to.as_str().to_owned()).into());
        }
        self.0.move_file(from, to)
    }
}

fn sync_with(cluster: &mut Cluster, n: usize, app: App) -> SyncReport {
    let transport = Connection(DirectTransport::new(&cluster.server, USER), app);
    sync_over(&mut cluster.devices[n], &transport)
}

// As `Cluster::settle`, with device 0 on `app`.
fn settle_with(cluster: &mut Cluster, app: App) {
    for _ in 0..12 {
        let quiet = (0..cluster.devices.len())
            .map(|n| match n {
                0 => sync_with(cluster, n, app),
                n => cluster.sync(n),
            })
            .filter(|report| !report.is_quiet())
            .count();
        if quiet == 0 {
            return;
        }
    }
    panic!("devices did not settle");
}

// As `cluster_with_device_ignoring_case`, with the server on such a folder too.
fn cluster_ignoring_case(devices: usize) -> (Cluster, Vec<tempfile::TempDir>) {
    let (cluster, device_dir) = cluster_with_device_ignoring_case(devices);
    let mut dirs = Vec::from_iter(device_dir);
    if let Some(root) = std::env::var_os("CASE_INSENSITIVE_DIR") {
        let dir = tempfile::tempdir_in(root).unwrap();
        let mut server = open(dir.path());
        server.serve_sync().unwrap();
        *cluster.server.lock().unwrap() = server;
        dirs.push(dir);
    }
    (cluster, dirs)
}

const PICTURE: &str = ".attachments/abc123.png";

// `plan.md` with two sub-pages, one of them nested deeper, a view and a picture, everywhere.
fn plan_everywhere(devices: usize) -> (Cluster, Vec<tempfile::TempDir>) {
    let (mut cluster, dirs) = cluster_ignoring_case(devices);
    for (at, body) in [
        ("plan.md", "# Plan\n![](.attachments/abc123.png)\n"),
        ("plan.views.yaml", "views:\n- name: A\n"),
        ("plan/more.md", "# More\n"),
        ("plan/step.md", "# Step\n"),
        ("plan/step/deep.md", "# Deep\n"),
        (PICTURE, "picture"),
    ] {
        put(cluster.device(0), at, body);
    }
    cluster.settle();
    (cluster, dirs)
}

// `plan_everywhere` renamed to `Plan.md`, with `changed` on top, each file once.
fn renamed_plan<'a>(changed: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut expected = BTreeMap::from([
        (PICTURE, "picture"),
        ("Plan.md", "# Plan\n![](.attachments/abc123.png)\n"),
        ("Plan.views.yaml", "views:\n- name: A\n"),
        ("Plan/more.md", "# More\n"),
        ("Plan/step.md", "# Step\n"),
        ("Plan/step/deep.md", "# Deep\n"),
    ]);
    expected.extend(changed.iter().copied());
    expected.into_iter().collect()
}

// As `assert_everywhere` for `renamed_plan(changed)`, with the page at `name` instead.
fn assert_plan_named(cluster: &Cluster, name: &str, changed: &[(&str, &str)]) {
    let slug = name.trim_end_matches(".md");
    let expected = renamed_plan(changed).into_iter();
    let expected = expected.map(|(at, body)| (at.replacen("Plan", slug, 1), body));
    let expected: BTreeMap<String, &str> = expected.collect();
    let expected: Vec<_> = expected.iter().map(|(at, body)| (&**at, *body)).collect();
    assert_everywhere(cluster, &expected);
}

// What another device does to a sub-page, and where that ends up.
const CHANGES: [(&str, &str, &str); 4] = [
    ("plan/new.md", "Plan/new.md", "# New\n"),
    ("plan/step.md", "Plan/step.md", "# Step\ntheirs\n"),
    ("plan/step/new.md", "Plan/step/new.md", "# New\n"),
    ("plan/step/deep.md", "Plan/step/deep.md", "# Deep\ntheirs\n"),
];

#[test]
fn sub_pages_stay_when_a_case_only_move_meets_a_change_to_one_elsewhere() {
    for devices in [2, 3] {
        for renamed_first in [false, true] {
            for (at, ends_at, body) in CHANGES {
                // The last of three devices is offline until both have synced.
                let (mut cluster, _dirs) = plan_everywhere(devices);
                put(cluster.device(1), at, body);
                move_on(cluster.device(0), "plan.md", "Plan.md");
                let order = match renamed_first {
                    true => [0, 1, 0, 1],
                    false => [1, 0, 1, 0],
                };
                for n in order {
                    let report = cluster.sync(n);
                    assert_eq!(
                        report.removed, [""; 0],
                        "{at}, renamed first: {renamed_first}"
                    );
                    assert_eq!(
                        report.deleted, [""; 0],
                        "{at}, renamed first: {renamed_first}"
                    );
                    let untouched = |files: BTreeMap<String, Vec<u8>>| {
                        let is_more = |at: &String| at.eq_ignore_ascii_case("plan/more.md");
                        files.keys().filter(|at| is_more(at)).count()
                    };
                    assert_eq!(untouched(cluster.server_files()), 1);
                    assert_eq!(untouched(files(&cluster.devices[n].vault)), 1);
                }
                cluster.settle();
                assert_everywhere(&cluster, &renamed_plan(&[(ends_at, body)]));
            }
        }
    }
}

// The renaming device was offline, and edited too.
#[test]
fn edits_on_both_sides_of_a_case_only_move_merge() {
    let (mut cluster, _dirs) = plan_everywhere(2);
    put(cluster.device(0), "plan/step.md", "# Step\na\nb\nc\n");
    cluster.settle();
    put(cluster.device(1), "plan/step.md", "# Step\nA\nb\nc\n");
    put(cluster.device(1), "plan/new.md", "# New\n");
    cluster.sync(1);
    put(cluster.device(0), "plan.views.yaml", "views:\n- name: B\n");
    move_on(cluster.device(0), "plan.md", "Plan.md");
    put(cluster.device(0), "Plan/step.md", "# Step\na\nb\nC\n");
    put(cluster.device(0), "Plan/mine.md", "# Mine\n");
    cluster.settle();
    let expected = renamed_plan(&[
        ("Plan.views.yaml", "views:\n- name: B\n"),
        ("Plan/step.md", "# Step\nA\nb\nC\n"),
        ("Plan/new.md", "# New\n"),
        ("Plan/mine.md", "# Mine\n"),
    ]);
    assert_everywhere(&cluster, &expected);
}

#[test]
fn a_sub_page_deleted_here_before_a_case_only_move_here_stays_deleted_unless_edited_there() {
    for edited in [false, true] {
        let (mut cluster, _dirs) = plan_everywhere(2);
        let theirs = match edited {
            true => ("plan/more.md", "# More\ntheirs\n"),
            false => ("plan/new.md", "# New\n"),
        };
        put(cluster.device(1), theirs.0, theirs.1);
        cluster.sync(1);
        bin(cluster.device(0), "plan/more.md");
        move_on(cluster.device(0), "plan.md", "Plan.md");
        cluster.settle();
        let ends_at = theirs.0.replace("plan/", "Plan/");
        let mut expected = renamed_plan(&[(&ends_at, theirs.1)]);
        expected.retain(|(at, _)| edited || *at != "Plan/more.md");
        assert_everywhere(&cluster, &expected);
    }
}

#[test]
fn case_only_moves_made_offline_arrive_in_turn_with_a_move_after_them() {
    for last in ["PLAN.md", "plan.md", "other.md"] {
        let (mut cluster, _dirs) = plan_everywhere(3);
        put(cluster.device(1), "plan/step.md", "# Step\ntheirs\n");
        cluster.sync(1);
        move_on(cluster.device(0), "plan.md", "Plan.md");
        move_on(cluster.device(0), "Plan.md", last);
        cluster.settle();
        assert_plan_named(&cluster, last, &[("Plan/step.md", "# Step\ntheirs\n")]);
    }
}

// The base goes back from the last name, or the old page would stay on the server.
#[test]
fn case_only_moves_a_server_refuses_leave_no_second_copy() {
    for last in ["PLAN.md", "plan.md", "other.md"] {
        let (mut cluster, _dirs) = plan_everywhere(2);
        move_on(cluster.device(0), "plan.md", "Plan.md");
        move_on(cluster.device(0), "Plan.md", last);
        settle_with(&mut cluster, App::WithoutCaseMoves);
        assert_plan_named(&cluster, last, &[]);
    }
}

#[test]
fn case_only_moves_on_two_devices_and_a_new_sub_page_on_a_third_end_as_one_tree() {
    // The first name to reach the server wins.
    for (order, name) in [
        ([0, 1, 2], "Plan.md"),
        ([2, 1, 0], "PLAN.md"),
        ([1, 2, 0], "PLAN.md"),
    ] {
        let (mut cluster, _dirs) = plan_everywhere(3);
        move_on(cluster.device(0), "plan.md", "Plan.md");
        move_on(cluster.device(1), "plan.md", "PLAN.md");
        put(cluster.device(2), "plan/new.md", "# New\n");
        for n in order {
            cluster.sync(n);
        }
        cluster.settle();
        assert_plan_named(&cluster, name, &[("Plan/new.md", "# New\n")]);
    }
}

#[test]
fn case_only_moves_of_a_page_and_of_its_sub_page_on_two_devices_both_stay() {
    for order in [[0, 1], [1, 0]] {
        let (mut cluster, _dirs) = plan_everywhere(3);
        move_on(cluster.device(0), "plan.md", "Plan.md");
        move_on(cluster.device(1), "plan/step.md", "plan/Step.md");
        for n in order {
            cluster.sync(n);
        }
        cluster.settle();
        let expected = renamed_plan(&[]).into_iter();
        let expected = expected.map(|(at, body)| (at.replace("/step", "/Step"), body));
        let expected: BTreeMap<String, &str> = expected.collect();
        let expected: Vec<_> = expected.iter().map(|(at, body)| (&**at, *body)).collect();
        assert_everywhere(&cluster, &expected);
    }
}

// An edited sub-page may leave a conflict copy with its text from before.
#[test]
fn sub_pages_come_back_when_an_app_sends_a_case_only_move_as_deletes() {
    for (at, ends_at, body) in CHANGES {
        for renamed_first in [false, true] {
            let (mut cluster, _dirs) = plan_everywhere(3);
            put(cluster.device(1), at, body);
            move_on(cluster.device(0), "plan.md", "Plan.md");
            if renamed_first {
                sync_with(&mut cluster, 0, App::WithoutCaseMoves);
                cluster.sync(1);
            } else {
                cluster.sync(1);
                sync_with(&mut cluster, 0, App::WithoutCaseMoves);
            }
            settle_with(&mut cluster, App::WithoutCaseMoves);
            cluster.assert_converged();
            let mut server = cluster.server_files();
            server.retain(|at, _| !at.contains(".conflict-"));
            let expected: BTreeMap<String, Vec<u8>> = renamed_plan(&[(ends_at, body)])
                .into_iter()
                .map(|(at, body)| (at.to_owned(), body.as_bytes().to_vec()))
                .collect();
            assert_eq!(server, expected, "{at}, renamed first: {renamed_first}");
        }
    }
}

// Git sees a page go only by its deletion row.
#[test]
fn a_case_only_move_from_a_device_logs_every_old_name_as_deleted() {
    for app in [App::Current, App::WithoutCaseMoves] {
        let (mut cluster, _dirs) = plan_everywhere(2);
        put(cluster.device(1), "plan/new.md", "# New\n");
        cluster.sync(1);
        move_on(cluster.device(0), "plan.md", "Plan.md");
        settle_with(&mut cluster, app);
        let server = cluster.server.lock().unwrap();
        let gone = server.uncommitted_deletions().unwrap();
        for old in [
            "plan.md",
            "plan/more.md",
            "plan/new.md",
            "plan/step.md",
            "plan/step/deep.md",
        ] {
            assert!(gone.contains(old), "{old} by {app:?}");
        }
        let manifest = server.sync_manifest(0, None).unwrap();
        let live = manifest.entries.iter().filter(|entry| entry.hash.is_some());
        let live: BTreeSet<String> = live.map(|entry| entry.path.clone()).collect();
        assert_eq!(live, files(&server).into_keys().collect());
    }
}

#[test]
fn a_case_only_move_on_the_server_logs_its_views_files() {
    let cluster = Cluster::new(0);
    let mut server = cluster.server.lock().unwrap();
    put(&mut server, "plan.md", "# Plan\n");
    put(&mut server, "plan.views.yaml", "views:\n- name: Board\n");
    put(&mut server, "plan/step.md", "# Step\n");
    put(&mut server, "plan/step.views.yaml", "views:\n- name: Day\n");
    move_on(&mut server, "plan.md", "Plan.md");
    let manifest = server.sync_manifest(0, None).unwrap();
    let live = manifest.entries.iter().filter(|entry| entry.hash.is_some());
    let mut live: Vec<&str> = live.map(|entry| entry.path.as_str()).collect();
    live.sort();
    assert_eq!(
        live,
        [
            "Plan.md",
            "Plan.views.yaml",
            "Plan/step.md",
            "Plan/step.views.yaml",
        ]
    );
}

// The server logs the deletion under the folder's old name, which the other device has left.
#[test]
fn a_sub_page_deleted_elsewhere_goes_from_a_device_that_renamed_its_page_in_case() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    put(cluster.device(0), "plan/step/deep.md", "# Deep\n");
    cluster.settle();
    move_on(cluster.device(0), "plan/step.md", "plan/Step.md");
    bin(cluster.device(0), "plan/Step.md");
    move_on(cluster.device(1), "plan.md", "Plan.md");
    cluster.settle();
    assert_everywhere(&cluster, &[("Plan.md", "# Plan\n")]);
}

// The page here keeps the deleted one's name in other capitals, over a sub-page deleted with it.
#[test]
fn an_edit_reaches_the_server_when_its_page_was_deleted_and_made_again_in_another_case() {
    let mut cluster = Cluster::new(3);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    put(cluster.device(0), "plan/step/deep.md", "# Deep\n");
    cluster.settle();
    move_on(cluster.device(1), "plan/step.md", "plan/STEP.md");
    bin(cluster.device(1), "plan/STEP.md");
    cluster.sync(1);
    cluster.sync(0);
    move_on(cluster.device(2), "plan.md", "Plan.md");
    put(cluster.device(0), "plan/step.md", "# Step again\n");
    put(cluster.device(2), "Plan/step.md", "# Step\nmine\n");
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    let texts = server
        .values()
        .map(|bytes| std::str::from_utf8(bytes).unwrap());
    assert_eq!(texts.filter(|text| text.contains("mine\n")).count(), 1);
    assert!(server.contains_key("Plan/step.md"), "{:?}", server.keys());
}

// `plan.md`, `plan/step.md` and `plan/step/deep.md` everywhere.
fn step_everywhere(devices: usize) -> (Cluster, Option<tempfile::TempDir>) {
    let (mut cluster, dir) = cluster_with_device_ignoring_case(devices);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    put(cluster.device(0), "plan/step/deep.md", "# Deep\n");
    cluster.settle();
    (cluster, dir)
}

// The rename comes last, as a new page beside the folder an edit kept on the server.
#[test]
fn a_folder_an_edit_kept_on_the_server_takes_the_name_of_its_page_made_again() {
    let (mut cluster, _dir) = step_everywhere(3);
    move_on(cluster.device(0), "plan/step.md", "plan/Step.md");
    bin(cluster.device(1), "plan/step.md");
    put(cluster.device(2), "plan/step/deep.md", "# Deep\nmine\n");
    for device in [2, 1, 0] {
        cluster.sync(device);
    }
    cluster.settle();
    assert_everywhere(
        &cluster,
        &[
            ("plan.md", "# Plan\n"),
            ("plan/Step.md", "# Step\n"),
            ("plan/Step/deep.md", "# Deep\nmine\n"),
        ],
    );
}

// The edited sub-page keeps the folder on the server while its page goes and comes back.
#[test]
fn an_edit_reaches_a_page_made_again_beside_its_old_folder() {
    let (mut cluster, _dir) = step_everywhere(2);
    put(cluster.device(0), "plan/step/deep.md", "# Deep\nmine\n");
    cluster.sync(0);
    move_on(cluster.device(1), "plan/step.md", "plan/STEP.md");
    bin(cluster.device(1), "plan/STEP.md");
    put(cluster.device(1), "plan/step.md", "# Step again\n");
    put(cluster.device(0), "plan/step.md", "# Step\nphone\n");
    cluster.sync(1);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    let texts = server
        .values()
        .map(|bytes| std::str::from_utf8(bytes).unwrap());
    assert_eq!(texts.filter(|text| text.contains("phone\n")).count(), 1);
    let deep = server.get("plan/step/deep.md").map(Vec::as_slice);
    assert_eq!(
        deep,
        Some("# Deep\nmine\n".as_bytes()),
        "{:?}",
        server.keys()
    );
    assert!(server.contains_key("plan/step.md"), "{:?}", server.keys());
}

// The server still has the folder's old name, so only the page is renamed here at first.
#[test]
fn an_edit_reaches_a_page_another_app_renamed_in_case_without_its_folder() {
    let (mut cluster, _dir) = step_everywhere(2);
    rename_outside_on_server(&cluster, &[("plan/step.md", "plan/Step.md")]);
    put(cluster.device(0), "plan/step.md", "# Step\nmine\n");
    cluster.settle();
    assert_everywhere(
        &cluster,
        &[
            ("plan.md", "# Plan\n"),
            ("plan/Step.md", "# Step\nmine\n"),
            ("plan/Step/deep.md", "# Deep\n"),
        ],
    );
}

// The page is renamed back on one device while deleted on another, its sub-page staying.
#[test]
fn a_page_renamed_back_after_it_was_deleted_elsewhere_ends_as_one_tree() {
    let (mut cluster, _dir) = step_everywhere(3);
    put(cluster.device(0), "plan/step/deep.md", "# Deep\nmine\n");
    move_on(cluster.device(0), "plan/step.md", "plan/STEP.md");
    cluster.sync(0);
    cluster.sync(2);
    move_on(cluster.device(2), "plan/STEP.md", "plan/step.md");
    bin(cluster.device(1), "plan/step.md");
    cluster.settle();
    assert_everywhere(
        &cluster,
        &[
            ("plan.md", "# Plan\n"),
            ("plan/step.md", "# Step\n"),
            ("plan/step/deep.md", "# Deep\nmine\n"),
        ],
    );
}

// Opens the vault again and runs the renames of a start, as the app and the server do.
fn restart(vault: &mut Vault, serves: bool) {
    let root = vault.root().to_path_buf();
    let elsewhere = tempfile::tempdir().unwrap();
    *vault = open(elsewhere.path());
    let mut again = open(&root);
    if serves {
        again.serve_sync().unwrap();
    }
    assert!(again.rename_non_portable(&human()).unwrap().is_empty());
    *vault = again;
}

fn restart_server(cluster: &Cluster) {
    restart(&mut cluster.server.lock().unwrap(), true);
}

// More than a device removes without asking.
const SUB_PAGES: usize = 12;

// Everywhere `plan/Step.md` beside its folder `plan/step/`, as another app left the server.
fn step_apart_everywhere(devices: usize) -> (Cluster, Option<tempfile::TempDir>) {
    let (mut cluster, dir) = step_everywhere(devices);
    for n in 0..SUB_PAGES {
        put(cluster.device(0), &format!("plan/step/p{n}.md"), "# P\n");
    }
    cluster.settle();
    rename_outside_on_server(&cluster, &[("plan/step.md", "plan/Step.md")]);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert!(server.contains_key("plan/Step.md") && server.contains_key("plan/step/deep.md"));
    (cluster, dir)
}

#[test]
fn a_restart_brings_sub_pages_back_to_their_page_spelled_in_other_capitals() {
    for restarted in [&[][..], &[0], &[1], &[0, 1, 2]] {
        let (mut cluster, _dir) = step_apart_everywhere(3);
        put(cluster.device(1), "plan/step/deep.md", "# Deep\nmine\n");
        // Another device's own rename of it would bring it back.
        let binned = restarted.len() < 2;
        if binned {
            bin(cluster.device(1), "plan/step/p1.md");
        }
        match restarted {
            [] => restart_server(&cluster),
            devices => devices
                .iter()
                .for_each(|&n| restart(cluster.device(n), false)),
        }
        for n in [0, 1, 2, 0, 1, 2] {
            let report = cluster.sync(n);
            let copies = &report.conflict_copies;
            assert!(report.held.is_empty(), "{restarted:?}, {n}: {report:?}");
            assert!(copies.is_empty(), "{restarted:?}, {n}: {report:?}");
            assert!(report.removed.len() < 2, "{restarted:?}, {n}: {report:?}");
        }
        cluster.settle();
        let mut expected = BTreeMap::from([
            ("plan.md".to_owned(), "# Plan\n"),
            ("plan/Step.md".to_owned(), "# Step\n"),
            ("plan/Step/deep.md".to_owned(), "# Deep\nmine\n"),
        ]);
        let others = (0..SUB_PAGES).filter(|&n| !(binned && n == 1));
        expected.extend(others.map(|n| (format!("plan/Step/p{n}.md"), "# P\n")));
        let expected: Vec<_> = expected.iter().map(|(at, body)| (&**at, *body)).collect();
        assert_everywhere(&cluster, &expected);
    }
}

// The bases still have the folder's old name, as after a crash right after its rename.
#[test]
fn a_restart_after_a_folder_was_renamed_without_its_bases_leaves_no_second_copy() {
    let (mut cluster, _dir) = step_everywhere(2);
    move_on(cluster.device(0), "plan/step.md", "plan/Step.md");
    cluster.settle();
    rename_outside_on_server(&cluster, &[("plan/Step", "plan/step")]);
    let root = cluster.device(0).root().to_path_buf();
    fs::rename(root.join("plan/Step"), root.join("plan/step")).unwrap();
    put(cluster.device(0), "plan/step/deep.md", "# Deep\nmine\n");
    restart(cluster.device(0), false);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.len(), 3, "{:?}", server.keys());
    assert!(server.values().any(|text| text == b"# Deep\nmine\n"));
}

// Apps up to 0.5.1 stop syncing at a move that differs only in a folder's case.
#[test]
fn a_folder_taking_its_pages_name_is_told_by_its_files_and_not_as_moves() {
    let (cluster, _dir) = step_apart_everywhere(1);
    let since = |cluster: &Cluster, since| {
        let server = cluster.server.lock().unwrap();
        server.sync_manifest(since, None).unwrap()
    };
    let before = since(&cluster, 0).seq;
    restart_server(&cluster);
    let manifest = since(&cluster, before);
    assert_eq!(manifest.moves, []);
    let hash_of = |at: &str| {
        let mut entries = manifest.entries.iter();
        entries.find(|entry| entry.path == at).unwrap().hash.clone()
    };
    assert!(hash_of("plan/Step/deep.md").is_some());
    assert!(hash_of("plan/step/deep.md").is_none());
}

// Only on a disk that tells capitals apart, as two folders of one name are in the way.
#[test]
fn a_page_is_stored_though_its_folder_cant_take_its_name() {
    let mut cluster = Cluster::new(1);
    let root = cluster.server.lock().unwrap().root().to_path_buf();
    fs::create_dir_all(root.join("step")).unwrap();
    if fs::create_dir(root.join("STEP")).is_err() {
        return;
    }
    put(cluster.device(0), "Step.md", "# Step\n");
    let report = cluster.sync(0);
    assert_eq!(report.pushed, ["Step.md"]);
    assert!(report.failed.is_empty(), "{report:?}");
    assert!(root.join("step").is_dir() && root.join("STEP").is_dir());
}

// Without the fix, refused only on a disk that ignores case, which finds the folder by the
// page's name.
#[test]
fn a_page_beside_a_folder_spelled_otherwise_can_be_renamed_in_case() {
    for name in ["Plan.md", "PLAN.md"] {
        let (mut cluster, _dir) = cluster_with_device_ignoring_case(1);
        let device = cluster.device(0);
        let root = device.root().to_path_buf();
        fs::write(root.join("plan.md"), "# Plan\n").unwrap();
        fs::create_dir(root.join("Plan")).unwrap();
        fs::write(root.join("Plan/step.md"), "# Step\n").unwrap();
        device.rescan().unwrap();
        move_on(device, "plan.md", name);
        let held: Vec<String> = files(device).into_keys().collect();
        assert_eq!(held, [name, "Plan/step.md"]);
    }
}

// Only on a disk that tells capitals apart. Neither folder is merged into the other.
#[test]
fn a_page_in_a_second_folder_named_alike_but_for_case_stays_here_and_is_reported() {
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "plan.md", "# Plan\n");
    put(cluster.device(0), "plan/step.md", "# Step\n");
    put(cluster.device(0), "plan/step/deep.md", "# Deep\n");
    cluster.settle();
    let root = cluster.device(0).root().to_path_buf();
    if fs::create_dir(root.join("plan/Step")).is_err() {
        return;
    }
    fs::write(root.join("plan/Step/other.md"), "# Other\n").unwrap();
    for _ in 0..2 {
        let report = cluster.sync(0);
        let unsaved: Vec<&str> = report.unsaved.iter().map(|(at, _)| at.as_str()).collect();
        assert_eq!(unsaved, ["plan/Step/other.md"]);
        assert!(report.removed.is_empty() && report.moved_here.is_empty());
    }
    let here = files(cluster.device(0));
    assert_eq!(here["plan/step/deep.md"], b"# Deep\n");
    assert_eq!(here["plan/Step/other.md"], b"# Other\n");
    let server: Vec<String> = cluster.server_files().into_keys().collect();
    assert_eq!(server, ["plan.md", "plan/step.md", "plan/step/deep.md"]);
    // What the app's notice advises.
    move_on(cluster.device(0), "plan/Step/other.md", "plan/other.md");
    assert_eq!(cluster.sync(0).unsaved, []);
    cluster.settle();
    assert_eq!(cluster.server_files()["plan/other.md"], b"# Other\n");
    cluster.assert_converged();
}

// The page's own old name holds the new one on the server until its delete, sent the same round.
#[test]
fn a_case_only_move_a_server_refuses_is_never_reported_as_unsynced() {
    for (from, to) in RENAMES {
        let mut cluster = Cluster::new(1);
        put(cluster.device(0), from, "# Plan\n");
        put(
            cluster.device(0),
            &from.replace(".md", "/step.md"),
            "# Step\n",
        );
        cluster.settle();
        move_on(cluster.device(0), from, to);
        for _ in 0..3 {
            let report = sync_with(&mut cluster, 0, App::WithoutCaseMoves);
            assert_eq!(report.unsaved, [], "{from} to {to}");
        }
        let step = to.replace(".md", "/step.md");
        assert_everywhere(&cluster, &[(to, "# Plan\n"), (&step, "# Step\n")]);
    }
}
