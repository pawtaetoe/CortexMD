use diffy::{DiffOptions, Line};

// Unchanged lines shown around each change.
const CONTEXT_LINES: usize = 3;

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
pub fn line_diff(old: &str, new: &str) -> Vec<Vec<DiffLine>> {
    let patch = DiffOptions::new()
        .set_context_len(CONTEXT_LINES)
        .create_patch(old, new);
    patch
        .hunks()
        .iter()
        .map(|hunk| {
            hunk.lines()
                .iter()
                .map(|line| {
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
                })
                .collect()
        })
        .collect()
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
