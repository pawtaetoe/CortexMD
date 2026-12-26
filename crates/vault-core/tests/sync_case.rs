// Sync of names that differ only in case (docs/02 §4, Renames). To run devices on a folder
// that ignores case on Linux, name one in CASE_INSENSITIVE_DIR:
//   unshare -Urm; mount -t tmpfs -o casefold tmpfs $M; mkdir $M/ci; chattr +F $M/ci

mod sync_common;

use std::fs;

use sync_common::{Cluster, USER, files, human, open, path, put, rev, text};
use vault_core::{DirectTransport, SyncDevice, SyncReport, Vault, sync_once};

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
        assert_everywhere(&cluster, &[(from, "# Plan\nA\nb\nC\n")]);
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
