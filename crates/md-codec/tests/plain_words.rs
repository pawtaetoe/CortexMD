// A to-do line's words as the page shows them.

use md_codec::plain_words;

#[test]
fn a_line_reads_without_its_markdown() {
    let cases = [
        ("Cash for huts", "Cash for huts"),
        ("Get the **licence plate** off", "Get the licence plate off"),
        ("*a* ~~b~~ `c_d`", "a b c_d"),
        (
            "**P2, €30** at [**www.x.it**](https://www.x.it/a_b) now",
            "P2, €30 at www.x.it now",
        ),
        ("See [[Trips/Day 4|Day 4]] and [[Car]]", "See Day 4 and Car"),
        ("Show $x^2$", "Show x^2"),
        (r"Five \* six", "Five * six"),
        ("~$140 a night, 2 * 3", "~$140 a night, 2 * 3"),
        ("Ship #release", "Ship #release"),
        ("", ""),
    ];
    for (markdown, words) in cases {
        assert_eq!(plain_words(markdown), words, "{markdown}");
    }
}

#[test]
fn a_line_that_is_another_block_stays_as_written() {
    for markdown in ["# Title", "- nested"] {
        assert_eq!(plain_words(markdown), markdown);
    }
}
