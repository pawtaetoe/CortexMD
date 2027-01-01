// Sync scenarios between one server vault and client vaults (docs/02 §4).

mod sync_common;

use std::cell::{Cell, RefCell};
use std::fs;

use sync_common::{Cluster, USER, files, human, open, path, put, rev, sync_over, text};
use vault_core::{
    Actor, ActorKind, Base, DirectTransport, ErrorCode, HeldAnswer, Manifest, Pushed, RemoteError,
    RemoteFile, RevHash, SyncDevice, SyncError, SyncReport, SyncStep, SyncTransport, SyncVault,
    Vault, VaultPath, sync_once,
};

#[test]
fn a_first_sync_pulls_the_servers_files_and_pushes_the_devices() {
    let mut cluster = Cluster::new(1);
    put(
        &mut cluster.server.lock().unwrap(),
        "server.md",
        "# Server\n",
    );
    put(cluster.device(0), "device.md", "# Device\n");
    let report = cluster.sync(0);
    assert!(report.full);
    assert_eq!(report.pulled, ["server.md"]);
    assert_eq!(report.pushed, ["device.md"]);
    cluster.settle();
    cluster.assert_converged();
}

#[test]
fn concurrent_appends_to_one_note_merge_with_the_servers_first() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "inbox.md", "# Inbox\n- 09:00 one\n");
    cluster.settle();
    let base = text(cluster.device(0), "inbox.md").unwrap();
    put(
        cluster.device(0),
        "inbox.md",
        &format!("{base}- 09:05 first\n"),
    );
    put(
        cluster.device(1),
        "inbox.md",
        &format!("{base}- 09:06 second\n"),
    );
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(report.merged, ["inbox.md"]);
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(
        text(cluster.device(1), "inbox.md").unwrap(),
        "# Inbox\n- 09:00 one\n- 09:05 first\n- 09:06 second\n",
    );
}

const BLOCK: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] On the page (`mode: comment_only` · `status: open`)\n> **bob:** Hi.\n<!-- cortex-review:end -->\n";

#[test]
fn a_first_comment_stays_last_when_another_device_appends() {
    // Which device reaches the server first.
    for first in [0, 1] {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "plan.md", "# Plan\n");
        cluster.settle();
        put(cluster.device(0), "plan.md", &format!("# Plan\n\n{BLOCK}"));
        put(cluster.device(1), "plan.md", "# Plan\n\nAppended.\n");
        cluster.sync(first);
        assert_eq!(cluster.sync(1 - first).merged, ["plan.md"]);
        cluster.settle();
        cluster.assert_converged();
        assert_eq!(
            text(cluster.device(first), "plan.md").unwrap(),
            format!("# Plan\n\nAppended.\n\n{BLOCK}"),
        );
        assert!(cluster.sync(0).is_quiet() && cluster.sync(1).is_quiet());
    }
}

#[test]
fn two_first_comments_conflict_and_both_are_kept() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "# Plan\n");
    cluster.settle();
    let (ours, theirs) = (
        format!("# Plan\n\n{BLOCK}"),
        format!("# Plan\n\n{}", BLOCK.replace("Hi", "Yo")),
    );
    put(cluster.device(0), "plan.md", &ours);
    put(cluster.device(1), "plan.md", &theirs);
    cluster.settle();
    cluster.assert_converged();
    let device = cluster.device(0);
    assert_eq!(text(device, "plan.md").unwrap(), ours);
    assert_eq!(text(device, "plan.conflict-alice-d1.md").unwrap(), theirs);
}

#[test]
fn overlapping_edits_keep_the_servers_version_and_a_conflict_copy() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "# Plan\nship friday\n");
    cluster.settle();
    put(cluster.device(0), "plan.md", "# Plan\nship monday\n");
    put(cluster.device(1), "plan.md", "# Plan\nship tuesday\n");
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(report.conflict_copies, ["plan.conflict-alice-d1.md"]);
    let device = cluster.device(1);
    assert_eq!(text(device, "plan.md").unwrap(), "# Plan\nship monday\n");
    assert_eq!(
        text(device, "plan.conflict-alice-d1.md").unwrap(),
        "# Plan\nship tuesday\n",
    );
    cluster.settle();
    cluster.assert_converged();
}

