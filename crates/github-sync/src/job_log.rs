// A job's log parsed into sections by its `##[group]` markers, with timestamps and colour
// codes stripped and errors marked (github-web plan, Logs).

use serde::Serialize;

// Most of a log kept: the last 2 MB.
pub const LOG_TAIL_BYTES: usize = 2 * 1024 * 1024;
// Lines before the first group: the runner's own set-up.
const LEAD_TITLE: &str = "Set up job";
// Lines before the first group once the start was cut away.
const CUT_TITLE: &str = "Earlier output";
const ERROR_MARK: &str = "##[error]";

// `depth`: how many groups inside its section's own the line sits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogLine {
    pub text: String,
    pub error: bool,
    pub depth: i64,
}

// One top-level `##[group]` and what follows it until the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogSection {
    pub title: String,
    pub lines: Vec<LogLine>,
    pub has_error: bool,
}

// - `first_error`: the index of the first section holding an error.
// - `cut`: only the last `LOG_TAIL_BYTES` were kept.
// - `url`: the job on github.com.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobLog {
    pub sections: Vec<LogSection>,
    pub first_error: Option<i64>,
    pub cut: bool,
    pub url: String,
}

pub fn parse_log(text: &str, url: String) -> JobLog {
    let (kept, cut) = tail(text);
    let mut sections: Vec<LogSection> = Vec::new();
    // Groups open now; the section's own is the first.
    let mut open: i64 = 0;
    for raw in kept.lines() {
        let line = strip_ansi(strip_timestamp(raw.trim_start_matches('\u{feff}')));
        if let Some(title) = line.strip_prefix("##[group]") {
            if open == 0 {
                sections.push(section(title));
                open = 1;
                continue;
            }
        } else if line.starts_with("##[endgroup]") {
            open = (open - 1).max(0);
            continue;
        }
        if sections.is_empty() {
            sections.push(section(if cut { CUT_TITLE } else { LEAD_TITLE }));
        }
        let error = line.starts_with(ERROR_MARK);
        let nested_group = line.starts_with("##[group]");
        let depth = (open - 1).max(0);
        if nested_group {
            open += 1;
        }
        let current = sections.last_mut().expect("a section was pushed above");
        current.has_error |= error;
        current.lines.push(LogLine {
            text: unmarked(&line).to_owned(),
            error,
            depth,
        });
    }
    let first_error = sections
        .iter()
        .position(|section| section.has_error)
        .and_then(|at| i64::try_from(at).ok());
    JobLog {
        sections,
        first_error,
        cut,
        url,
    }
}

fn section(title: &str) -> LogSection {
    LogSection {
        title: title.to_owned(),
        lines: Vec::new(),
        has_error: false,
    }
}

// The last `LOG_TAIL_BYTES` from the start of a line; a line cut part-way is dropped.
fn tail(text: &str) -> (&str, bool) {
    if text.len() <= LOG_TAIL_BYTES {
        return (text, false);
    }
    let mut start = text.len() - LOG_TAIL_BYTES;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    if !text[..start].ends_with('\n') {
        // One line longer than the tail is kept from the cut on.
        if let Some(at) = text[start..].find('\n') {
            start += at + 1;
        }
    }
    (&text[start..], true)
}

// `2026-12-14T09:00:00.1234567Z text` → `text`.
fn strip_timestamp(line: &str) -> &str {
    let (stamp, rest) = line.split_once(' ').unwrap_or((line, ""));
    let bytes = stamp.as_bytes();
    let looks = bytes.len() >= 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && stamp.ends_with('Z')
        && bytes[..4].iter().all(u8::is_ascii_digit);
    if looks { rest } else { line }
}

// Without colour and other terminal escape codes.
fn strip_ansi(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte from `@` to `~`.
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            // OSC: until BEL or ESC `\`.
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}

