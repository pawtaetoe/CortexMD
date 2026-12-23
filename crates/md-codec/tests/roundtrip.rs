// Property test: parse -> serialize reaches a fixed point after one pass.
// Generated Markdown need not be canonical; the first round trip
// normalizes it and the second must not change it.

use md_codec::{parse, serialize};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

fn round_trip(markdown: &str) -> String {
    serialize(&parse(markdown))
}

fn word() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9]{1,6}"
}

// Characters with Markdown meaning, to stress escaping.
fn punct() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "#", "*", "_", "[", "]", "\\", "<", ">", "(", ")", "\"", "~", "|", "$", "!", "&", ":", "-",
        "+", ".", "=", "`",
    ])
    .prop_map(str::to_string)
}

// Words and punctuation, single-space separated.
fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![3 => word(), 1 => punct()], 1..5)
        .prop_map(|parts| parts.join(" "))
}

fn plain() -> impl Strategy<Value = String> {
    prop::collection::vec(word(), 1..4).prop_map(|parts| parts.join(" "))
}

fn code_span() -> impl Strategy<Value = String> {
    (1usize..4, text()).prop_map(|(fence, body)| {
        let fence = "`".repeat(fence);
        format!("{fence} {body} {fence}")
    })
}

fn link() -> impl Strategy<Value = String> {
    let href = prop::collection::vec(prop_oneof![word(), punct()], 1..4)
        .prop_map(|parts| format!("https://x.y/{}", parts.concat()));
    let title = prop::option::of(text());
    // Labels lead with a word, as an empty link is dropped.
    (word(), text(), href, title).prop_map(|(lead, label, href, title)| {
        let label = format!("{lead} {}", label.replace(['[', ']'], ""));
        let href = href.replace(['<', '>', '\\', '(', ')', ' '], "");
        match title {
            Some(title) => {
                let title = title.replace(['"', '\\'], "");
                format!("[{label}](<{href}> \"{title}\")")
            }
            None => format!("[{label}]({href})"),
        }
    })
}

fn bare_url() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![word(), Just("/".to_string())], 1..4)
        .prop_map(|parts| format!("https://example.com/{}", parts.concat()))
}

fn wikilink() -> impl Strategy<Value = String> {
    (plain(), prop::option::of(word()), prop::option::of(plain())).prop_map(
        |(path, heading, alias)| {
            let path = path.replace(' ', "/");
            let heading = heading.map(|h| format!("#{h}")).unwrap_or_default();
            let alias = alias.map(|a| format!("|{a}")).unwrap_or_default();
            format!("[[{path}{heading}{alias}]]")
        },
    )
}

fn inline() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => text(),
        1 => plain().prop_map(|t| format!("*{t}*")),
        1 => plain().prop_map(|t| format!("**{t}**")),
        1 => plain().prop_map(|t| format!("~~{t}~~")),
        1 => code_span(),
        1 => link(),
        1 => bare_url(),
        1 => wikilink(),
        1 => plain().prop_map(|t| format!("${t}$")),
        1 => plain().prop_map(|t| format!("<mark data-c=\"c1\">{t}</mark>")),
    ]
}

// Leads with a word, so it starts no block. A backslash at the line end,
// or on a line of its own, is a hard break.
fn line() -> impl Strategy<Value = String> {
    let words = (word(), prop::collection::vec(inline(), 0..3)).prop_map(|(lead, parts)| {
        let line = [vec![lead], parts].concat().join(" ");
        line.trim_end_matches(' ').to_string()
    });
    prop_oneof![9 => words, 1 => Just("\\".to_string())]
}

fn paragraph() -> impl Strategy<Value = String> {
    prop::collection::vec(line(), 1..3).prop_map(|lines| lines.join("\n"))
}

fn heading() -> impl Strategy<Value = String> {
    (1usize..7, line()).prop_map(|(level, text)| format!("{} {text}", "#".repeat(level)))
}

// Backtick-only body lines are shorter than the fence, so they don't
// close it.
fn code_block() -> impl Strategy<Value = String> {
    let fence = prop_oneof![
        (3usize..6).prop_map(|n| "`".repeat(n)),
        (3usize..5).prop_map(|n| "~".repeat(n)),
    ];
    fence.prop_flat_map(|fence| {
        let short = (1..fence.len()).prop_map(|n| "`".repeat(n));
        let long = (1usize..6).prop_map(|n| "`".repeat(n));
        let body_line = prop_oneof![
            plain(),
            short,
            (long, word()).prop_map(|(b, w)| format!("{b}{w}")),
        ];
        (
            prop::option::of(prop::sample::select(vec!["js", "md", "sh"])),
            prop::collection::vec(body_line, 0..4),
        )
            .prop_map(move |(info, body)| {
                let mut out = format!("{fence}{}\n", info.unwrap_or_default());
                for line in body {
                    out.push_str(&line);
                    out.push('\n');
                }
                out.push_str(&fence);
                out
            })
    })
}