#[test]
fn a_conflict_copy_of_a_page_with_outside_text_is_flagged_here_and_on_the_server() {
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "plan.md", "# Plan\nship friday\n");
    let marked = |vault: &mut Vault| vault.mark_external(&path("plan.md"), &human()).unwrap();
    marked(cluster.device(0));
    cluster.settle();
    marked(&mut cluster.server.lock().unwrap());
    let edited = |vault: &mut Vault, day: &str| {
        let edited = text(vault, "plan.md").unwrap().replace("friday", day);
        put(vault, "plan.md", &edited);
    };
    edited(&mut cluster.server.lock().unwrap(), "monday");
    edited(cluster.device(0), "tuesday");
    let report = cluster.sync(0);
    assert_eq!(report.conflict_copies, ["plan.conflict-alice-d0.md"]);
    cluster.settle();
    cluster.assert_converged();
    let flagged = |vault: &Vault| {
        vault
            .is_external(&path("plan.conflict-alice-d0.md"))
            .unwrap()
    };
    assert!(flagged(cluster.device(0)));
    assert!(flagged(&cluster.server.lock().unwrap()));
}

// The page's id finds it for its shared links, so only the page holds it.
#[test]
fn a_conflict_copy_never_holds_its_pages_id() {
    let mut cluster = Cluster::new(2);
    let page = |line: &str| format!("---\nid: abc\ntitle: Plan\n---\nship {line}\n");
    put(cluster.device(0), "plan.md", &page("friday"));
    cluster.settle();
    put(cluster.device(0), "plan.md", &page("monday"));
    put(cluster.device(1), "plan.md", &page("tuesday"));
    cluster.settle();
    cluster.assert_converged();
    let device = cluster.device(1);
    assert_eq!(text(device, "plan.md").unwrap(), page("monday"));
    assert_eq!(
        text(device, "plan.conflict-alice-d1.md").unwrap(),
        "---\ntitle: Plan\n---\nship tuesday\n",
    );
}

#[test]
fn a_second_conflict_never_replaces_the_first_copy() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "a\n");
    cluster.settle();
    for (theirs, mine) in [("b\n", "c\n"), ("d\n", "e\n")] {
        put(cluster.device(0), "plan.md", theirs);
        put(cluster.device(1), "plan.md", mine);
        cluster.settle();
    }
    let device = cluster.device(1);
    assert_eq!(text(device, "plan.conflict-alice-d1.md").unwrap(), "c\n");
    assert_eq!(text(device, "plan.conflict-alice-d1-2.md").unwrap(), "e\n");
    cluster.assert_converged();
}

// 75 characters of folders, 219 bytes.
#[test]
fn a_conflict_deep_in_thai_folders_gets_its_copy() {
    let folder = "แผนงานโครงการใหญ่ประจำปี/".repeat(3);
    let page = format!("{folder}แผน.md");
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), &page, "ship friday\n");
    cluster.settle();
    put(cluster.device(0), &page, "ship monday\n");
    put(cluster.device(1), &page, "ship tuesday\n");
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server[&page], b"ship monday\n");
    let copy = format!("{folder}แผน.conflict-alice-d1.md");
    assert_eq!(server[&copy], b"ship tuesday\n");
}

// Edits `page` on both devices so that device 1 needs a copy it can't name, then syncs both:
// device 1 keeps its text, says so, and syncs its other pages both ways.
fn conflict_without_a_copy(cluster: &mut Cluster, page: &str) {
    put(cluster.device(0), page, "theirs last\n");
    put(cluster.device(0), "zz-theirs.md", "sorts after\n");
    cluster.sync(0);
    put(cluster.device(1), page, "mine last\n");
    put(cluster.device(1), "zz-mine.md", "sorts after\n");
    let before = files(cluster.device(1)).len();
    let report = cluster.sync(1);
    assert_eq!(report.failed, [(page.to_owned(), ErrorCode::Conflict)]);
    let unsaved: Vec<_> = report.unsaved.iter().map(|(path, _)| path).collect();
    assert_eq!(unsaved, [page]);
    assert!(report.conflict_copies.is_empty());
    assert_eq!(report.pushed, ["zz-mine.md"]);
    assert_eq!(report.pulled, ["zz-theirs.md"]);
    assert_eq!(files(cluster.device(1)).len(), before + 1);
    // The next round leaves both versions alone too.
    assert_eq!(cluster.sync(1).unsaved, report.unsaved);
    assert_eq!(text(cluster.device(1), page).unwrap(), "mine last\n");
    assert_eq!(cluster.server_files()[page], b"theirs last\n");
}

