// Sync asks before it removes many pages, and before it removes any once the server went back:
// restored from a backup, or set up again (docs/02 §4, Asking Before Removing).

mod sync_common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sync_common::{Cluster, USER, files, human, open, path, put, rev, text};
use vault_core::{
    Actor, ActorKind, DirectTransport, HeldAnswer, MANY_PAGES, SyncReport, Vault, server_went_back,
    unsent_files,
};

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => fs::copy(entry.path(), target).map(drop).unwrap(),
        }
    }
}

// Swaps the server's vault for the one `make` opens once the old one is closed.
fn swap_server(cluster: &mut Cluster, make: impl FnOnce() -> Vault) {
    let spare = open(&tempfile::tempdir().unwrap().keep());
    drop(std::mem::replace(&mut cluster.server, Mutex::new(spare)));
    let mut server = make();
    server.serve_sync().unwrap();
    cluster.server = Mutex::new(server);
}

fn back_up(cluster: &mut Cluster, to: &Path) {
    let root: PathBuf = cluster.server.lock().unwrap().root().to_path_buf();
    swap_server(cluster, || {
        copy_folder(&root, to);
        open(&root)
    });
}

fn empty_server(cluster: &mut Cluster) {
    let fresh = tempfile::tempdir().unwrap().keep();
    swap_server(cluster, || open(&fresh));
}

fn answer(cluster: &mut Cluster, n: usize, report: &SyncReport, answer: HeldAnswer) {
    let actor = Actor::new(USER, ActorKind::Sync);
    let vault = cluster.device(n);
    vault.answer_held(&report.held, answer, &actor).unwrap();
}

fn held(report: &SyncReport) -> Vec<&str> {
    report.held.iter().map(|held| &*held.path).collect()
}

fn page(n: usize) -> String {
    format!("page-{n}.md")
}

// `devices` holding the same `pages` as the server.
fn synced(devices: usize, pages: usize) -> Cluster {
    let mut cluster = Cluster::new(devices);
    for n in 0..pages {
        put(cluster.device(0), &page(n), "text\n");
    }
    cluster.settle();
    cluster
}

fn delete_pages(vault: &mut Vault, pages: usize) {
    for n in 0..pages {
        delete(vault, &page(n));
    }
}

fn delete(vault: &mut Vault, at: &str) {
    let current = rev(vault, at);
    vault.bin_page(&path(at), &current, &human()).unwrap();
}

// Device 1 wrote `after.md` and v2 of `plan.md` after the backup; device 0 pushes `later` pages
// after the restore. `settled`: device 1 synced once more before it, so its cursor has its push.
fn restored(later: usize, settled: bool) -> Cluster {
    let backup = tempfile::tempdir().unwrap().keep().join("vault");
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "v1\n");
    cluster.settle();
    back_up(&mut cluster, &backup);
    put(cluster.device(1), "plan.md", "v2\n");
    put(cluster.device(1), "after.md", "written after the backup\n");
    cluster.sync(1);
    if settled {
        cluster.sync(1);
    }
    swap_server(&mut cluster, || open(&backup));
    for n in 0..later {
        put(cluster.device(0), &format!("later-{n}.md"), "later\n");
        cluster.sync(0);
    }
    cluster
}

// Every way a device can stand towards the restored server.
const RESTORES: [(usize, bool); 4] = [(0, false), (12, false), (0, true), (12, true)];

#[test]
fn after_a_restore_a_device_asks_about_what_the_backup_lacks_and_removes_nothing() {
    for (later, settled) in RESTORES {
        let mut cluster = restored(later, settled);
        for _ in 0..3 {
            let report = cluster.sync(1);
            assert_eq!(held(&report), ["after.md", "plan.md"], "{later} {settled}");
            assert!(report.went_back && report.removed.is_empty());
        }
        let device = cluster.device(1);
        assert_eq!(text(device, "plan.md").unwrap(), "v2\n");
        assert!(text(device, "after.md").is_some());
        // The rest syncs meanwhile.
        assert_eq!(files(device).len(), 2 + later);
        put(device, "new.md", "new\n");
        assert_eq!(cluster.sync(1).pushed, ["new.md"]);
    }
}

#[test]
fn kept_pages_go_back_to_a_restored_server_and_every_device() {
    for (later, settled) in RESTORES {
        let mut cluster = restored(later, settled);
        let report = cluster.sync(1);
        answer(&mut cluster, 1, &report, HeldAnswer::Keep);
        cluster.settle();
        cluster.assert_converged();
        let server = cluster.server_files();
        assert_eq!(server.len(), 2 + later, "{later} {settled}");
        assert_eq!(server["plan.md"], b"v2\n");
        assert!(server.contains_key("after.md"));
        assert!(!cluster.sync(1).went_back);
    }
}

#[test]
fn removed_pages_leave_every_device_as_the_restored_server() {
    for (later, settled) in RESTORES {
        let mut cluster = restored(later, settled);
        let report = cluster.sync(1);
        answer(&mut cluster, 1, &report, HeldAnswer::Remove);
        cluster.settle();
        cluster.assert_converged();
        let server = cluster.server_files();
        assert_eq!(server.len(), 1 + later, "{later} {settled}");
        assert_eq!(server["plan.md"], b"v1\n");
        assert!(!cluster.sync(1).went_back);
    }
}

