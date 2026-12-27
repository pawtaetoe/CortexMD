// Sync asks before it removes many pages, and before it removes any once the server went back:
// restored from a backup, or set up again (docs/02 §4, Asking Before Removing).

mod sync_common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sync_common::{Cluster, USER, files, human, open, path, put, rev, sync_over, text};
use vault_core::{
    Actor, ActorKind, DirectTransport, ErrorCode, HeldAnswer, MANY_PAGES, Manifest, Pushed,
    RemoteError, RemoteFile, RevHash, SyncReport, SyncTransport, Vault, VaultPath,
    server_went_back, unsent_files,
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

const V1: &str = "v1\n";
const LAPTOP: &str = "from the laptop after the backup\n";
const PHONE: &str = "from the phone after the restore\n";
const COPY: &str = "plan.conflict-alice-d1.md";

// The server is back at v1 of `plan.md`. Device 1, the laptop, synced its own version after the
// backup and `rounds` more times; device 0, the phone, has replaced v1 since the restore.
fn replaced_since_the_restore(rounds: usize) -> Cluster {
    let backup = tempfile::tempdir().unwrap().keep().join("vault");
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", V1);
    cluster.settle();
    back_up(&mut cluster, &backup);
    put(cluster.device(1), "plan.md", LAPTOP);
    for _ in 0..=rounds {
        cluster.sync(1);
    }
    swap_server(&mut cluster, || open(&backup));
    put(cluster.device(0), "plan.md", PHONE);
    assert_eq!(cluster.sync(0).pushed, ["plan.md"]);
    cluster
}

fn assert_both_kept(cluster: &mut Cluster) {
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), [COPY, "plan.md"]);
    assert_eq!(server["plan.md"], PHONE.as_bytes());
    assert_eq!(server[COPY], LAPTOP.as_bytes());
    assert!(!cluster.sync(1).went_back);
}

#[test]
fn an_edit_lost_in_a_restore_goes_to_a_copy_once_its_page_changed_there() {
    for rounds in [0, 1] {
        let mut cluster = replaced_since_the_restore(rounds);
        let report = cluster.sync(1);
        assert!(report.went_back, "{rounds}");
        assert_eq!(report.conflict_copies, [COPY], "{rounds}");
        assert_both_kept(&mut cluster);
    }
}

// Device 1 has the version of `at` written after the backup, and never had the backup's.
fn back_at_a_version_never_seen(at: &str) -> Cluster {
    let backup = tempfile::tempdir().unwrap().keep().join("vault");
    let mut cluster = synced(2, 1);
    put(cluster.device(0), at, "backed up\n");
    cluster.sync(0);
    back_up(&mut cluster, &backup);
    put(cluster.device(0), at, "after the backup\n");
    cluster.sync(0);
    cluster.sync(1);
    swap_server(&mut cluster, || open(&backup));
    cluster
}

#[test]
fn a_lost_version_goes_to_a_copy_where_the_backups_was_never_seen() {
    let mut cluster = back_at_a_version_never_seen(&page(0));
    let report = cluster.sync(1);
    let [copy] = &report.conflict_copies[..] else {
        panic!("{report:?}");
    };
    let device = cluster.device(1);
    assert_eq!(text(device, copy).unwrap(), "after the backup\n");
    assert_eq!(text(device, &page(0)).unwrap(), "backed up\n");
}

// Sent as an edit, each would get a copy, as neither merges.
#[test]
fn a_lost_attachment_or_views_file_is_pulled_without_a_copy() {
    for at in [".attachments/abc123.png", "page-0.views.yaml"] {
        let mut cluster = back_at_a_version_never_seen(at);
        let report = cluster.sync(1);
        assert!(report.went_back, "{at}");
        assert_eq!(report.pulled, [at]);
        assert_eq!(report.conflict_copies, Vec::<String>::new(), "{at}");
        assert_eq!(text(cluster.device(1), at).unwrap(), "backed up\n");
    }
}