#[test]
fn a_conflict_with_every_copy_name_taken_waits_for_one_to_go() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "base\n");
    cluster.settle();
    for n in 0..20 {
        put(cluster.device(0), "plan.md", &format!("theirs {n}\n"));
        put(cluster.device(1), "plan.md", &format!("mine {n}\n"));
        cluster.settle();
    }
    conflict_without_a_copy(&mut cluster, "plan.md");

    let resolved = path("plan.conflict-alice-d1-7.md");
    let device = cluster.device(1);
    let current = rev(device, resolved.as_str());
    device.bin_page(&resolved, &current, &human()).unwrap();
    cluster.sync(1);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server["plan.md"], b"theirs last\n");
    assert_eq!(server[resolved.as_str()], b"mine last\n");
}

#[test]
fn a_conflict_in_a_folder_too_long_for_a_copy_leaves_the_rest_syncing() {
    // 229 of the 240 characters.
    let page = format!("{}/{}/plan.md", "x".repeat(110), "y".repeat(110));
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), &page, "base\n");
    cluster.settle();
    conflict_without_a_copy(&mut cluster, &page);
}

#[test]
fn the_same_new_path_on_two_devices_keeps_both() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "idea.md", "first\n");
    put(cluster.device(1), "idea.md", "second\n");
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server["idea.md"], b"first\n");
    assert_eq!(server["idea.conflict-alice-d1.md"], b"second\n");
}

#[test]
fn an_edit_wins_over_a_delete_made_first() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "note.md", "keep\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "note.md");
    device
        .bin_page(&path("note.md"), &current, &human())
        .unwrap();
    put(cluster.device(1), "note.md", "keep\nedited\n");
    cluster.sync(0);
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files()["note.md"], b"keep\nedited\n");
}

#[test]
fn an_edit_wins_over_a_delete_made_after() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "note.md", "keep\n");
    cluster.settle();
    put(cluster.device(1), "note.md", "keep\nedited\n");
    cluster.sync(1);
    let device = cluster.device(0);
    let current = rev(device, "note.md");
    device
        .bin_page(&path("note.md"), &current, &human())
        .unwrap();
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files()["note.md"], b"keep\nedited\n");
}

#[test]
fn an_unedited_note_deleted_elsewhere_is_removed_here() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "note.md", "gone\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "note.md");
    device
        .bin_page(&path("note.md"), &current, &human())
        .unwrap();
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(report.removed, ["note.md"]);
    cluster.assert_converged();
    assert!(cluster.server_files().is_empty());
}

#[test]
fn a_rename_and_an_edit_made_elsewhere_meet_in_one_note() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "draft.md", "# Draft\nline\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "draft.md");
    device
        .move_note(&path("draft.md"), &path("final.md"), &current, &human())
        .unwrap();
    put(cluster.device(1), "draft.md", "# Draft\nline\nedited\n");
    cluster.sync(1);
    let report = cluster.sync(0);
    assert_eq!(
        report.moves_sent,
        [("draft.md".to_owned(), "final.md".to_owned())]
    );
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), ["final.md"]);
    assert_eq!(server["final.md"], b"# Draft\nline\nedited\n");
}

#[test]
fn an_edit_and_a_rename_made_elsewhere_meet_in_one_note() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "draft.md", "# Draft\nline\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "draft.md");
    device
        .move_note(&path("draft.md"), &path("final.md"), &current, &human())
        .unwrap();
    cluster.sync(0);
    put(cluster.device(1), "draft.md", "# Draft\nline\nedited\n");
    let report = cluster.sync(1);
    assert_eq!(
        report.moved_here,
        [("draft.md".to_owned(), "final.md".to_owned())]
    );
    assert_eq!(report.pushed, ["final.md"]);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), ["final.md"]);
    assert_eq!(server["final.md"], b"# Draft\nline\nedited\n");
}

// Moves `from` to `to` on device `n` as the user would.
fn rename(cluster: &mut Cluster, n: usize, from: &str, to: &str) {
    let device = cluster.device(n);
    let current = rev(device, from);
    device
        .move_note(&path(from), &path(to), &current, &human())
        .unwrap();
}

#[test]
fn two_renames_of_one_note_keep_the_first_and_the_losers_edits() {
    // Each device renames x.md and the loser appends; whichever syncs first wins.
    for (first, second, kept) in [(0, 1, "a.md"), (1, 0, "b.md")] {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "x.md", "# X\nline\n");
        cluster.settle();
        rename(&mut cluster, 0, "x.md", "a.md");
        rename(&mut cluster, 1, "x.md", "b.md");
        let lost = ["a.md", "b.md"][second];
        put(cluster.device(second), lost, "# X\nline\nmine\n");
        cluster.sync(first);
        let report = cluster.sync(second);
        assert!(report.moves_sent.is_empty());
        assert_eq!(report.moved_here, [(lost.to_owned(), kept.to_owned())]);
        assert_eq!(report.pushed, [kept]);
        cluster.settle();
        cluster.assert_converged();
        let server = cluster.server_files();
        assert_eq!(server.keys().collect::<Vec<_>>(), [kept]);
        assert_eq!(server[kept], b"# X\nline\nmine\n");
    }
}