// The text after a `##[error]`, `##[warning]` or other runner mark.
fn unmarked(line: &str) -> &str {
    line.strip_prefix("##[")
        .and_then(|rest| rest.split_once(']'))
        .filter(|(mark, _)| mark.chars().all(|c| c.is_ascii_alphabetic()))
        .map_or(line, |(_, text)| text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/o/r/actions/runs/1/job/2";

    fn parsed(text: &str) -> JobLog {
        parse_log(text, URL.to_owned())
    }

    fn texts(section: &LogSection) -> Vec<&str> {
        section
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect()
    }

    #[test]
    fn steps_split_at_top_level_groups_with_set_up_lines_first() {
        let log = "\u{feff}2026-12-14T09:00:00.0000000Z Current runner version: '2.320.0'
2026-12-14T09:00:01.0000000Z ##[group]Run actions/checkout@v4
2026-12-14T09:00:01.1000000Z with:
2026-12-14T09:00:01.2000000Z ##[endgroup]
2026-12-14T09:00:02.0000000Z Syncing repository
2026-12-14T09:00:03.0000000Z ##[group]Run cargo test
2026-12-14T09:00:04.0000000Z test ok
";

        let parsed = parsed(log);

        let titles: Vec<&str> = parsed.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Set up job", "Run actions/checkout@v4", "Run cargo test"]
        );
        assert_eq!(
            texts(&parsed.sections[0]),
            ["Current runner version: '2.320.0'"]
        );
        assert_eq!(texts(&parsed.sections[1]), ["with:", "Syncing repository"]);
        assert!(parsed.sections[1].lines.iter().all(|line| line.depth == 0));
        assert_eq!(parsed.first_error, None);
        assert!(!parsed.cut);
        assert_eq!(parsed.url, URL);
    }

    #[test]
    fn nested_groups_deepen_their_lines_and_close_back() {
        let log = "##[group]Run build
outer
##[group]Inner
inside
##[group]Deeper
deepest
##[endgroup]
back inside
##[endgroup]
outer again
##[endgroup]
output";

        let section = &parsed(log).sections[0];

        let depths: Vec<(&str, i64)> = section
            .lines
            .iter()
            .map(|line| (line.text.as_str(), line.depth))
            .collect();
        assert_eq!(
            depths,
            [
                ("outer", 0),
                ("Inner", 0),
                ("inside", 1),
                ("Deeper", 1),
                ("deepest", 2),
                ("back inside", 1),
                ("outer again", 0),
                ("output", 0),
            ]
        );
    }

    #[test]
    fn errors_are_marked_and_the_first_failing_section_named() {
        let log = "##[group]Run lint
fine
##[endgroup]
##[group]Run test
##[endgroup]
##[warning]slow
##[error]Process completed with exit code 1.
##[group]Post job
##[error]again";

        let parsed = parsed(log);

        assert_eq!(parsed.first_error, Some(1));
        let failing = &parsed.sections[1];
        assert!(failing.has_error);
        assert_eq!(
            texts(failing),
            ["slow", "Process completed with exit code 1."]
        );
        assert!(!failing.lines[0].error);
        assert!(failing.lines[1].error);
        assert!(!parsed.sections[0].has_error);
        assert!(parsed.sections[2].has_error);
    }

    #[test]
    fn colour_codes_and_timestamps_are_stripped_but_text_like_them_kept() {
        let log = "2026-12-14T09:00:00.0000000Z \u{1b}[36;1mcargo test\u{1b}[0m
\u{1b}]8;;https://x\u{7}link\u{1b}]8;;\u{1b}\\ text
2026-12-14T09:00:01Z
2026 was a good year
[x] done";

        let parsed = parsed(log);

        assert_eq!(
            texts(&parsed.sections[0]),
            [
                "cargo test",
                "link text",
                "",
                "2026 was a good year",
                "[x] done"
            ]
        );
    }

    #[test]
    fn a_log_over_the_tail_keeps_its_end_from_the_next_whole_line() {
        let line = "x".repeat(99);
        let mut log = String::from("##[group]Run first\n");
        while log.len() <= LOG_TAIL_BYTES + 500 {
            log.push_str(&line);
            log.push('\n');
        }
        log.push_str("##[group]Run last\nthe end\n");

        let parsed = parsed(&log);

        assert!(parsed.cut);
        assert_eq!(parsed.sections[0].title, "Earlier output");
        assert!(
            parsed.sections[0]
                .lines
                .iter()
                .all(|kept| kept.text == line)
        );
        assert_eq!(parsed.sections[1].title, "Run last");
        assert_eq!(texts(&parsed.sections[1]), ["the end"]);
    }

    #[test]
    fn a_cut_inside_a_character_moves_to_its_end() {
        // Each `é` is two bytes, so the cut lands inside one.
        let log = format!("{}\nlast", "é".repeat(LOG_TAIL_BYTES / 2 + 1));

        let parsed = parsed(&log);

        assert!(parsed.cut);
        assert_eq!(texts(&parsed.sections[0]), ["last"]);
    }

    #[test]
    fn one_line_longer_than_the_tail_is_kept_from_the_cut() {
        let log = "y".repeat(LOG_TAIL_BYTES + 10);

        let parsed = parsed(&log);

        assert!(parsed.cut);
        assert_eq!(parsed.sections[0].lines[0].text.len(), LOG_TAIL_BYTES);
    }

    #[test]
    fn an_empty_log_has_no_sections() {
        let parsed = parsed("");

        assert!(parsed.sections.is_empty());
        assert_eq!(parsed.first_error, None);
    }
}
