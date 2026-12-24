// A text rewritten a few blocks at a time comes out as the whole of it does, within limits.

use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, Rewrite, Stopped, parse, rewrite, serialize};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

fn limits(memory: usize, time: Duration) -> Limits {
    let until = Instant::now() + time;
    Limits {
        memory,
        goes_on: Rc::new(move || Instant::now() < until),
    }
}

fn rewritten(markdown: &str, limits: &Limits) -> Result<Rewrite<1>, Stopped> {
    rewrite(markdown, limits, |part| [part])
}

fn assert_as_whole(markdown: &str) {
    let done = rewritten(markdown, &limits(usize::MAX, Duration::MAX / 4)).unwrap();
    let whole = parse(markdown);
    let (mut links, mut of_whole) = (done.links, whole.links());
    links.sort();
    of_whole.sort();
    assert_eq!(links, of_whole, "{markdown:?}");
    assert_eq!(done.written, [serialize(&whole)], "{markdown:?}");
}

// Every block and list marker the codec reads, which the next ones may go on with.
const BLOCKS: [&str; 44] = [
    "- ",
    "* ",
    "+ ",
    "1. ",
    "2) ",
    "a. ",
    "b. ",
    "c) ",
    "B. ",
    "D) ",
    "ii. ",
    "iii) ",
    "I. ",
    "- [ ] ",
    "1. [x] ",
    "> ",
    "> [!note] ",
    "# ",
    "```\n",
    "````",
    "~~~\n",
    "~~~~",
    "$$\n",
    "$$",
    "    ",
    "| a |\n| - |\n| ",
    "<!-- column-widths: 5 -->\n",
    "<details>\n<summary>s</summary>\n\n",
    "</details>",
    "<div>",
    "</div>",
    "<!-- ",
    "-->",
    "<pre>",
    "[x]: y",
    "[^1]: ",
    "---",
    "===",
    "&nbsp;",
    "![[f.png]]",
    "<a href=\"b\">",
    "</a>",
    "  ",
    "",
];

fn line() -> impl Strategy<Value = String> {
    let indent = prop::sample::select(vec!["", "", "", "  ", "   ", "> "]);
    let block = prop::sample::select(BLOCKS.to_vec());
    let text = prop::sample::select(vec!["", "x", "[[a|b]]", "[[a]]", "[x]", "**b** `c`"]);
    let end = prop::sample::select(vec!["\n", "\n\n", "\n\n", "\n\n\n"]);
    (indent, block, text, end).prop_map(|(a, b, c, d)| [a, b, c, d].concat())
}

proptest! {
    #![proptest_config(Config {
        cases: 4_000,
        rng_seed: RngSeed::Fixed(28),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn any_blocks_are_rewritten_as_in_the_whole(lines in prop::collection::vec(line(), 1..9)) {
        assert_as_whole(&lines.concat());
    }
}

#[test]
fn a_block_that_goes_on_past_blank_lines_is_not_cut() {
    for markdown in [
        "a. x\n\nb. ````\n   [[a]]\n",
        "ii) x\n\niii) ```[[a]]\n",
        "<details>\n<summary>s</summary>\n\nx\n\n[[a]]\n\n</details>\n\ny\n",
        "[[a]] [x]\n\ny\n\n[x]: https://a.b\n",
        "<a href=\"b\">\n\nhttps://a.b/[[a]]\n\n</a>\n",
        "- a\n\n<!-- -->\n\n- b\n\n1. c\n\n2) d\n",
    ] {
        assert_as_whole(markdown);
    }
}

#[test]
fn a_text_that_takes_too_much_memory_is_stopped() {
    let deep = format!("{}{}", "- ".repeat(99), "a".repeat(1_000_000));
    let stopped = rewritten(&deep, &limits(64 << 20, Duration::MAX / 4));
    assert_eq!(stopped.err(), Some(Stopped::TooLarge));
}

// One line, so all of it is a single step of the lexer.
#[test]
fn a_step_that_takes_too_long_is_stopped() {
    let line = "**[[a]]** ".repeat(100_000);
    let started = Instant::now();
    let stopped = rewritten(&line, &limits(usize::MAX, Duration::from_millis(100)));
    assert_eq!(stopped.err(), Some(Stopped::Ended));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(2), "{took:?}");
}