#[test]
fn two_renames_with_edits_on_both_sides_merge_in_the_winner() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "x.md", "# X\na\nb\nc\n");
    cluster.settle();
    rename(&mut cluster, 0, "x.md", "a.md");
    put(cluster.device(0), "a.md", "# X\nA\nb\nc\n");
    rename(&mut cluster, 1, "x.md", "b.md");
    put(cluster.device(1), "b.md", "# X\na\nb\nC\n");
    cluster.sync(1);
    let report = cluster.sync(0);
    assert_eq!(report.moved_here, [("a.md".to_owned(), "b.md".to_owned())]);
    assert_eq!(report.merged, ["b.md"]);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), ["b.md"]);
    assert_eq!(server["b.md"], b"# X\nA\nb\nC\n");
}

#[test]
fn two_renames_with_overlapping_edits_keep_a_conflict_copy_at_the_winner() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "x.md", "# X\nship friday\n");
    cluster.settle();
    rename(&mut cluster, 0, "x.md", "a.md");
    put(cluster.device(0), "a.md", "# X\nship monday\n");
    rename(&mut cluster, 1, "x.md", "b.md");
    put(cluster.device(1), "b.md", "# X\nship tuesday\n");
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(report.conflict_copies, ["a.conflict-alice-d1.md"]);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(
        server.keys().collect::<Vec<_>>(),
        ["a.conflict-alice-d1.md", "a.md"]
    );
    assert_eq!(server["a.md"], b"# X\nship monday\n");
    assert_eq!(server["a.conflict-alice-d1.md"], b"# X\nship tuesday\n");
}

#[test]
fn two_renames_to_the_same_path_merge_as_one_note() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "x.md", "# X\na\nb\nc\n");
    cluster.settle();
    rename(&mut cluster, 0, "x.md", "a.md");
    put(cluster.device(0), "a.md", "# X\nA\nb\nc\n");
    rename(&mut cluster, 1, "x.md", "a.md");
    put(cluster.device(1), "a.md", "# X\na\nb\nC\n");
    cluster.sync(0);
    let report = cluster.sync(1);
    assert_eq!(report.merged, ["a.md"]);
    assert!(report.conflict_copies.is_empty());
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), ["a.md"]);
    assert_eq!(server["a.md"], b"# X\nA\nb\nC\n");
}

#[test]
fn a_move_with_sub_pages_and_links_syncs_as_moves_and_edits() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "a.md", "# A\n");
    put(cluster.device(0), "a/child.md", "# Child\n");
    put(cluster.device(0), "ref.md", "see [[a/child]]\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "a.md");
    device
        .move_note(&path("a.md"), &path("b.md"), &current, &human())
        .unwrap();
    let report = cluster.sync(0);
    assert_eq!(report.moves_sent.len(), 2);
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(
        server.keys().collect::<Vec<_>>(),
        ["b.md", "b/child.md", "ref.md"]
    );
    assert_eq!(server["ref.md"], b"see [[b/child]]\n");
}

#[test]
fn attachments_never_merge_and_keep_a_conflict_copy() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), ".attachments/abc123.png", "v1");
    cluster.settle();
    put(cluster.device(0), ".attachments/abc123.png", "v2");
    put(cluster.device(1), ".attachments/abc123.png", "v3");
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server[".attachments/abc123.png"], b"v2");
    assert_eq!(server[".attachments/abc123.conflict-alice-d1.png"], b"v3");
}