fn table() -> impl Strategy<Value = String> {
    (1usize..4, 1usize..3).prop_flat_map(|(cols, rows)| {
        prop::collection::vec(prop::collection::vec(plain(), cols), rows + 1).prop_map(
            move |grid| {
                let row = |cells: &Vec<String>| format!("| {} |", cells.join(" | "));
                let mut lines = vec![row(&grid[0]), row(&vec!["---".to_string(); cols])];
                lines.extend(grid[1..].iter().map(row));
                lines.join("\n")
            },
        )
    })
}

// Rows of any length, a header and its delimiter row included: a table only when those two
// agree, else text.
fn uneven_table() -> impl Strategy<Value = String> {
    let cells = |cell: BoxedStrategy<String>| {
        prop::collection::vec(cell, 1..4).prop_map(|cells| format!("| {} |", cells.join(" | ")))
    };
    let delimiter = prop::sample::select(vec!["---", ":--", "--:", ":-:"]).prop_map(str::to_string);
    (
        prop::option::of(word()),
        cells(plain().boxed()),
        cells(delimiter.boxed()),
        prop::collection::vec(cells(plain().boxed()), 0..3),
    )
        .prop_map(|(above, header, delimiter, rows)| {
            let head = above.into_iter().chain([header, delimiter]);
            head.chain(rows).collect::<Vec<_>>().join("\n")
        })
}

// Links, images and definitions kept as text.
fn plain_link() -> impl Strategy<Value = String> {
    (word(), word(), 0..10).prop_map(|(label, address, form)| match form {
        0 => format!("x [{label}](obsidian://{address}) y"),
        1 => format!("![{label}](https://{address} \"t\")"),
        2 => format!("<obsidian://{address}>"),
        3 => format!("[*{label}*][{address}]\n\n[{address}]: obsidian://{label}"),
        4 => format!("x [![{label}](img/{address})](https://{address}) y"),
        5 => format!("![{label}][{address}] [{label}][{address}]\n\n[{address}]: {label}"),
        6 => format!("\\[{label}] [](https://{address})\n\n[{label}]: {address}"),
        7 => format!("[{label}]: obsidian://{address}"),
        _ => format!("[{label}]: https://{address}"),
    })
}

// Initials, or a lettered list where the letters follow each other.
fn lettered() -> impl Strategy<Value = String> {
    let letter = prop::sample::select(vec!["A", "B", "J", "K", "a", "b", "c", "d", "i", "ii"]);
    let separator = prop::sample::select(vec!["\n", "\n\n"]);
    let line = (letter, plain()).prop_map(|(letter, text)| format!("{letter}. {text}"));
    (prop::collection::vec(line, 1..4), separator)
        .prop_map(|(lines, separator)| lines.join(separator))
}

fn leaf_block() -> impl Strategy<Value = String> {
    prop_oneof![
        5 => paragraph(),
        2 => heading(),
        2 => code_block(),
        1 => table(),
        1 => uneven_table(),
        1 => plain_link(),
        1 => lettered(),
        1 => Just("---".to_string()),
        // A list whose only item is empty.
        1 => Just("-".to_string()),
        1 => Just("1.".to_string()),
        1 => plain().prop_map(|t| format!("$$\n{t}\n$$")),
        1 => word().prop_map(|w| format!("![[{w}.png]]")),
    ]
}

