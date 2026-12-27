// The multi-device sync simulator (docs/05 §5): random edits, offline stretches, moves,
// deletes and concurrent appends across devices, then every device synced until quiet.
// SYNC_SIM_CASES raises the case count (default 24).

mod sync_common;

use std::collections::BTreeSet;

use proptest::prelude::*;
use sync_common::{Cluster, files, human, path, put, rev, text};
use vault_core::Vault;

const DEVICES: usize = 3;
const NOTES: usize = 4;
const DEFAULT_CASES: u32 = 24;

#[derive(Clone, Debug)]
enum Op {
    // A new `- t<n>` line at the end, creating the note if it isn't there.
    Append {
        device: usize,
        note: usize,
    },
    // A new first line, so two of these overlap.
    Retitle {
        device: usize,
        note: usize,
    },
    Delete {
        device: usize,
        note: usize,
    },
    Move {
        device: usize,
        from: usize,
        to: usize,
    },
    // Devices not syncing for a while are offline.
    Sync {
        device: usize,
    },
}

fn op() -> impl Strategy<Value = Op> {
    let device = 0..DEVICES;
    let note = 0..NOTES;
    prop_oneof![
        4 => (device.clone(), note.clone()).prop_map(|(device, note)| Op::Append { device, note }),
        1 => (device.clone(), note.clone()).prop_map(|(device, note)| Op::Retitle { device, note }),
        1 => (device.clone(), note.clone()).prop_map(|(device, note)| Op::Delete { device, note }),
        1 => (device.clone(), note.clone(), note).prop_map(|(device, from, to)| Op::Move { device, from, to }),
        3 => device.prop_map(|device| Op::Sync { device }),
    ]
}

