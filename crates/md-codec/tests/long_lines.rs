// Very long single lines, such as pasted logs, stay fast and keep their text.

use std::time::{Duration, Instant};

use md_codec::{parse, parse_to_json, serialize};
use serde_json::Value;

// Debug-build budget for one parse and save.
const BUDGET: Duration = Duration::from_secs(2);

// Generous, so a busy machine does not fail it; quadratic lexing needs hours here.
const OPEN_BRACKETS_BUDGET: Duration = Duration::from_secs(60);

// Text of the parsed document in order, inline math included.
fn text_of(markdown: &str) -> String {
    let doc: Value = serde_json::from_str(&parse_to_json(markdown)).unwrap();
    let mut out = String::new();
    collect_text(&doc, &mut out);
    out
}

fn collect_text(node: &Value, out: &mut String) {
    if let Some(text) = node["text"].as_str() {
        out.push_str(text);
    }
    if let Some(latex) = node["attrs"]["latex"].as_str() {
        out.push_str(latex);
    }
    for child in node["content"].as_array().into_iter().flatten() {
        collect_text(child, out);
    }
}

// Parses and saves `markdown` within budget, and the saved form is stable.
fn assert_fast_and_stable(markdown: &str) {
    let start = Instant::now();
    let saved = serialize(&parse(markdown));
    let elapsed = start.elapsed();
    assert!(elapsed < BUDGET, "took {elapsed:?}");
    assert_eq!(serialize(&parse(&saved)), saved);
}

#[test]
fn long_line_of_plain_text() {
    let markdown = "a".repeat(100_000);
    assert_fast_and_stable(&markdown);
    assert_eq!(text_of(&markdown), markdown);
}

#[test]
fn many_uneven_tables_in_one_paragraph() {
    assert_fast_and_stable(&"| a | b |\n| --- |\n".repeat(1_000));
}

// Past the regex backtrack limit, which once dropped the whole run.
#[test]
fn very_long_line_of_plain_text() {
    let markdown = "a".repeat(400_000);
    assert_eq!(text_of(&markdown), markdown);
}

#[test]
fn long_line_of_literal_characters() {
    for unit in ["a]", "&a", "|a", "a "] {
        let markdown = format!("{}b", unit.repeat(50_000));
        assert_fast_and_stable(&markdown);
        assert_eq!(text_of(&markdown), markdown, "{unit:?}");
    }
}

#[test]
fn long_line_with_one_unclosed_backtick() {
    let markdown = format!("`{}", "a".repeat(100_000));
    assert_fast_and_stable(&markdown);
    assert_eq!(text_of(&markdown), markdown);
}

#[test]
fn long_line_of_backslashes() {
    // Each pair is one escaped backslash.
    let markdown = "\\".repeat(100_000);
    assert_fast_and_stable(&markdown);
    assert_eq!(text_of(&markdown), "\\".repeat(50_000));
}

#[test]
fn long_line_url() {
    let markdown = format!("https://example.com/{}", "a".repeat(100_000));
    assert_fast_and_stable(&markdown);
    assert_eq!(text_of(&markdown), markdown);
}

// Each is read to its own end, not to the end of the run.
#[test]
fn long_line_of_links_with_nothing_between() {
    for unit in [
        "![a](https://b.example/c_(d).png)![](https://b.example)",
        "[a](https://b.example)[c](https://d.example)",
    ] {
        let markdown = unit.repeat(500);
        assert_fast_and_stable(&markdown);
        assert_eq!(serialize(&parse(&markdown)), format!("{markdown}\n"));
    }
}

// Inline lexing of these is quadratic, as in marked, so they stay short.
#[test]
fn long_line_of_delimiters_keeps_letters() {
    for unit in [
        "*a", "_a", "**a", "[a", "[[a", "![a", "``a", "<a", "$a", "~~a", "<u>a",
    ] {
        let markdown = unit.repeat(1_000);
        assert_fast_and_stable(&markdown);
        let letters = text_of(&markdown).matches('a').count();
        assert_eq!(letters, 1_000, "{unit:?}");
    }
}

// Code spans, links and brackets around them are each read once.
#[test]
fn long_line_with_code_spans() {
    for unit in [
        "`a` ",
        "`\\` ",
        "`` ` `` ",
        "[a`](u) ",
        "\\[a\n](u) ",
        "[ `",
    ] {
        let count = 100_000 / unit.len();
        let markdown = format!("{}`b`", unit.repeat(count));
        let start = Instant::now();
        let saved = serialize(&parse(&markdown));
        let elapsed = start.elapsed();
        assert!(elapsed < OPEN_BRACKETS_BUDGET, "{unit:?} took {elapsed:?}");
        assert_eq!(serialize(&parse(&saved)), saved, "{unit:?}");
    }
}

// Pasted minified data. Quadratic lexing would take minutes in release, hours in debug.
#[test]
fn long_line_of_open_brackets() {
    for unit in ["[", "<"] {
        let markdown = unit.repeat(100_000);
        let start = Instant::now();
        let saved = serialize(&parse(&markdown));
        let elapsed = start.elapsed();
        assert!(elapsed < OPEN_BRACKETS_BUDGET, "{unit:?} took {elapsed:?}");
        assert_eq!(serialize(&parse(&saved)), saved, "{unit:?}");
        assert_eq!(text_of(&markdown), markdown, "{unit:?}");
    }
}

// The saved form of `<`×400,000. Past the regex stack and backtrack limits,
// it once came back as bare text with its entities left encoded.
#[test]
fn very_long_line_of_entities() {
    let markdown = "&lt;".repeat(400_000);
    let start = Instant::now();
    let doc: Value = serde_json::from_str(&parse_to_json(&markdown)).unwrap();
    let saved = serialize(&parse(&markdown));
    let elapsed = start.elapsed();
    assert!(elapsed < OPEN_BRACKETS_BUDGET, "took {elapsed:?}");
    assert_eq!(doc["content"].as_array().map(Vec::len), Some(1));
    assert_eq!(doc["content"][0]["type"], "paragraph");
    // Plain `assert!`: a failed `assert_eq!` would print megabytes.
    assert!(text_of(&markdown) == "<".repeat(400_000));
    // Same as a short line, which saves as `&lt;\n`.
    assert_eq!(serialize(&parse("&lt;")), "&lt;\n");
    assert!(
        saved == format!("{markdown}\n"),
        "saved {} bytes",
        saved.len()
    );
}

// Past about 70,000 lines the backtrack limit once split the block line by line.
#[test]
fn paragraph_of_many_lines() {
    let markdown = "a\n".repeat(100_000);
    let doc: Value = serde_json::from_str(&parse_to_json(&markdown)).unwrap();
    assert_eq!(doc["content"].as_array().map(Vec::len), Some(1));
    assert_eq!(doc["content"][0]["type"], "paragraph");
    assert!(text_of(&markdown) == markdown.trim_end());
}

#[test]
fn table_of_many_rows() {
    let markdown = format!("|a|b|\n|-|-|\n{}", "|c|d|\n".repeat(100_000));
    let doc: Value = serde_json::from_str(&parse_to_json(&markdown)).unwrap();
    assert_eq!(doc["content"].as_array().map(Vec::len), Some(1));
    let rows = doc["content"][0]["content"].as_array().map(Vec::len);
    assert_eq!(rows, Some(100_001));
}