#[test]
fn a_lost_server_state_makes_devices_resync_without_resurrecting_deletes() {
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "kept.md", "kept\n");
    put(cluster.device(0), "deleted.md", "deleted\n");
    cluster.settle();
    put(cluster.device(0), "new.md", "offline\n");
    // The server comes back without its state and without `deleted.md`.
    let root = {
        let server = cluster.server.lock().unwrap();
        server.root().to_path_buf()
    };
    let replaced = std::mem::replace(
        &mut *cluster.server.lock().unwrap(),
        open(&tempdir_for_swap()),
    );
    drop(replaced);
    fs::remove_file(root.join("deleted.md")).unwrap();
    fs::remove_dir_all(root.join(".cortex")).unwrap();
    let mut server = open(&root);
    server.serve_sync().unwrap();
    *cluster.server.lock().unwrap() = server;

    let report = cluster.sync(0);
    assert!(report.full);
    assert_eq!(report.pushed, ["new.md"]);
    // Without its state the server can't tell a deletion from a loss, so the user does.
    let held: Vec<_> = report.held.iter().map(|held| &*held.path).collect();
    assert_eq!(held, ["deleted.md"]);
    let sync = Actor::new(USER, ActorKind::Sync);
    let device = cluster.device(0);
    device
        .answer_held(&report.held, HeldAnswer::Remove, &sync)
        .unwrap();
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server.keys().collect::<Vec<_>>(), ["kept.md", "new.md"]);
}

// A vault to hold the server's slot while its folder is swapped; kept for the test run.
fn tempdir_for_swap() -> std::path::PathBuf {
    let dir = tempfile::tempdir().unwrap();
    dir.keep()
}

// Writes `typed` to the device's file outside the vault when the engine fetches it.
struct TypingDuringPull<'a> {
    inner: DirectTransport<'a>,
    file: std::path::PathBuf,
    typed: &'a str,
    done: Cell<bool>,
}

impl SyncTransport for TypingDuringPull<'_> {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        self.inner.manifest(since, epoch, newest)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        if !self.done.replace(true) {
            fs::write(&self.file, self.typed).unwrap();
        }
        self.inner.get_file(path)
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        self.inner.put_file(path, bytes, base)
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        self.inner.delete_file(path, base)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        self.inner.move_file(from, to)
    }
}

#[test]
fn a_pull_never_overwrites_typing_that_landed_meanwhile() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "note.md", "one\n");
    cluster.settle();
    put(cluster.device(0), "note.md", "one\ntwo\n");
    cluster.sync(0);
    let file = cluster.device(1).root().join("note.md");
    let transport = TypingDuringPull {
        inner: DirectTransport::new(&cluster.server, USER),
        file,
        typed: "zero\none\n",
        done: Cell::new(false),
    };
    let report = sync_over(&mut cluster.devices[1], &transport);
    assert_eq!(report.skipped, ["note.md"]);
    assert!(report.pulled.is_empty());
    assert_eq!(text(cluster.device(1), "note.md").unwrap(), "zero\none\n");
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files()["note.md"], b"zero\none\ntwo\n");
}

#[cfg(unix)]
#[test]
fn a_pull_that_cannot_be_written_never_pushes_the_old_text() {
    use std::os::unix::fs::PermissionsExt;

    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "work/plan.md", "old\n");
    cluster.settle();
    put(cluster.device(0), "work/plan.md", "new, from device 0\n");
    cluster.sync(0);
    let folder = cluster.device(1).root().join("work");
    let set = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    set(0o555);
    // Root may write anyway, so there is nothing to test.
    let writable = fs::write(folder.join("probe"), "").is_ok();
    let failed = !writable && {
        let device = &mut cluster.devices[1];
        let who = SyncDevice {
            device_id: &device.id,
            user: USER,
        };
        let transport = DirectTransport::new(&cluster.server, USER);
        sync_once(&mut device.vault, &transport, who).is_err()
    };
    set(0o755);
    if writable {
        return;
    }
    assert!(failed);
    assert_eq!(text(cluster.device(1), "work/plan.md").unwrap(), "old\n");
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(
        cluster.server_files()["work/plan.md"],
        b"new, from device 0\n"
    );
}

// What the user does on the device while a round waits on the server.
type Typing = Box<dyn FnOnce(&mut Vault)>;

// Runs a round's steps as an app's vault thread would: notes while one holds the vault,
// and first runs any user action the transport armed while the server was being asked.
struct Stepped<'a> {
    vault: &'a mut Vault,
    holding: &'a Cell<bool>,
    steps: &'a Cell<usize>,
    armed: &'a RefCell<Option<Typing>>,
}

impl SyncVault for Stepped<'_> {
    fn step(&mut self, step: SyncStep) -> Result<(), SyncError> {
        if let Some(typing) = self.armed.borrow_mut().take() {
            typing(self.vault);
        }
        self.holding.set(true);
        step(self.vault);
        self.holding.set(false);
        self.steps.set(self.steps.get() + 1);
        Ok(())
    }
}