fn cases() -> u32 {
    std::env::var("SYNC_SIM_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok())
        .unwrap_or(DEFAULT_CASES)
}

fn note(n: usize) -> String {
    format!("n{n}.md")
}

fn token(n: usize) -> String {
    format!("- t{n}\n")
}

// What the simulation wrote, to check nothing went missing.
#[derive(Default)]
struct Ledger {
    written: usize,
    // Tokens in a note some device deleted: those may go.
    deleted: BTreeSet<usize>,
    next_title: usize,
}

impl Ledger {
    fn apply(&mut self, cluster: &mut Cluster, op: &Op) {
        match *op {
            Op::Append { device, note: n } => {
                let at = note(n);
                let vault = cluster.device(device);
                let body = text(vault, &at).unwrap_or_else(|| format!("# {at}\n"));
                put(vault, &at, &format!("{body}{}", token(self.written)));
                self.written += 1;
            }
            Op::Retitle { device, note: n } => {
                let at = note(n);
                let vault = cluster.device(device);
                let Some(body) = text(vault, &at) else {
                    return;
                };
                let rest = body.split_once('\n').map_or("", |(_, rest)| rest);
                self.next_title += 1;
                put(vault, &at, &format!("# title {}\n{rest}", self.next_title));
            }
            Op::Delete { device, note: n } => {
                let at = note(n);
                let vault = cluster.device(device);
                let Some(body) = text(vault, &at) else {
                    return;
                };
                self.deleted
                    .extend((0..self.written).filter(|&t| body.contains(&token(t))));
                let current = rev(vault, &at);
                vault.bin_page(&path(&at), &current, &human()).unwrap();
            }
            Op::Move { device, from, to } => {
                let (from, to) = (note(from), note(to));
                let vault = cluster.device(device);
                if from == to || text(vault, &from).is_none() || text(vault, &to).is_some() {
                    return;
                }
                let current = rev(vault, &from);
                vault
                    .move_note(&path(&from), &path(&to), &current, &human())
                    .unwrap();
            }
            Op::Sync { device } => {
                cluster.sync(device);
            }
        }
    }

    // Every token no device deleted is in some file on the server, conflict copies included.
    fn assert_kept(&self, cluster: &Cluster) {
        assert!(!cluster.went_back, "nothing restored this server");
        let server: Vec<String> = cluster
            .server_files()
            .into_values()
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .collect();
        for t in (0..self.written).filter(|t| !self.deleted.contains(t)) {
            let line = token(t);
            assert!(
                server.iter().any(|file| file.contains(&line)),
                "t{t} was lost",
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    // Convergence and no lost content under any interleaving.
    #[test]
    fn devices_converge_without_losing_content(ops in prop::collection::vec(op(), 1..40)) {
        let mut cluster = Cluster::new(DEVICES);
        let mut ledger = Ledger::default();
        for op in &ops {
            ledger.apply(&mut cluster, op);
        }
        cluster.settle();
        cluster.assert_converged();
        ledger.assert_kept(&cluster);
    }

    // A rename on one device and edits on another end as one note with every edit.
    #[test]
    fn a_rename_and_concurrent_edits_never_duplicate_the_note(
        to in 1..NOTES,
        appends in 1..4usize,
        order in prop::collection::vec(0..2usize, 0..6),
    ) {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "n0.md", "# n0\n");
        cluster.settle();
        let mut ledger = Ledger::default();
        ledger.apply(&mut cluster, &Op::Move { device: 0, from: 0, to });
        for _ in 0..appends {
            ledger.apply(&mut cluster, &Op::Append { device: 1, note: 0 });
        }
        for device in order {
            ledger.apply(&mut cluster, &Op::Sync { device });
        }
        cluster.settle();
        cluster.assert_converged();
        ledger.assert_kept(&cluster);
        let server = cluster.server_files();
        let target = note(to);
        prop_assert_eq!(server.keys().collect::<Vec<_>>(), vec![&target]);
    }

    // Two devices renaming one note, with edits on either: one note, at the first move the
    // server took, holding every edit.
    #[test]
    fn two_renames_of_one_note_never_duplicate_it(
        targets in (1..NOTES, 1..NOTES),
        appends in prop::collection::vec(0..2usize, 0..4),
        order in prop::collection::vec(0..2usize, 0..6),
    ) {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "n0.md", "# n0\n");
        cluster.settle();
        let mut ledger = Ledger::default();
        ledger.apply(&mut cluster, &Op::Move { device: 0, from: 0, to: targets.0 });
        ledger.apply(&mut cluster, &Op::Move { device: 1, from: 0, to: targets.1 });
        for device in appends {
            let to = [targets.0, targets.1][device];
            ledger.apply(&mut cluster, &Op::Append { device, note: to });
        }
        for device in order {
            ledger.apply(&mut cluster, &Op::Sync { device });
        }
        cluster.settle();
        cluster.assert_converged();
        ledger.assert_kept(&cluster);
        let server = cluster.server_files();
        prop_assert_eq!(server.len(), 1, "{:?}", server.keys().collect::<Vec<_>>());
        let kept = server.keys().next().unwrap();
        prop_assert!(*kept == note(targets.0) || *kept == note(targets.1), "{}", kept);
    }

    // A delete on one device and edits on another: the edits win, in either order.
    #[test]
    fn an_edit_beats_a_concurrent_delete(
        appends in 1..4usize,
        order in prop::collection::vec(0..2usize, 0..6),
    ) {
        let mut cluster = Cluster::new(2);
        put(cluster.device(0), "n0.md", "# n0\n");
        cluster.settle();
        let mut ledger = Ledger::default();
        ledger.apply(&mut cluster, &Op::Delete { device: 0, note: 0 });
        for _ in 0..appends {
            ledger.apply(&mut cluster, &Op::Append { device: 1, note: 0 });
        }
        for device in order {
            ledger.apply(&mut cluster, &Op::Sync { device });
        }
        cluster.settle();
        cluster.assert_converged();
        ledger.assert_kept(&cluster);
        let server = cluster.server_files();
        prop_assert_eq!(server.keys().collect::<Vec<_>>(), vec!["n0.md"]);
    }

    // Pages with sub-pages, renamed only in case while others add to and edit them: every page
    // stays, once, with every edit.
    #[test]
    fn case_only_moves_and_changes_to_sub_pages_never_lose_a_page(
        ops in prop::collection::vec(tree_op(), 1..30),
    ) {
        let mut cluster = Cluster::new(DEVICES);
        for page in &TREE[..TREE.len() - 1] {
            put(cluster.device(0), page, &format!("# {page}\n"));
        }
        cluster.settle();
        let mut written = 0;
        let mut pages: BTreeSet<&str> = TREE[..TREE.len() - 1].iter().copied().collect();
        for op in &ops {
            match *op {
                TreeOp::Append { device, page } => {
                    let vault = cluster.device(device);
                    let at = spelled(vault, TREE[page]);
                    let body = text(vault, &at).unwrap_or_else(|| format!("# {}\n", TREE[page]));
                    put(vault, &at, &format!("{body}{}", token(written)));
                    pages.insert(TREE[page]);
                    written += 1;
                }
                TreeOp::Rename { device, page, name } => {
                    let vault = cluster.device(device);
                    let from = spelled(vault, TREE[page]);
                    let folder = from.rfind('/').map_or(0, |at| at + 1);
                    let to = format!("{}{}", &from[..folder], NAMES[page][name]);
                    let current = rev(vault, &from);
                    vault.move_note(&path(&from), &path(&to), &current, &human()).unwrap();
                }
                TreeOp::Sync { device } => {
                    cluster.sync(device);
                }
            }
        }
        cluster.settle();
        cluster.assert_converged();
        let ledger = Ledger { written, ..Ledger::default() };
        ledger.assert_kept(&cluster);
        let server = cluster.server_files();
        let held = server.keys().map(|at| at.to_lowercase());
        let held: Vec<String> = held.filter(|at| !at.contains(".conflict-")).collect();
        prop_assert_eq!(held.len(), pages.len(), "{:?}", server.keys().collect::<Vec<_>>());
        prop_assert!(pages.iter().all(|page| held.iter().any(|at| at == page)), "{:?}", held);
    }
}

// The last page isn't there from the start. The first two get other names.
const TREE: [&str; 5] = [
    "plan.md",
    "plan/step.md",
    "plan/more.md",
    "plan/step/deep.md",
    "plan/new.md",
];
const NAMES: [[&str; 3]; 2] = [
    ["plan.md", "Plan.md", "PLAN.md"],
    ["step.md", "Step.md", "STEP.md"],
];

#[derive(Clone, Debug)]
enum TreeOp {
    Append {
        device: usize,
        page: usize,
    },
    Rename {
        device: usize,
        page: usize,
        name: usize,
    },
    Sync {
        device: usize,
    },
}

fn tree_op() -> impl Strategy<Value = TreeOp> {
    let device = 0..DEVICES;
    prop_oneof![
        3 => (device.clone(), 0..TREE.len()).prop_map(|(device, page)| TreeOp::Append { device, page }),
        2 => (device.clone(), 0..NAMES.len(), 0..NAMES[0].len())
            .prop_map(|(device, page, name)| TreeOp::Rename { device, page, name }),
        3 => device.prop_map(|device| TreeOp::Sync { device }),
    ]
}

// `page` as `vault` has it, or as it would be made there, under the folder's spelling.
fn spelled(vault: &Vault, page: &str) -> String {
    let held = files(vault);
    if let Some(at) = held.keys().find(|at| at.to_lowercase() == page) {
        return at.clone();
    }
    let parent = held.keys().find(|at| at.to_lowercase() == "plan.md");
    page.replacen("plan", parent.unwrap().trim_end_matches(".md"), 1)
}
