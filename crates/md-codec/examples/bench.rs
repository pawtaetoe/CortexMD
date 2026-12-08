// Times parse and serialize of the 5,000-line note from `bench/longNote.js`.
// Run: cargo run --release -p md-codec --example bench [lines] [runs]

use std::time::{Duration, Instant};

// Canonical note bodies mixing the common block kinds, repeated in this order.
const BLOCKS: &[&[&str]] = &[
    &["## Weekly review"],
    &[
        "Sync merged the conflict copies, and search now ranks titles first. See [[projects/cortexmd]] for the plan.",
    ],
    &[
        "- Bump the version",
        "- Tag the commit",
        "  - Nested step",
        "- Publish the release",
    ],
    &["Euler's identity is $e^{i\\pi} + 1 = 0$ in one line, with *emphasis* and **strong** text."],
    &["- [ ] Open task", "- [x] Finished task"],
    &[
        "```js",
        "const total = items.reduce((sum, item) => sum + item.price, 0)",
        "```",
    ],
    &["会议记录：数据库索引和同步冲突。検索エンジンの週次レビュー。회의록과 주간 계획."],
    &[
        "> [!INFO] Heads up",
        "> The server keeps 90 days of merge bases.",
    ],
    &[
        "| Tool      | Purpose          |",
        "| --------- | ---------------- |",
        "| kb_search | Full-text search |",
        "| kb_read   | Read a note      |",
    ],
    &["1. Step one", "2. Step two", "3. Step three"],
    &[
        "<details>",
        "<summary>Release checklist</summary>",
        "",
        "Check the `.cortex/` folder before tagging.",
        "",
        "</details>",
    ],
    &["---"],
];
const SOFT_BREAK: &[&str] = &[
    "A paragraph with a soft line break",
    "that continues the same paragraph.",
];
const FILLER: &str = "Closing paragraph.";

// A canonical note body of exactly `lines` lines (at least 1), as `longNote` builds it.
fn long_note(lines: usize) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut left = lines as i64 + 1;
    let mut index = 0;
    // Each block costs a blank line before it; the first one's is dropped at the end.
    while left - BLOCKS[index % BLOCKS.len()].len() as i64 > 2 {
        let block = BLOCKS[index % BLOCKS.len()];
        out.push("");
        out.extend_from_slice(block);
        left -= block.len() as i64 + 1;
        index += 1;
    }
    if left % 2 != 0 {
        out.push("");
        out.extend_from_slice(SOFT_BREAK);
        left -= 3;
    }
    while left > 0 {
        out.extend_from_slice(&["", FILLER]);
        left -= 2;
    }
    format!("{}\n", out[1..].join("\n"))
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let lines: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(5_000);
    let runs: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(20);
    let markdown = long_note(lines);
    assert_eq!(markdown.lines().count(), lines);

    let mut parse_times = Vec::with_capacity(runs);
    let mut serialize_times = Vec::with_capacity(runs);
    let mut output = String::new();
    for _ in 0..runs {
        let started = Instant::now();
        let doc = md_codec::parse(&markdown);
        parse_times.push(started.elapsed());
        let started = Instant::now();
        output = md_codec::serialize(&doc);
        serialize_times.push(started.elapsed());
    }
    assert_eq!(
        output, markdown,
        "the long note must round-trip byte for byte"
    );

    let (parse, serialize) = (median(parse_times), median(serialize_times));
    println!(
        "{lines} lines, {} bytes, median of {runs} runs",
        markdown.len()
    );
    println!(
        "parse     {:>8.2} ms (budget 200 ms)",
        parse.as_secs_f64() * 1e3
    );
    println!("serialize {:>8.2} ms", serialize.as_secs_f64() * 1e3);
}
