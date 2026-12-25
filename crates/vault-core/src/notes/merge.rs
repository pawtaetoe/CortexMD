use std::borrow::Cow;
use std::cmp::Ordering;
use std::iter::Peekable;
use std::vec::IntoIter;

use diffy::Line;

use crate::notes::diff::{MAX_STEPS, patch};
use crate::notes::envelope::Envelope;
use crate::notes::projection::exposes_more;
use crate::notes::review::{note_text, with_block};

// `MAX_STEPS` for a guest's save, about 4,000 changed lines, as the owner's vault waits for it.
const MAX_GUEST_STEPS: usize = 10_000_000;

// Merge outcome; on conflict the caller keeps both versions whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merge {
    Clean(String),
    Conflict,
}

// One side's replacement of base lines `start..end`; empty means insertion.
#[derive(Debug)]
struct Edit<'a> {
    start: usize,
    end: usize,
    lines: Vec<&'a str>,
}

impl Edit<'_> {
    fn is_insertion(&self) -> bool {
        self.start == self.end
    }
}

type Edits<'a> = Peekable<IntoIter<Edit<'a>>>;

// Line three-way merge for sync and editor saves (docs/02 §4):
// - `current`: version stored on disk or server; its insertions go first.
// - `incoming`: version being saved or pushed.
// - Texts must use LF line endings; a missing final newline is added.
// - A review block that ended a side still ends the result.
// - Sides with too many changes to look for conflict, and those that only together would put a
//   link in code, which shows it to guests.
pub fn merge(base: &str, current: &str, incoming: &str) -> Merge {
    merge_within(base, current, incoming, MAX_STEPS)
}

// `merge` for a guest's save.
pub fn merge_guest(base: &str, current: &str, incoming: &str) -> Merge {
    merge_within(base, current, incoming, MAX_GUEST_STEPS)
}

// `merge` for a page no guest sees, where a link in code shows nobody anything new.
pub(crate) fn merge_unshared(base: &str, current: &str, incoming: &str) -> Merge {
    merge_parts(base, current, incoming, MAX_STEPS)
}

fn merge_within(base: &str, current: &str, incoming: &str, steps: usize) -> Merge {
    match merge_parts(base, current, incoming, steps) {
        Merge::Clean(text)
            if ![current, incoming].contains(&&*text)
                && exposes_more(&text, &[current, incoming]) =>
        {
            Merge::Conflict
        }
        merged => merged,
    }
}

fn merge_parts(base: &str, current: &str, incoming: &str, steps: usize) -> Merge {
    let merged = merge_lines(base, current, incoming, steps);
    let Merge::Clean(text) = &merged else {
        return merged;
    };
    let sides = [base, current, incoming];
    let blocks = sides.map(|side| Envelope::split(side).review.unwrap_or_default());
    if let ["", ours, theirs] = blocks
        && !ours.is_empty()
        && !theirs.is_empty()
        && ours.trim_end() != theirs.trim_end()
    {
        // Two first blocks both count from c1, so they can't be joined.
        return Merge::Conflict;
    }
    let Merge::Clean(block) = merge_lines(blocks[0], blocks[1], blocks[2], steps) else {
        return merged;
    };
    let kept = Envelope::split(text).review.unwrap_or_default();
    if block.is_empty() || kept.trim_end() == block.trim_end() {
        return merged;
    }
    // Text landed below the block, so the note and its block merge apart.
    let [base, current, incoming] = sides.map(note_text);
    match merge_lines(base, current, incoming, steps) {
        Merge::Clean(note) => with_block(note, &block).map_or(merged, Merge::Clean),
        Merge::Conflict => Merge::Conflict,
    }
}

