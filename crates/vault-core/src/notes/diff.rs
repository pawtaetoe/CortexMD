use std::collections::HashMap;

use diffy::{DiffOptions, Line, Patch};

// Unchanged lines shown around each change.
const CONTEXT_LINES: usize = 3;
// Most steps the search for the changes may take: about 14,000 changed lines, or half a second.
pub(crate) const MAX_STEPS: usize = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    // Only in the old text.
    Removed,
    // Only in the new text.
    Added,
}

impl DiffKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Removed => "removed",
            Self::Added => "added",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    // The line without its line ending.
    pub text: String,
}

// Changed regions turning `old` into `new`, each with a little unchanged context; empty when
// the texts match. Lines are compared whole, so a changed line shows as removed then added.
// Texts with too many changes to look for are one region, all removed then all added.
pub fn line_diff(old: &str, new: &str) -> Vec<Vec<DiffLine>> {
    let Some(patch) = patch(old, new, CONTEXT_LINES, MAX_STEPS) else {
        let removed = old.split_inclusive('\n').map(Line::Delete);
        let added = new.split_inclusive('\n').map(Line::Insert);
        return vec![removed.chain(added).map(|line| shown(&line)).collect()];
    };
    patch
        .hunks()
        .iter()
        .map(|hunk| hunk.lines().iter().map(shown).collect())
        .collect()
}

fn shown(line: &Line<'_, str>) -> DiffLine {
    let (kind, text) = match line {
        Line::Context(text) => (DiffKind::Same, text),
        Line::Delete(text) => (DiffKind::Removed, text),
        Line::Insert(text) => (DiffKind::Added, text),
    };
    let text = text.strip_suffix('\n').unwrap_or(text);
    DiffLine {
        kind,
        text: text.strip_suffix('\r').unwrap_or(text).to_owned(),
    }
}

// The changes turning `old` into `new`, each with `context` unchanged lines around it. `None`
// when finding them takes over `steps`, as it grows with the square of the lines changed.
pub(crate) fn patch<'a>(
    old: &'a str,
    new: &'a str,
    context: usize,
    steps: usize,
) -> Option<Patch<'a, str>> {
    let mut ids = HashMap::new();
    let mut lines = |text: &'a str| -> Vec<usize> {
        let id = |line| {
            let next = ids.len();
            *ids.entry(line).or_insert(next)
        };
        text.split_inclusive('\n').map(id).collect()
    };
    let (old_lines, new_lines) = (lines(old), lines(new));
    is_quick(&old_lines, &new_lines, steps).then(|| {
        DiffOptions::new()
            .set_context_len(context)
            .create_patch(old, new)
    })
}

// Whether the fewest edits from `old` to `new` are found within `max_steps`, by Myers' search
// from the start alone. diffy's, from both ends and then in each part, takes about as many.
fn is_quick(old: &[usize], new: &[usize], max_steps: usize) -> bool {
    let same = |pairs: &mut dyn Iterator<Item = (&usize, &usize)>| {
        pairs.take_while(|(old, new)| old == new).count()
    };
    let before = same(&mut old.iter().zip(new));
    let (old, new) = (&old[before..], &new[before..]);
    let after = same(&mut old.iter().rev().zip(new.iter().rev()));
    let (old, new) = (&old[..old.len() - after], &new[..new.len() - after]);
    if old.is_empty() || new.is_empty() {
        return true;
    }
    // By diagonal, as lines of `old` less lines of `new`: the furthest line of `old` reached.
    // Every other one is from the last round.
    let most = old.len() + new.len();
    let mut reached = vec![0; 2 * most + 3];
    let mut steps = 0;
    for edits in 0..=most {
        for diagonal in (most + 1 - edits..=most + 1 + edits).step_by(2) {
            let (fewer, more) = (reached[diagonal - 1], reached[diagonal + 1]);
            let first = diagonal == most + 1 - edits;
            let last = diagonal == most + 1 + edits;
            let mut at = match first || (!last && fewer < more) {
                true => more,
                false => fewer + 1,
            };
            let mut new_at = at + most + 1 - diagonal;
            while at < old.len() && new_at < new.len() && old[at] == new[new_at] {
                (at, new_at, steps) = (at + 1, new_at + 1, steps + 1);
            }
            if at >= old.len() && new_at >= new.len() {
                return true;
            }
            reached[diagonal] = at;
        }
        steps += edits;
        if steps > max_steps {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(hunks: &[Vec<DiffLine>]) -> Vec<Vec<String>> {
        let mark = |kind| match kind {
            DiffKind::Same => ' ',
            DiffKind::Removed => '-',
            DiffKind::Added => '+',
        };
        hunks
            .iter()
            .map(|hunk| {
                hunk.iter()
                    .map(|line| format!("{}{}", mark(line.kind), line.text))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn identical_texts_have_no_changes() {
        assert!(line_diff("a\nb\n", "a\nb\n").is_empty());
        assert!(line_diff("", "").is_empty());
    }

    #[test]
    fn a_changed_line_is_removed_then_added_within_context() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n";
        assert_eq!(
            render(&line_diff(old, new)),
            vec![vec![" 2", " 3", " 4", "-5", "+five", " 6", " 7", " 8"]],
        );
    }

    #[test]
    fn distant_changes_are_separate_regions() {
        let lines = |changed: bool| -> String {
            (1..=20)
                .map(|n| match n {
                    2 | 19 if changed => format!("changed {n}\n"),
                    _ => format!("{n}\n"),
                })
                .collect()
        };
        let (old, new) = (lines(false), lines(true));
        let hunks = line_diff(&old, &new);
        assert_eq!(hunks.len(), 2);
    }

    // Looking for the changes takes time with their square, so past a bound nothing is matched.
    #[test]
    fn too_many_changes_are_one_region() {
        let lines =
            |mark: &str| -> String { (0..8_000).map(|n| format!("{mark}{n}\n=\n")).collect() };
        let hunks = line_diff(&lines("a"), &lines("b"));
        let kinds: Vec<DiffKind> = hunks.concat().iter().map(|line| line.kind).collect();
        assert_eq!(hunks.len(), 1);
        assert_eq!(kinds[..16_000], [DiffKind::Removed; 16_000]);
        assert_eq!(kinds[16_000..], [DiffKind::Added; 16_000]);
    }

    #[test]
    fn few_changes_in_a_long_text_are_found() {
        let lines: String = (0..100_000).map(|n| format!("{n}\n")).collect();
        let edited = format!("first\n{lines}last\n");
        let hunks = line_diff(&lines, &edited);
        assert_eq!(hunks.len(), 2);
        assert_eq!(line_diff("", &lines)[0].len(), 100_000);
    }

    #[test]
    fn line_endings_and_a_missing_final_newline_are_not_shown() {
        assert_eq!(
            render(&line_diff("a\r\nb", "a\r\nc\n")),
            vec![vec![" a", "-b", "+c"]],
        );
    }

    #[test]
    fn whole_texts_can_appear_or_vanish() {
        assert_eq!(render(&line_diff("", "x\n")), vec![vec!["+x"]]);
        assert_eq!(render(&line_diff("x\n", "")), vec![vec!["-x"]]);
    }
}
