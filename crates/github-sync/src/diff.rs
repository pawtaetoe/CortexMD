// Diff patches as GitHub gives them for pull request and commit files, parsed into hunks of
// numbered lines so hosts only lay them out (github-web plan, Diffs).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Context,
    Add,
    Del,
    // "\ No newline at end of file".
    Note,
}

// `old` and `new`: the line's number on each side; None on the side it isn't on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<i64>,
    pub new: Option<i64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

// - `old_path`: set when renamed or copied.
// - `binary` and `too_large`: why there are no hunks.
// - `line_count`: the rows the hunks hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: i64,
    pub deletions: i64,
    pub binary: bool,
    pub too_large: bool,
    pub line_count: i64,
    pub hunks: Vec<DiffHunk>,
    pub url: String,
}

// A changed file as the pull request files and commit answers list it.
#[derive(Deserialize)]
pub(crate) struct RestFile {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    additions: i64,
    deletions: i64,
    changes: i64,
    patch: Option<String>,
    blob_url: Option<String>,
}

// GitHub leaves the patch out for binary files and for diffs too large to show. A binary
// file counts no changed lines; a pure rename has no patch and is neither. An empty file
// added or removed reads as binary, as GitHub gives nothing to tell them apart.
pub(crate) fn diff_file(file: RestFile) -> DiffFile {
    let (binary, too_large, hunks) = match &file.patch {
        Some(patch) if patch.starts_with("Binary files") => (true, false, Vec::new()),
        Some(patch) => (false, false, parse_patch(patch)),
        None if file.changes == 0 && file.status == "renamed" => (false, false, Vec::new()),
        None if file.changes == 0 => (true, false, Vec::new()),
        None => (false, true, Vec::new()),
    };
    let rows: usize = hunks.iter().map(|hunk| hunk.lines.len()).sum();
    DiffFile {
        path: file.filename,
        old_path: file.previous_filename,
        status: file.status,
        additions: file.additions,
        deletions: file.deletions,
        binary,
        too_large,
        line_count: i64::try_from(rows).unwrap_or(i64::MAX),
        hunks,
        url: file.blob_url.unwrap_or_default(),
    }
}