fn merge_lines(base: &str, current: &str, incoming: &str, steps: usize) -> Merge {
    if current == incoming || incoming == base {
        return Merge::Clean(current.to_owned());
    }
    if current == base {
        return Merge::Clean(incoming.to_owned());
    }

    // An unterminated last line would read as changed once a side appends.
    let (base, current, incoming) = (terminated(base), terminated(current), terminated(incoming));
    // Only one side changed, however much.
    if current == base {
        return Merge::Clean(incoming.into_owned());
    }
    if incoming == base {
        return Merge::Clean(current.into_owned());
    }
    let base_lines: Vec<&str> = base.split_inclusive('\n').collect();
    let ours = edits(&base, &current, steps);
    let (Some(ours), Some(theirs)) = (ours, edits(&base, &incoming, steps)) else {
        return Merge::Conflict;
    };
    let mut ours = ours.into_iter().peekable();
    let mut theirs = theirs.into_iter().peekable();
    let mut out = String::with_capacity(current.len().max(incoming.len()));
    let mut at = 0;

    while let Some(first) = next_edit(&mut ours, &mut theirs) {
        let (mut lo, mut hi) = (first.edit.start, first.edit.end);
        let (mut group_current, mut group_incoming) = (Vec::new(), Vec::new());
        match first.side {
            Side::Current => group_current.push(first.edit),
            Side::Incoming => group_incoming.push(first.edit),
        }
        // Pull in every edit on either side that overlaps the growing span.
        loop {
            let mut grew = false;
            for (side, group) in [
                (&mut ours, &mut group_current),
                (&mut theirs, &mut group_incoming),
            ] {
                while let Some(edit) = side.next_if(|edit| overlaps(lo, hi, edit)) {
                    lo = lo.min(edit.start);
                    hi = hi.max(edit.end);
                    group.push(edit);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }

        out.extend(base_lines[at..lo].iter().copied());
        let current_span = render(&base_lines, lo, hi, &group_current);
        let incoming_span = render(&base_lines, lo, hi, &group_incoming);
        if group_incoming.is_empty() || current_span == incoming_span {
            out.extend(current_span);
        } else if group_current.is_empty() {
            out.extend(incoming_span);
        } else if group_current
            .iter()
            .chain(&group_incoming)
            .all(Edit::is_insertion)
        {
            // Concurrent insertions at one spot keep both, current first.
            out.extend(current_span);
            out.extend(incoming_span);
        } else {
            return Merge::Conflict;
        }
        at = hi;
    }
    out.extend(base_lines[at..].iter().copied());
    Merge::Clean(out)
}

fn terminated(text: &str) -> Cow<'_, str> {
    if text.is_empty() || text.ends_with('\n') {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(format!("{text}\n"))
    }
}

#[derive(Clone, Copy)]
enum Side {
    Current,
    Incoming,
}

struct Next<'a> {
    side: Side,
    edit: Edit<'a>,
}

// Earliest pending edit; insertions sort before edits at the same line.
fn next_edit<'a>(ours: &mut Edits<'a>, theirs: &mut Edits<'a>) -> Option<Next<'a>> {
    let key = |edit: &Edit| (edit.start, edit.end);
    let side = match (ours.peek(), theirs.peek()) {
        (None, None) => return None,
        (Some(_), None) => Side::Current,
        (None, Some(_)) => Side::Incoming,
        (Some(a), Some(b)) => match key(a).cmp(&key(b)) {
            Ordering::Greater => Side::Incoming,
            _ => Side::Current,
        },
    };
    let edit = match side {
        Side::Current => ours.next(),
        Side::Incoming => theirs.next(),
    }?;
    Some(Next { side, edit })
}

// Edits that share or touch a base line overlap, as in diffy's merge.
fn overlaps(lo: usize, hi: usize, edit: &Edit) -> bool {
    lo <= edit.end && edit.start <= hi
}