// Each page takes the name of the next, and the last name is taken there meanwhile.
#[test]
fn renames_refused_in_a_row_dont_look_like_a_restored_server() {
    let mut cluster = Cluster::new(2);
    for (at, body) in [("b.md", "b\n"), ("a.md", "a\n")] {
        put(cluster.device(0), at, body);
        cluster.settle();
    }
    put(cluster.device(0), "c.md", "c\n");
    cluster.sync(0);
    for (from, to) in [("a.md", "c.md"), ("b.md", "a.md")] {
        let device = cluster.device(1);
        let current = rev(device, from);
        device
            .move_note(&path(from), &path(to), &current, &human())
            .unwrap();
    }
    assert!(!cluster.sync(1).went_back);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    for body in ["a\n", "b\n", "c\n"] {
        let kept = |file: &Vec<u8>| String::from_utf8_lossy(file).contains(body);
        assert!(server.values().any(kept), "{body}");
    }
}

#[test]
fn an_empty_server_removes_nothing_until_the_answer() {
    for answered in [HeldAnswer::Keep, HeldAnswer::Remove] {
        let mut cluster = synced(1, 5);
        put(cluster.device(0), ".attachments/abc123.png", "picture");
        cluster.settle();
        empty_server(&mut cluster);
        let report = cluster.sync(0);
        assert_eq!(report.held.len(), 6);
        assert_eq!(files(cluster.device(0)).len(), 6);
        assert!(cluster.server_files().is_empty());

        answer(&mut cluster, 0, &report, answered);
        cluster.settle();
        cluster.assert_converged();
        let left = if answered == HeldAnswer::Keep { 6 } else { 0 };
        assert_eq!(cluster.server_files().len(), left);
    }
}

#[test]
fn one_device_keeping_its_pages_ends_the_question_on_the_others() {
    let mut cluster = synced(2, 5);
    empty_server(&mut cluster);
    let first = cluster.sync(0);
    assert_eq!(cluster.sync(1).held.len(), 5);
    answer(&mut cluster, 0, &first, HeldAnswer::Keep);
    cluster.sync(0);
    assert_eq!(cluster.sync(1).held, []);
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files().len(), 5);
}

// Closes device 0's vault and opens it again, as a restart does.
fn restart(cluster: &mut Cluster) {
    let root = cluster.device(0).root().to_path_buf();
    let spare = open(&tempfile::tempdir().unwrap().keep());
    drop(std::mem::replace(cluster.device(0), spare));
    *cluster.device(0) = open(&root);
}

#[test]
fn a_question_and_its_answer_outlive_a_restart() {
    let mut cluster = synced(1, 5);
    empty_server(&mut cluster);
    cluster.sync(0);
    restart(&mut cluster);
    let report = cluster.sync(0);
    assert_eq!(report.held.len(), 5);
    answer(&mut cluster, 0, &report, HeldAnswer::Keep);
    restart(&mut cluster);
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files().len(), 5);
}

#[test]
fn a_question_outlives_a_server_that_caught_up() {
    let mut cluster = restored(0, true);
    cluster.sync(1);
    restart(&mut cluster);
    for n in 0..12 {
        put(cluster.device(0), &page(n), "later\n");
        cluster.sync(0);
    }
    assert_eq!(held(&cluster.sync(1)), ["after.md", "plan.md"]);
}

// A deletion leaves no file to compare with the server's log.
#[test]
fn a_restored_server_that_caught_up_is_noticed_after_a_deletion() {
    let backup = tempfile::tempdir().unwrap().keep().join("vault");
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "v1\n");
    cluster.settle();
    back_up(&mut cluster, &backup);
    put(cluster.device(1), "plan.md", "v2\n");
    put(cluster.device(1), "after.md", "written after the backup\n");
    put(cluster.device(1), "draft.md", "draft\n");
    cluster.sync(1);
    delete(cluster.device(1), "draft.md");
    cluster.sync(1);
    // Asked again with the deletion as the newest change, it sees nothing wrong.
    for _ in 0..3 {
        assert!(!cluster.sync(1).went_back);
    }
    swap_server(&mut cluster, || open(&backup));
    for n in 0..12 {
        put(cluster.device(0), &page(n), "later\n");
        cluster.sync(0);
    }
    let report = cluster.sync(1);
    assert!(report.went_back);
    assert_eq!(held(&report), ["after.md", "plan.md"]);
}

fn unsent(cluster: &mut Cluster, n: usize) -> usize {
    unsent_files(cluster.device(n).root()).unwrap().len()
}