// One file's unified diff body, from its first `@@` line; anything before it is skipped.
pub fn parse_patch(patch: &str) -> Vec<DiffHunk> {
    let mut hunks: Vec<DiffHunk> = Vec::new();
    let (mut old, mut new) = (0, 0);
    for line in patch.lines() {
        if let Some((old_start, new_start)) = hunk_start(line) {
            (old, new) = (old_start, new_start);
            hunks.push(DiffHunk {
                header: line.to_owned(),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        let (kind, text) = match line.chars().next() {
            Some('+') => (LineKind::Add, &line[1..]),
            Some('-') => (LineKind::Del, &line[1..]),
            Some('\\') => (LineKind::Note, line[1..].trim_start()),
            Some(' ') => (LineKind::Context, &line[1..]),
            // A context line whose leading space was trimmed away.
            _ => (LineKind::Context, line),
        };
        let numbered = |at: &mut i64, on: bool| {
            on.then(|| {
                let number = *at;
                *at += 1;
                number
            })
        };
        let in_old = matches!(kind, LineKind::Context | LineKind::Del);
        let in_new = matches!(kind, LineKind::Context | LineKind::Add);
        hunk.lines.push(DiffLine {
            kind,
            old: numbered(&mut old, in_old),
            new: numbered(&mut new, in_new),
            text: text.to_owned(),
        });
    }
    hunks
}

// The first old and new line numbers of `@@ -a[,b] +c[,d] @@ …`.
fn hunk_start(line: &str) -> Option<(i64, i64)> {
    let ranges = line.strip_prefix("@@ -")?;
    let (ranges, _) = ranges.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let first = |range: &str| range.split(',').next()?.parse::<i64>().ok();
    Some((first(old)?, first(new)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: LineKind, old: Option<i64>, new: Option<i64>, text: &str) -> DiffLine {
        DiffLine {
            kind,
            old,
            new,
            text: text.to_owned(),
        }
    }

    fn rest(status: &str, changes: i64, patch: Option<&str>) -> RestFile {
        RestFile {
            filename: "b.rs".to_owned(),
            previous_filename: (status == "renamed").then(|| "a.rs".to_owned()),
            status: status.to_owned(),
            additions: changes,
            deletions: 0,
            changes,
            patch: patch.map(str::to_owned),
            blob_url: Some("https://github.com/o/r/blob/abc/b.rs".to_owned()),
        }
    }

    #[test]
    fn lines_are_numbered_on_each_side_they_are_on() {
        let patch = "@@ -10,4 +10,5 @@ fn main() {\n keep\n-gone\n+came\n+also\n same";

        let hunks = parse_patch(patch);

        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].header, "@@ -10,4 +10,5 @@ fn main() {");
        assert_eq!(
            hunks[0].lines,
            vec![
                line(LineKind::Context, Some(10), Some(10), "keep"),
                line(LineKind::Del, Some(11), None, "gone"),
                line(LineKind::Add, None, Some(11), "came"),
                line(LineKind::Add, None, Some(12), "also"),
                line(LineKind::Context, Some(12), Some(13), "same"),
            ]
        );
    }

    #[test]
    fn a_second_hunk_restarts_the_numbers_from_its_header() {
        let patch = "@@ -1 +1 @@\n-a\n+b\n@@ -40,2 +40,2 @@\n x\n-y\n+z";

        let hunks = parse_patch(patch);

        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].lines[0], line(LineKind::Del, Some(1), None, "a"));
        assert_eq!(hunks[1].lines[0].old, Some(40));
        assert_eq!(hunks[1].lines[2], line(LineKind::Add, None, Some(41), "z"));
    }

    #[test]
    fn no_newline_at_the_end_is_a_note_without_numbers() {
        let patch =
            "@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file";

        let lines = &parse_patch(patch)[0].lines;

        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[1],
            line(LineKind::Note, None, None, "No newline at end of file")
        );
        assert_eq!(lines[2], line(LineKind::Add, None, Some(1), "new"));
    }

    #[test]
    fn a_new_file_counts_from_one_and_a_trimmed_blank_line_is_context() {
        let patch = "@@ -0,0 +1,3 @@\n+one\n+\n+three\n@@ -5,3 +7,3 @@\n a\n\n b";

        let hunks = parse_patch(patch);

        assert_eq!(hunks[0].lines[1], line(LineKind::Add, None, Some(2), ""));
        assert_eq!(
            hunks[1].lines[1],
            line(LineKind::Context, Some(6), Some(8), "")
        );
    }

    #[test]
    fn crlf_lines_lose_their_carriage_return_and_text_before_a_hunk_is_skipped() {
        let patch = "diff --git a/x b/x\r\n@@ -1 +1 @@\r\n-a\r\n+b\r\n";

        let hunks = parse_patch(patch);

        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].lines[1].text, "b");
    }

    #[test]
    fn a_malformed_header_and_an_empty_patch_hold_no_hunks() {
        assert!(parse_patch("").is_empty());
        assert!(parse_patch("@@ nonsense @@\n+a").is_empty());
    }

    #[test]
    fn a_file_without_a_patch_says_why() {
        let binary = diff_file(rest("modified", 0, None));
        assert!(binary.binary && !binary.too_large);

        let large = diff_file(rest("modified", 9000, None));
        assert!(large.too_large && !large.binary);

        let renamed = diff_file(rest("renamed", 0, None));
        assert!(!renamed.binary && !renamed.too_large);
        assert_eq!(renamed.old_path.as_deref(), Some("a.rs"));
        assert!(renamed.hunks.is_empty());

        let marked = diff_file(rest(
            "added",
            0,
            Some("Binary files /dev/null and b/x differ"),
        ));
        assert!(marked.binary);
    }

    #[test]
    fn a_patched_file_counts_its_rows() {
        let file = diff_file(rest("modified", 2, Some("@@ -1 +1,2 @@\n a\n+b")));

        assert_eq!(file.line_count, 2);
        assert_eq!(file.url, "https://github.com/o/r/blob/abc/b.rs");
        assert_eq!(
            serde_json::to_value(&file.hunks[0].lines[1]).unwrap()["kind"],
            "add"
        );
    }
}