// The server, asked only while no step holds the vault; the first file fetched, or the
// manifest with `at_manifest`, arms `typing` for the next step.
struct Watching<'a> {
    inner: DirectTransport<'a>,
    holding: &'a Cell<bool>,
    typing: RefCell<Option<Typing>>,
    at_manifest: bool,
    armed: &'a RefCell<Option<Typing>>,
}

impl Watching<'_> {
    fn asked(&self) {
        assert!(
            !self.holding.get(),
            "the server was asked while the vault was held"
        );
    }

    fn arm(&self) {
        if let Some(typing) = self.typing.borrow_mut().take() {
            *self.armed.borrow_mut() = Some(typing);
        }
    }
}

impl SyncTransport for Watching<'_> {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        self.asked();
        if self.at_manifest {
            self.arm();
        }
        self.inner.manifest(since, epoch, newest)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        self.asked();
        self.arm();
        self.inner.get_file(path)
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        self.asked();
        self.inner.put_file(path, bytes, base)
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        self.asked();
        self.inner.delete_file(path, base)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        self.asked();
        self.inner.move_file(from, to)
    }
}

// One round on device `n` through `Stepped` and `Watching`, with `typing` armed; the
// number of steps it took.
fn stepped_round(cluster: &mut Cluster, n: usize, typing: Option<Typing>) -> (SyncReport, usize) {
    stepped_round_at(cluster, n, typing, false)
}

fn stepped_round_at(
    cluster: &mut Cluster,
    n: usize,
    typing: Option<Typing>,
    at_manifest: bool,
) -> (SyncReport, usize) {
    let (holding, steps, armed) = (Cell::new(false), Cell::new(0), RefCell::new(None));
    let transport = Watching {
        inner: DirectTransport::new(&cluster.server, USER),
        holding: &holding,
        typing: RefCell::new(typing),
        at_manifest,
        armed: &armed,
    };
    let device = &mut cluster.devices[n];
    let who = SyncDevice {
        device_id: &device.id,
        user: USER,
    };
    let mut stepped = Stepped {
        vault: &mut device.vault,
        holding: &holding,
        steps: &steps,
        armed: &armed,
    };
    let report = sync_once(&mut stepped, &transport, who).unwrap();
    (report, steps.get())
}

#[test]
fn the_server_is_never_asked_while_a_step_holds_the_vault() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "# Plan\nship friday\n");
    put(cluster.device(1), "trip.md", "# Trip\n");
    cluster.settle();
    put(cluster.device(0), "plan.md", "# Plan\nship monday\n");
    put(cluster.device(1), "plan.md", "# Plan\nship tuesday\n");
    put(cluster.device(1), "new.md", "# New\n");
    cluster.sync(0);
    let (report, steps) = stepped_round(&mut cluster, 1, None);
    assert_eq!(report.conflict_copies, ["plan.conflict-alice-d1.md"]);
    assert_eq!(report.pushed, ["new.md"]);
    // Cursor, moves, the file list, a decision per path and the writes: many short steps.
    assert!(steps > 5, "{steps} steps");
    cluster.settle();
    cluster.assert_converged();
}

#[test]
fn a_save_and_a_move_between_steps_sync_on_the_next_round() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "plan.md", "# Plan\na\nb\nc\n");
    put(cluster.device(0), "other.md", "# Other\n");
    cluster.settle();
    put(cluster.device(1), "plan.md", "# Plan\nA\nb\nc\n");
    cluster.sync(1);
    // While device 0 fetches the server's plan, the user edits it and moves another page.
    let typing: Typing = Box::new(|vault| {
        put(vault, "plan.md", "# Plan\na\nb\nC\n");
        let current = rev(vault, "other.md");
        vault
            .move_note(&path("other.md"), &path("moved.md"), &current, &human())
            .unwrap();
    });
    let (report, _) = stepped_round(&mut cluster, 0, Some(typing));
    assert_eq!(report.skipped, ["plan.md"]);
    assert_eq!(
        text(cluster.device(0), "plan.md").unwrap(),
        "# Plan\na\nb\nC\n"
    );
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    assert_eq!(server["plan.md"], b"# Plan\nA\nb\nC\n");
    assert_eq!(server.keys().collect::<Vec<_>>(), ["moved.md", "plan.md"]);
}

// Moves `import/travel` with its sub-page out of `import`, as dragging it does; the sub-page's
// link to itself is rewritten, so its text changes too.
fn drag_travel_out() -> Typing {
    Box::new(|vault| {
        let current = rev(vault, "import/travel.md");
        let (from, to) = (path("import/travel.md"), path("travel.md"));
        vault.move_note(&from, &to, &current, &human()).unwrap();
    })
}

