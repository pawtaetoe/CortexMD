// Where a body's blocks start, and links taken back to the text they show.
use md_codec::{block_starts, parse};

#[test]
fn blocks_start_where_the_whole_text_says() {
    for (markdown, starts) in [
        ("", vec![]),
        ("one\n", vec![0]),
        ("one\ntwo\n\nthree\n", vec![0, 9]),
        ("# one\ntwo\n", vec![0, 6]),
        // A list and code go on past a blank line, a tag doesn't.
        ("- a\n\n  b\n\nc\n", vec![0, 10]),
        ("```\na\n\nb\n```\n\nc\n", vec![0, 14]),
        ("<div>\n\na\n\n</div>\n\nb\n", vec![0, 7, 10, 18]),
    ] {
        assert_eq!(block_starts(markdown), Some(starts), "{markdown:?}");
    }
}

#[test]
fn text_whose_blocks_read_one_another_has_no_starts() {
    for markdown in [
        "[a]\n\n[a]: https://x.y\n",
        "a <a href=\"x\">b\n\nc</a>\n",
        "a\r\n\r\nb\r\n",
    ] {
        assert_eq!(block_starts(markdown), None, "{markdown:?}");
    }
}

#[test]
fn a_link_unlinked_reads_as_the_text_it_shows() {
    for (linked, plain, count) in [
        ("See [[a|X]] and [[b|Y]].\n", "See X and [[b|Y]].\n", 1),
        ("[[a]] twice [[a|b]]\n", "a twice b\n", 2),
        (
            "> [!note] On [[a|X]]\n> [[a|X]]\n",
            "> [!note] On X\n> X\n",
            2,
        ),
        ("See [[a|C++ & *x*]].\n", "See C++ & x.\n", 1),
        ("See [[b]].\n", "See [[b]].\n", 0),
    ] {
        let mut read = parse(linked);
        assert_eq!(read.unlink("a"), count, "{linked:?}");
        assert_eq!(read, parse(plain), "{linked:?}");
    }
}