// They may be the only copies left, so leaving this device's copy behind asks about them.
#[test]
fn held_pages_count_as_unsent_until_the_answer_is_carried_out() {
    for lost in [true, false] {
        for answered in [HeldAnswer::Keep, HeldAnswer::Remove] {
            let mut cluster = synced(2, MANY_PAGES);
            assert_eq!(unsent(&mut cluster, 1), 0);
            match lost {
                true => empty_server(&mut cluster),
                false => {
                    delete_pages(cluster.device(0), MANY_PAGES);
                    cluster.sync(0);
                }
            }
            let report = cluster.sync(1);
            assert_eq!(unsent(&mut cluster, 1), MANY_PAGES, "{lost}");
            answer(&mut cluster, 1, &report, answered);
            let left = match answered {
                HeldAnswer::Keep => MANY_PAGES,
                HeldAnswer::Remove => 0,
            };
            assert_eq!(unsent(&mut cluster, 1), left, "{lost}");
            cluster.settle();
            assert_eq!(unsent(&mut cluster, 1), 0, "{lost}");
        }
    }
}

#[test]
fn an_ordinary_deletion_goes_through_until_it_is_of_many_pages() {
    for pages in [1, MANY_PAGES - 1] {
        let mut cluster = synced(2, MANY_PAGES + 2);
        delete_pages(cluster.device(0), pages);
        cluster.sync(0);
        let report = cluster.sync(1);
        assert_eq!((report.removed.len(), report.held.len()), (pages, 0));
        cluster.settle();
        cluster.assert_converged();
    }
}

#[test]
fn a_deletion_of_many_pages_waits_for_the_answer() {
    for answered in [HeldAnswer::Keep, HeldAnswer::Remove] {
        let mut cluster = synced(2, MANY_PAGES + 2);
        delete_pages(cluster.device(0), MANY_PAGES);
        cluster.sync(0);
        for _ in 0..2 {
            let report = cluster.sync(1);
            assert_eq!((report.removed.len(), report.held.len()), (0, MANY_PAGES));
            assert!(!report.went_back);
        }
        let report = cluster.sync(1);
        answer(&mut cluster, 1, &report, answered);
        cluster.settle();
        cluster.assert_converged();
        let left = if answered == HeldAnswer::Keep {
            MANY_PAGES + 2
        } else {
            2
        };
        assert_eq!(cluster.server_files().len(), left);
    }
}

// Nine of the ten are edited here, so only one would go.
#[test]
fn edited_pages_dont_count_as_removed() {
    let mut cluster = synced(2, MANY_PAGES);
    delete_pages(cluster.device(0), MANY_PAGES);
    cluster.sync(0);
    for n in 1..MANY_PAGES {
        put(cluster.device(1), &page(n), "edited\n");
    }
    let report = cluster.sync(1);
    assert_eq!((report.removed.len(), report.held.len()), (1, 0));
}

#[test]
fn a_page_edited_before_the_answer_stays() {
    let mut cluster = synced(1, 5);
    empty_server(&mut cluster);
    let report = cluster.sync(0);
    put(cluster.device(0), &page(0), "edited since\n");
    answer(&mut cluster, 0, &report, HeldAnswer::Remove);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), [&page(0)]);
}

// The page's folder is renamed here first, which mustn't make its deleted sub-pages new ones.
#[test]
fn many_sub_pages_deleted_before_a_case_only_move_wait_too() {
    for answered in [HeldAnswer::Keep, HeldAnswer::Remove] {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "plan.md", "# Plan\n");
        for n in 0..MANY_PAGES {
            put(cluster.device(0), &format!("plan/{}", page(n)), "text\n");
        }
        cluster.settle();
        for n in 0..MANY_PAGES {
            delete(cluster.device(0), &format!("plan/{}", page(n)));
        }
        let device = cluster.device(0);
        let current = rev(device, "plan.md");
        device
            .move_note(&path("plan.md"), &path("Plan.md"), &current, &human())
            .unwrap();
        cluster.sync(0);
        cluster.sync(0);
        let report = cluster.sync(1);
        assert_eq!((report.removed.len(), report.held.len()), (0, MANY_PAGES));
        assert_eq!(files(cluster.device(1)).len(), MANY_PAGES + 1);
        assert_eq!(cluster.server_files().len(), 1);

        answer(&mut cluster, 1, &report, answered);
        cluster.settle();
        cluster.assert_converged();
        let left = if answered == HeldAnswer::Keep {
            MANY_PAGES
        } else {
            0
        };
        assert_eq!(cluster.server_files().len(), left + 1);
    }
}

#[test]
fn the_app_hears_of_a_server_that_went_back_until_it_has_dealt_with_it() {
    let mut cluster = synced(1, 0);
    put(cluster.device(0), "a.md", "text\n");
    cluster.settle();
    let went_back = |cluster: &mut Cluster| {
        let transport = DirectTransport::new(&cluster.server, USER);
        server_went_back(&mut cluster.devices[0].vault, &transport).unwrap()
    };
    assert!(!went_back(&mut cluster));
    empty_server(&mut cluster);
    assert!(went_back(&mut cluster));
    let report = cluster.sync(0);
    answer(&mut cluster, 0, &report, HeldAnswer::Remove);
    cluster.settle();
    assert!(went_back(&mut cluster));
    cluster.device(0).went_back_handled().unwrap();
    assert!(!went_back(&mut cluster));
}