#[test]
fn a_page_the_restored_server_knows_takes_its_changes_without_a_copy() {
    let backup = tempfile::tempdir().unwrap().keep().join("vault");
    let mut cluster = synced(2, 1);
    back_up(&mut cluster, &backup);
    put(cluster.device(1), "after.md", "written after the backup\n");
    cluster.sync(1);
    swap_server(&mut cluster, || open(&backup));
    put(cluster.device(0), &page(0), "changed since\n");
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(held(&report), ["after.md"]);
    assert_eq!(report.conflict_copies, Vec::<String>::new());
    assert_eq!(
        text(cluster.device(1), &page(0)).unwrap(),
        "changed since\n"
    );
    // Matched now, so its next change is an ordinary one, though the question still stands.
    put(cluster.device(0), &page(0), "changed again\n");
    cluster.sync(0);
    assert_eq!(cluster.sync(1).pulled, [page(0)]);
}

// The server, refusing every push with `refuses`, or showing each page as `shows` as a guest
// sees it: always in a full manifest, whose hashes change without a new `seq`.
struct Altered<'a> {
    server: DirectTransport<'a>,
    refuses: Option<ErrorCode>,
    shows: Option<&'a str>,
}

impl SyncTransport for Altered<'_> {
    fn manifest(&self, since: i64, epoch: Option<&str>) -> Result<Manifest, RemoteError> {
        let Some(shown) = self.shows else {
            return self.server.manifest(since, epoch);
        };
        let mut manifest = self.server.manifest(0, None)?;
        for entry in &mut manifest.entries {
            entry.hash = Some(RevHash::of(shown.as_bytes()).as_str().to_owned());
        }
        Ok(manifest)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        let file = self.server.get_file(path)?;
        Ok(match self.shows {
            Some(shown) => RemoteFile {
                bytes: shown.as_bytes().to_vec(),
                hash: RevHash::of(shown.as_bytes()),
                seq: file.seq,
            },
            None => file,
        })
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        match self.refuses {
            Some(code) => Err(RemoteError::Refused {
                code,
                message: "refused".to_owned(),
                current: None,
            }),
            None => self.server.put_file(path, bytes, base),
        }
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        self.server.delete_file(path, base)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        self.server.move_file(from, to)
    }
}

fn sync_altered(
    cluster: &mut Cluster,
    refuses: Option<ErrorCode>,
    shows: Option<&str>,
) -> SyncReport {
    let transport = Altered {
        server: DirectTransport::new(&cluster.server, USER),
        refuses,
        shows,
    };
    sync_over(&mut cluster.devices[1], &transport)
}

#[test]
fn someone_who_cant_write_takes_the_restored_servers_version() {
    let mut cluster = back_at_a_version_never_seen(&page(0));
    let denied = Some(ErrorCode::PolicyDenied);
    let report = sync_altered(&mut cluster, denied, None);
    assert!(report.went_back);
    assert_eq!(report.pulled, [page(0)]);
    assert_eq!((report.failed, report.conflict_copies), (vec![], vec![]));
    assert_eq!(text(cluster.device(1), &page(0)).unwrap(), "backed up\n");
    let next = sync_altered(&mut cluster, denied, None);
    assert!(next.is_quiet() && !next.went_back);
}

#[test]
fn an_edit_a_restored_server_refused_for_now_is_sent_again() {
    let mut cluster = replaced_since_the_restore(1);
    let report = sync_altered(&mut cluster, Some(ErrorCode::Internal), None);
    assert_eq!(report.failed, [("plan.md".to_owned(), ErrorCode::Internal)]);
    assert_eq!(text(cluster.device(1), "plan.md").unwrap(), LAPTOP);
    assert_eq!(cluster.sync(1).conflict_copies, [COPY]);
    assert_both_kept(&mut cluster);
}

#[test]
fn a_page_a_guest_sees_otherwise_doesnt_look_like_a_restored_server() {
    let mut cluster = synced(2, 1);
    for shown in ["with a link\n", "with the link hidden\n"] {
        let report = sync_altered(&mut cluster, None, Some(shown));
        assert!(!report.went_back);
        assert_eq!(report.pulled, [page(0)]);
    }
}

// Pulled before the server has logged that change.
#[test]
fn a_page_another_app_changed_on_the_server_doesnt_look_like_a_restored_server() {
    let mut cluster = synced(2, 1);
    put(cluster.device(0), &page(0), "synced\n");
    cluster.sync(0);
    let on_server = cluster.server.lock().unwrap().root().join(page(0));
    fs::write(on_server, "by another app\n").unwrap();
    for _ in 0..2 {
        assert!(!cluster.sync(1).went_back);
        assert_eq!(
            text(cluster.device(1), &page(0)).unwrap(),
            "by another app\n"
        );
    }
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