fn with_travel() -> Cluster {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "import/travel.md", "# Travel\n");
    let trip = "# Trip\n\n[[import/travel/trip]]\n";
    put(cluster.device(0), "import/travel/trip.md", trip);
    cluster.settle();
    cluster
}

fn assert_travel_moved(cluster: &mut Cluster) {
    cluster.settle();
    cluster.assert_converged();
    let server = cluster.server_files();
    let pages = server.keys().collect::<Vec<_>>();
    assert_eq!(pages, ["travel.md", "travel/trip.md"]);
}

#[test]
fn a_page_moved_while_a_round_runs_doesnt_come_back_where_it_was() {
    let mut cluster = with_travel();
    stepped_round_at(&mut cluster, 0, Some(drag_travel_out()), true);
    assert_travel_moved(&mut cluster);
}

#[test]
fn a_page_moved_while_its_edit_arrives_goes_to_its_new_place_with_it() {
    let mut cluster = with_travel();
    let edited = "# Trip\nedited\n\n[[import/travel/trip]]\n";
    put(cluster.device(1), "import/travel/trip.md", edited);
    cluster.sync(1);
    let (report, _) = stepped_round_at(&mut cluster, 0, Some(drag_travel_out()), true);
    assert!(report.pulled.is_empty(), "{:?}", report.pulled);
    assert_travel_moved(&mut cluster);
    let trip = text(cluster.device(0), "travel/trip.md").unwrap();
    assert!(trip.contains("edited"), "{trip}");
}

// Answers every manifest as a server that needs a newer client.
struct NewerServer<'a>(DirectTransport<'a>);

impl SyncTransport for NewerServer<'_> {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        let mut manifest = self.0.manifest(since, epoch, newest)?;
        manifest.min_client_version = "999.0.0".to_owned();
        Ok(manifest)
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
        self.0.move_file(from, to)
    }
}

#[test]
fn a_server_needing_a_newer_client_stops_sync_and_changes_nothing() {
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "note.md", "local\n");
    let device = &mut cluster.devices[0];
    let transport = NewerServer(DirectTransport::new(&cluster.server, USER));
    let who = SyncDevice {
        device_id: &device.id,
        user: USER,
    };
    let result = sync_once(&mut device.vault, &transport, who);
    assert!(matches!(result, Err(SyncError::UpdateRequired { .. })));
    assert!(cluster.server_files().is_empty());
}

#[test]
fn a_stale_cursor_or_another_epoch_is_resync_required() {
    let cluster = Cluster::new(0);
    put(&mut cluster.server.lock().unwrap(), "a.md", "a\n");
    let server = cluster.server.lock().unwrap();
    let manifest = server.sync_manifest(0, None).unwrap();
    assert!(manifest.full);
    assert_eq!(manifest.entries.len(), 1);
    let ahead = server.sync_manifest(manifest.seq + 1, Some(&manifest.epoch));
    let other = server.sync_manifest(manifest.seq, Some("another"));
    for result in [ahead, other] {
        let error = result.unwrap_err();
        assert_eq!(error.code(), ErrorCode::ResyncRequired);
    }
    let caught_up = server
        .sync_manifest(manifest.seq, Some(&manifest.epoch))
        .unwrap();
    assert!(!caught_up.full && caught_up.entries.is_empty());
}

#[test]
fn deleting_a_missing_file_doesnt_tell_whether_there_ever_was_one() {
    let cluster = Cluster::new(0);
    let mut server = cluster.server.lock().unwrap();
    let actor = human();
    put(&mut server, "gone.md", "text\n"); // Row 1.
    let base = RevHash::of(b"text\n");
    let mut delete = |at: &str| server.sync_delete(&path(at), &base, &actor).unwrap();

    let accepted = |seq| Pushed::Accepted { hash: None, seq };
    assert_eq!(delete("gone.md"), accepted(2));
    assert_eq!(delete("gone.md"), accepted(0));
    assert_eq!(delete("never.md"), accepted(0));
}

#[test]
fn pushes_on_a_stale_base_merge_or_conflict_on_the_server() {
    let cluster = Cluster::new(0);
    let mut server = cluster.server.lock().unwrap();
    let actor = human();
    let note = path("n.md");
    let base = server.sync_push(&note, b"a\nb\nc\n", None, &actor).unwrap();
    let Pushed::Accepted {
        hash: Some(base), ..
    } = base
    else {
        panic!("a create is stored as sent");
    };
    put(&mut server, "n.md", "A\nb\nc\n");
    let merged = server
        .sync_push(&note, b"a\nb\nC\n", Some(&base), &actor)
        .unwrap();
    assert!(matches!(&merged, Pushed::Merged { bytes, .. } if bytes == b"A\nb\nC\n"));
    let conflict = server
        .sync_push(&note, b"a\nB\nc\n", None, &actor)
        .unwrap_err();
    assert_eq!(conflict.code(), ErrorCode::Conflict);
    assert_eq!(files(&server)["n.md"], b"A\nb\nC\n");
}