fn indent(block: &str, prefix: &str, first: &str) -> String {
    block
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let lead = if i == 0 { first } else { prefix };
            if l.is_empty() && lead.trim().is_empty() {
                String::new()
            } else {
                format!("{lead}{l}").trim_end().to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn list(item: BoxedStrategy<String>) -> impl Strategy<Value = String> {
    let bullet = prop::sample::select(vec!["- ", "- [ ] ", "- [x] "]);
    (bullet, prop::collection::vec(item, 1..4)).prop_map(|(marker, items)| {
        items
            .iter()
            .map(|item| indent(item, "  ", marker))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn ordered_list(item: BoxedStrategy<String>) -> impl Strategy<Value = String> {
    (0..3usize, prop::collection::vec(item, 1..4)).prop_map(|(start, items)| {
        items
            .iter()
            .enumerate()
            .map(|(i, item)| indent(item, "   ", &format!("{}. ", i + start)))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

// Blocks a blank line apart.
fn blocks(
    block: impl Strategy<Value = String>,
    count: std::ops::Range<usize>,
) -> impl Strategy<Value = String> {
    prop::collection::vec(block, count).prop_map(|blocks| blocks.join("\n\n"))
}

fn block() -> impl Strategy<Value = String> {
    leaf_block().prop_recursive(2, 12, 3, |inner| {
        let blocks = blocks(inner.clone(), 1..3).boxed();
        // A heading or code block may open an item.
        let head = prop_oneof![8 => line(), 1 => heading(), 1 => code_block()];
        let item = (head, prop::option::of(inner.clone()))
            .prop_map(|(head, child)| match child {
                Some(child) => format!("{head}\n{child}"),
                None => head,
            })
            .boxed();
        prop_oneof![
            list(item.clone()),
            ordered_list(item),
            blocks.clone().prop_map(|b| indent(&b, "> ", "> ")),
            (
                prop::sample::select(vec!["INFO", "TIP", "WARNING", "ERROR"]),
                prop::option::of(plain()),
                blocks.clone(),
            )
                .prop_map(|(kind, title, body)| {
                    let title = title.map(|t| format!(" {t}")).unwrap_or_default();
                    indent(&format!("[!{kind}]{title}\n{body}"), "> ", "> ")
                }),
            (plain(), blocks).prop_map(|(summary, body)| {
                format!("<details>\n<summary>{summary}</summary>\n\n{body}\n\n</details>")
            }),
        ]
    })
}

fn document() -> impl Strategy<Value = String> {
    blocks(block(), 1..5).prop_map(|blocks| blocks + "\n")
}

fn config() -> Config {
    Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x00C0_DEC0),
        failure_persistence: None,
        ..Config::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn serialize_reaches_a_fixed_point_after_one_round_trip(markdown in document()) {
        let once = round_trip(&markdown);
        let twice = round_trip(&once);
        prop_assert_eq!(&twice, &once, "input:\n{}", markdown);
    }
}

// Minimal inputs that once did not reach a fixed point.
fn assert_stable(markdown: &str) {
    let once = round_trip(markdown);
    assert_eq!(round_trip(&once), once, "input: {markdown:?}");
}

#[test]
fn ordered_item_continuation_line_is_stable() {
    assert_stable("1. a\n\n   para\n   more\n");
}

#[test]
fn blank_code_span_in_list_item_is_stable() {
    assert_stable("- ` ` x\n");
}

#[test]
fn hard_break_at_line_start_is_stable() {
    assert_stable("A\n\\\n0\n");
}

#[test]
fn lone_empty_list_item_is_stable() {
    assert_stable("-\n");
}

#[test]
fn empty_ordered_items_are_stable() {
    for markdown in ["1.\n", "1.\n2. b\n", "- a\n  1.\n", "1.\n   - a\n"] {
        assert_stable(markdown);
    }
}

#[test]
fn link_label_trailing_space_in_heading_is_stable() {
    assert_stable("# a [0 ](u)\n");
}

#[test]
fn code_span_holding_backticks_is_stable() {
    assert_stable("`` 0 ``` `` *a* `b`\n");
}

#[test]
fn code_span_ending_in_backslash_is_stable() {
    assert_stable("` 0 \\ ` *a* ` a `\n");
}

#[test]
fn escape_after_code_block_in_list_item_is_stable() {
    assert_stable("- a\n  ```\n  x\n  ```\n  \\*b\n");
}

#[test]
fn backslash_in_code_span_after_code_block_is_stable() {
    assert_stable("- a\n  ```\n  x\n  ```\n  `a\\b`\n");
}

#[test]
fn hash_in_list_item_continuation_is_stable() {
    assert_stable("- A\n  b #\n  c\n");
}

#[test]
fn toggle_in_ordered_item_is_stable() {
    assert_stable(
        "1. a\n   <details>\n   <summary>a\n\n   | 0 |\n   | --- |\n   | a |\n\n   </details>\n",
    );
}

#[test]
fn bracket_line_before_escaped_bracket_is_stable() {
    assert_stable("[\n[0 \\](https://x.y/a)\n");
}

#[test]
fn code_block_leading_a_bullet_item_keeps_its_content() {
    let input = "- ```\n  x\n  ```\n";
    let once = round_trip(input);
    let twice = round_trip(&once);
    assert_eq!(twice, once);
    assert!(twice.contains("```\n  x\n  ```"), "content lost: {twice:?}");
}

#[test]
fn blank_first_paragraph_before_a_nested_list_is_stable() {
    let once = round_trip("- &#32;\n  - b\n");
    let twice = round_trip(&once);
    assert_eq!(twice, once);
    assert!(twice.contains("\n  - b"), "nested list lost: {twice:?}");
}

#[test]
fn heading_leading_an_item_is_kept() {
    for input in ["- # a\n", "1. # a\n"] {
        assert_eq!(round_trip(input), input);
    }
}

#[test]
fn code_block_on_a_numbered_or_task_marker_line_is_kept() {
    for (input, expected) in [
        (
            "1. ```\n   x\n   ```\n",
            "1. &nbsp;\n   ```\n   x\n   ```\n",
        ),
        ("- [ ] ```\n  x\n  ```\n", "- [ ] \n  ```\n  x\n  ```\n"),
    ] {
        assert_eq!(round_trip(input), expected);
        assert_stable(input);
    }
}

#[test]
fn numbered_item_in_a_bullet_in_a_numbered_item_keeps_its_level() {
    let empty = round_trip("1. a\n   - b\n     1.\n");
    assert_eq!(empty, "1. a\n   - b\n     1. &nbsp;\n");
    assert_eq!(round_trip(&empty), empty);
    let text = "1. a\n   - b\n     1. x\n";
    assert_eq!(round_trip(text), text);
}

#[test]
fn embed_in_a_numbered_item_after_a_lone_marker_is_kept() {
    let once = round_trip("1.\n\n1. a\n   ![[b.png]]\n");
    assert_eq!(once, "1. \n2. a\n   ![[b.png]]\n");
    assert_eq!(round_trip(&once), once);
}