// One side's text for base lines `lo..hi`.
fn render<'a>(base: &[&'a str], lo: usize, hi: usize, group: &[Edit<'a>]) -> Vec<&'a str> {
    let mut lines = Vec::new();
    let mut at = lo;
    for edit in group {
        lines.extend_from_slice(&base[at..edit.start]);
        lines.extend_from_slice(&edit.lines);
        at = edit.end;
    }
    lines.extend_from_slice(&base[at..hi]);
    lines
}

// The edits turning `base` into `side`, in base order; `None` when they are too many to find.
fn edits<'a>(base: &'a str, side: &'a str, steps: usize) -> Option<Vec<Edit<'a>>> {
    // Context longer than both texts yields one whole-file hunk.
    let patch = patch(base, side, base.len() + side.len() + 1, steps)?;
    // Hunk lines borrow the patch, so inserted text comes from `side`.
    let side_lines: Vec<&str> = side.split_inclusive('\n').collect();
    let mut edits = Vec::new();
    for hunk in patch.hunks() {
        let mut at = hunk.old_range().start().saturating_sub(1);
        let mut side_at = hunk.new_range().start().saturating_sub(1);
        let mut open: Option<Edit> = None;
        for line in hunk.lines() {
            match line {
                Line::Context(_) => {
                    edits.extend(open.take());
                    at += 1;
                    side_at += 1;
                }
                Line::Delete(_) => {
                    open.get_or_insert_with(|| empty_edit(at)).end += 1;
                    at += 1;
                }
                Line::Insert(_) => {
                    let edit = open.get_or_insert_with(|| empty_edit(at));
                    edit.lines.push(side_lines[side_at]);
                    side_at += 1;
                }
            }
        }
        edits.extend(open);
    }
    Some(edits)
}

fn empty_edit<'a>(at: usize) -> Edit<'a> {
    Edit {
        start: at,
        end: at,
        lines: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use proptest::prelude::*;

    use super::*;

    const BLOCK: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: comment_only` · `status: open`)\n> **alice:** Hi.\n<!-- cortex-review:end -->\n";

    fn clean(base: &str, current: &str, incoming: &str) -> String {
        match merge(base, current, incoming) {
            Merge::Clean(text) => text,
            Merge::Conflict => panic!("expected a clean merge"),
        }
    }

    #[test]
    fn a_block_stays_last_when_text_lands_below_it() {
        let base = "One.\n\nTwo.\n";
        let commented = format!("{base}\n{BLOCK}");
        let appended = format!("{base}\nMore.\n");
        let kept = format!("{appended}\n{BLOCK}");
        assert_eq!(clean(base, &commented, &appended), kept);
        assert_eq!(clean(base, &appended, &commented), kept);
        // Sent again, the same push adds nothing.
        assert_eq!(clean(base, &kept, &appended), kept);
        // With the comment's mark: above the new text, then on the line next to it.
        let marked = |text: &str, word: &str| {
            text.replace(word, &format!("<mark data-c=\"c1\">{word}</mark>"))
        };
        assert_eq!(
            clean(base, &marked(&commented, "One"), &appended),
            marked(&kept, "One")
        );
        assert_eq!(
            merge(base, &marked(&commented, "Two"), &appended),
            Merge::Conflict
        );
        // Nothing but frontmatter in the note.
        let front = "---\ntitle: x\n---\n";
        assert_eq!(
            clean(front, &format!("{front}{BLOCK}"), &format!("{front}Hi.\n")),
            format!("{front}Hi.\n\n{BLOCK}"),
        );
    }

    #[test]
    fn two_first_blocks_conflict() {
        let other = BLOCK.replace("Hi", "Yo");
        assert_eq!(
            merge("a\n", &format!("a\n\n{BLOCK}"), &format!("a\n\n{other}")),
            Merge::Conflict,
        );
        let both = format!("a\n\n{BLOCK}");
        assert_eq!(clean("a\n", &both, &both), both);
    }

    // Only text a merge puts below a block is moved, not text a side had there.
    #[test]
    fn text_a_side_wrote_below_its_block_stays() {
        let base = format!("a\n\nb\n\n{BLOCK}");
        let below = format!("{base}after\n");
        let edited = base.replace("a\n", "A\n");
        let merged = below.replace("a\n\nb", "A\n\nb");
        assert_eq!(clean(&base, &below, &edited), merged);
        assert_eq!(clean(&base, &edited, &below), merged);
    }

    #[test]
    fn disjoint_edits_merge() {
        let base = "a\nb\nc\nd\ne\n";
        assert_eq!(
            clean(base, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n"),
            "A\nb\nc\nd\nE\n"
        );
    }

    // They would take minutes to look for, with the vault waiting.
    #[test]
    fn a_side_with_too_many_changes_conflicts() {
        let lines =
            |mark: &str| -> String { (0..8_000).map(|n| format!("{mark}{n}\n=\n")).collect() };
        let (base, rewritten) = (lines("a"), lines("b"));
        let edited = format!("{base}end\n");
        assert_eq!(merge(&base, &edited, &rewritten), Merge::Conflict);
        // A guest's save gets less time, but enough for a large edit.
        let rewrite = |count: usize| {
            let kept = lines("a")
                .split_inclusive('\n')
                .skip(2 * count)
                .collect::<String>();
            lines("b")
                .split_inclusive('\n')
                .take(2 * count)
                .collect::<String>()
                + &kept
        };
        let settled = |merged| matches!(merged, Merge::Clean(_));
        assert!(settled(merge_guest(&base, &edited, &rewrite(2_000))));
        assert!(!settled(merge_guest(&base, &edited, &rewrite(6_000))));
        assert!(settled(merge(&base, &edited, &rewrite(6_000))));
        assert_eq!(clean(&base, &base, &rewritten), rewritten);
        assert_eq!(clean(&base, &rewritten, &base), rewritten);
        assert_eq!(
            clean(&base, &edited, &format!("start\n{base}")),
            format!("start\n{edited}")
        );
    }

    #[test]
    fn edits_on_adjacent_lines_conflict() {
        assert_eq!(merge("a\nb\n", "A\nb\n", "a\nB\n"), Merge::Conflict);
    }

    #[test]
    fn same_whole_text_on_both_sides_is_taken_once() {
        assert_eq!(clean("a\nb\n", "a\nX\n", "a\nX\n"), "a\nX\n");
    }

    #[test]
    fn same_change_amid_other_edits_is_taken_once() {
        assert_eq!(
            clean("a\nb\nc\nd\ne\n", "A\nb\nX\nd\ne\n", "a\nb\nX\nd\nE\n"),
            "A\nb\nX\nd\nE\n",
        );
    }

    #[test]
    fn same_insertion_amid_other_edits_is_taken_once() {
        assert_eq!(
            clean("a\nb\nc\n", "A\nb\nc\nnew\n", "a\nb\nc\nnew\n"),
            "A\nb\nc\nnew\n",
        );
    }

    #[test]
    fn concurrent_appends_keep_both_current_first() {
        let base = "# Inbox\n- 09:00 one\n";
        let current = "# Inbox\n- 09:00 one\n- 09:05 server\n";
        let incoming = "# Inbox\n- 09:00 one\n- 09:06 device\n";
        assert_eq!(
            clean(base, current, incoming),
            "# Inbox\n- 09:00 one\n- 09:05 server\n- 09:06 device\n",
        );
    }

    #[test]
    fn concurrent_appends_without_final_newline_keep_both() {
        let base = "# Inbox\n- one";
        let current = "# Inbox\n- one\n- server\n";
        let incoming = "# Inbox\n- one\n- device\n";
        assert_eq!(
            clean(base, current, incoming),
            "# Inbox\n- one\n- server\n- device\n",
        );
    }

    #[test]
    fn insertion_before_a_changed_line_conflicts() {
        assert_eq!(merge("a\nb\n", "a\nnew\nb\n", "a\nB\n"), Merge::Conflict);
    }

    #[test]
    fn insertion_after_a_changed_line_conflicts() {
        assert_eq!(
            merge("a\nb\nc\n", "a\nB\nc\n", "a\nb\nnew\nc\n"),
            Merge::Conflict,
        );
    }

    #[test]
    fn insertion_under_a_deleted_line_conflicts() {
        assert_eq!(
            merge("a\nb\nc\n", "a\nc\n", "a\nb\nnew\nc\n"),
            Merge::Conflict,
        );
    }

    #[test]
    fn line_moved_differently_on_each_side_conflicts() {
        assert_eq!(
            merge("a\nx\nc\n", "x\na\n", "x\nc\na\nb\n\n"),
            Merge::Conflict,
        );
    }

    #[test]
    fn overlapping_changes_conflict() {
        assert_eq!(
            merge("a\nb\nc\n", "a\nX\nc\n", "a\nY\nc\n"),
            Merge::Conflict
        );
    }

    #[test]
    fn insertion_inside_a_replaced_block_conflicts() {
        assert_eq!(merge("a\nb\nc\n", "x\n", "a\nb\nnew\nc\n"), Merge::Conflict);
    }

    #[test]
    fn appends_without_final_newline_do_not_fuse() {
        assert_eq!(clean("a\n", "a\nx", "a\ny"), "a\nx\ny\n");
    }

    #[test]
    fn empty_base_with_two_texts_keeps_both() {
        assert_eq!(clean("", "x\n", "y\n"), "x\ny\n");
    }

    // A base of unique lines and one side's random edit of it.
    #[derive(Clone, Debug)]
    enum Op {
        Keep,
        Delete,
        Replace,
        InsertBefore,
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            6 => Just(Op::Keep),
            1 => Just(Op::Delete),
            1 => Just(Op::Replace),
            1 => Just(Op::InsertBefore),
        ]
    }

    // Applies `ops` to base lines `b0..`; new lines are unique per `tag`.
    fn apply(len: usize, ops: &[Op], tag: &str, append: bool) -> (String, HashSet<String>) {
        let (mut text, mut deleted) = (String::new(), HashSet::new());
        for (i, op) in ops.iter().enumerate().take(len) {
            let line = format!("b{i}\n");
            match op {
                Op::Keep => text.push_str(&line),
                Op::Delete => {
                    deleted.insert(line);
                }
                Op::Replace => {
                    text.push_str(&format!("{tag}{i}\n"));
                    deleted.insert(line);
                }
                Op::InsertBefore => text.push_str(&format!("{tag}{i}\n{line}")),
            }
        }
        if append {
            text.push_str(&format!("{tag}-end\n"));
        }
        (text, deleted)
    }

    fn base_text(len: usize) -> String {
        (0..len).map(|i| format!("b{i}\n")).collect()
    }

    // A guest opens a fence of another kind inside a code block that the owner takes away.
    #[test]
    fn edits_that_only_together_put_a_link_in_code_conflict() {
        let base = "```\na\nb\nc\nd\n```\ne\nf\n[[x]]\n";
        let guest = base.replace("c\n", "~~~\nc\n");
        let owner = base.replace("```\n", "");
        assert_eq!(merge(base, &guest, &owner), Merge::Conflict);
        let other = guest.replace("~~~", "g");
        assert_eq!(
            merge(base, &other, &owner),
            Merge::Clean(owner.replace("c\n", "g\nc\n")),
        );
    }

    proptest! {
        #[test]
        fn unchanged_side_yields_the_other(
            ops in prop::collection::vec(op(), 0..20),
            append in any::<bool>(),
        ) {
            let base = base_text(ops.len());
            let (side, _) = apply(ops.len(), &ops, "c", append);
            prop_assert_eq!(merge(&base, &side, &base), Merge::Clean(side.clone()));
            prop_assert_eq!(merge(&base, &base, &side), Merge::Clean(side.clone()));
            prop_assert_eq!(merge(&base, &side, &side), Merge::Clean(side.clone()));
        }

        // No loss in a clean merge:
        // - Every added line and every line neither side deleted is kept.
        // - Every line a side deleted is dropped.
        #[test]
        fn clean_merges_lose_nothing(
            current_ops in prop::collection::vec(op(), 0..20),
            incoming_ops in prop::collection::vec(op(), 0..20),
            append_current in any::<bool>(),
            append_incoming in any::<bool>(),
        ) {
            let len = current_ops.len().min(incoming_ops.len());
            let base = base_text(len);
            let (current, deleted_current) = apply(len, &current_ops, "c", append_current);
            let (incoming, deleted_incoming) = apply(len, &incoming_ops, "i", append_incoming);
            if let Merge::Clean(result) = merge(&base, &current, &incoming) {
                let result: HashSet<&str> = result.split_inclusive('\n').collect();
                let base_lines: HashSet<&str> = base.split_inclusive('\n').collect();
                for line in current.split_inclusive('\n').chain(incoming.split_inclusive('\n')) {
                    let deleted = deleted_current.contains(line) || deleted_incoming.contains(line);
                    if !base_lines.contains(line) || !deleted {
                        prop_assert!(result.contains(line), "lost {line:?}");
                    }
                }
                for line in deleted_current.iter().chain(&deleted_incoming) {
                    prop_assert!(!result.contains(line.as_str()), "kept deleted {line:?}");
                }
            }
        }

        // Insertions alone never conflict, and both sides survive in order.
        // Whatever the other side does to the text, a new block ends a clean merge.
        #[test]
        fn a_first_block_always_ends_a_clean_merge(
            ops in prop::collection::vec(op(), 0..20),
            append in any::<bool>(),
            blocks_first in proptest::bool::ANY,
        ) {
            let base = base_text(ops.len());
            let (edited, _) = apply(ops.len(), &ops, "e", append);
            let mut commented = base.clone();
            if !commented.is_empty() {
                commented.push('\n');
            }
            commented.push_str(BLOCK);
            let merged = match blocks_first {
                true => merge(&base, &commented, &edited),
                false => merge(&base, &edited, &commented),
            };
            if let Merge::Clean(merged) = merged {
                prop_assert_eq!(Envelope::split(&merged).review, Some(BLOCK));
                let note = note_text(&merged).trim_end();
                prop_assert_eq!(note, edited.trim_end());
            }
        }

        #[test]
        fn insertions_only_always_merge(
            current_ops in prop::collection::vec(prop_oneof![Just(Op::Keep), Just(Op::InsertBefore)], 0..20),
            incoming_ops in prop::collection::vec(prop_oneof![Just(Op::Keep), Just(Op::InsertBefore)], 0..20),
            append_current in any::<bool>(),
            append_incoming in any::<bool>(),
        ) {
            let len = current_ops.len().min(incoming_ops.len());
            let base = base_text(len);
            let (current, _) = apply(len, &current_ops, "c", append_current);
            let (incoming, _) = apply(len, &incoming_ops, "i", append_incoming);
            let Merge::Clean(result) = merge(&base, &current, &incoming) else {
                return Err(TestCaseError::fail("insertions conflicted"));
            };
            let result: Vec<&str> = result.split_inclusive('\n').collect();
            for side in [&current, &incoming] {
                let mut rest = result.iter();
                for line in side.split_inclusive('\n') {
                    prop_assert!(rest.any(|kept| *kept == line), "lost or reordered {line:?}");
                }
            }
        }
    }
}