// Answers merged pushes with a truncated body under the full merge's hash.
struct DamagedMerge<'a>(DirectTransport<'a>);

impl SyncTransport for DamagedMerge<'_> {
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
        match self.0.put_file(path, bytes, base)? {
            Pushed::Merged {
                mut bytes,
                hash,
                seq,
            } => {
                bytes.truncate(bytes.len() / 2);
                Ok(Pushed::Merged { bytes, hash, seq })
            }
            pushed => Ok(pushed),
        }
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        self.0.delete_file(path, base)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        self.0.move_file(from, to)
    }
}

#[test]
fn a_damaged_merged_answer_leaves_the_local_page_alone() {
    let mut cluster = Cluster::new(2);
    put(cluster.device(0), "note.md", "a\nb\nc\n");
    cluster.settle();
    put(cluster.device(0), "note.md", "A\nb\nc\n");
    cluster.sync(0);
    put(cluster.device(1), "note.md", "a\nb\nC\n");
    let transport = DamagedMerge(DirectTransport::new(&cluster.server, USER));
    let report = sync_over(&mut cluster.devices[1], &transport);
    assert!(report.merged.is_empty());
    assert_eq!(report.failed, [("note.md".to_owned(), ErrorCode::Internal)]);
    assert_eq!(text(cluster.device(1), "note.md").unwrap(), "a\nb\nC\n");
    // The old base was kept, so the next round adopts the merge instead of pushing damage.
    cluster.settle();
    cluster.assert_converged();
    assert_eq!(cluster.server_files()["note.md"], b"A\nb\nC\n");
}

#[test]
fn a_device_never_synced_to_has_nothing_to_send_for_a_move() {
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "a.md", "a\n");
    let device = cluster.device(0);
    let current = rev(device, "a.md");
    device
        .move_note(&path("a.md"), &path("b.md"), &current, &human())
        .unwrap();
    let report = cluster.sync(0);
    assert!(report.moves_sent.is_empty());
    assert_eq!(report.pushed, ["b.md"]);
}

#[test]
fn a_device_that_is_offline_refuses_nothing_locally() {
    struct Offline;
    impl SyncTransport for Offline {
        fn manifest(&self, _: i64, _: Option<&str>, _: &[Base]) -> Result<Manifest, RemoteError> {
            Err(RemoteError::Unreachable("offline".to_owned()))
        }
        fn get_file(&self, _: &VaultPath) -> Result<RemoteFile, RemoteError> {
            Err(RemoteError::Unreachable("offline".to_owned()))
        }
        fn put_file(
            &self,
            _: &VaultPath,
            _: &[u8],
            _: Option<&RevHash>,
        ) -> Result<Pushed, RemoteError> {
            Err(RemoteError::Unreachable("offline".to_owned()))
        }
        fn delete_file(&self, _: &VaultPath, _: &RevHash) -> Result<Pushed, RemoteError> {
            Err(RemoteError::Unreachable("offline".to_owned()))
        }
        fn move_file(&self, _: &VaultPath, _: &VaultPath) -> Result<Pushed, RemoteError> {
            Err(RemoteError::Unreachable("offline".to_owned()))
        }
    }
    let mut cluster = Cluster::new(1);
    put(cluster.device(0), "a.md", "a\n");
    cluster.settle();
    let device = cluster.device(0);
    let current = rev(device, "a.md");
    device
        .move_note(&path("a.md"), &path("b.md"), &current, &human())
        .unwrap();
    put(cluster.device(0), "b.md", "a\nmore\n");
    let device = &mut cluster.devices[0];
    let who = SyncDevice {
        device_id: &device.id,
        user: USER,
    };
    assert!(matches!(
        sync_once(&mut device.vault, &Offline, who),
        Err(SyncError::Remote(RemoteError::Unreachable(_))),
    ));
    let report = cluster.sync(0);
    assert_eq!(report.moves_sent, [("a.md".to_owned(), "b.md".to_owned())]);
    cluster.assert_converged();
    assert_eq!(cluster.server_files()["b.md"], b"a\nmore\n");
}
