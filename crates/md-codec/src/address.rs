// Links that stand where one small edit makes them part of a web address, which the editor then
// writes with the link's name as text: `https: //a.b/[[link]]` without the space.

use crate::model::Document;

const SCHEMES: [&str; 3] = ["https://", "http://", "www."];
// What the rest of an address starts with, or a mistyped one has, where a scheme is not whole.
const PARTS: [&str; 3] = ["//", "www", "ww."];
// How much of the text before a link is looked at.
const MAX_BEFORE: usize = 1024;

// The links of `document` near an address, where `before` is the end of the text above it and
// becomes that of this one.
pub(crate) fn near_addresses(document: &Document, before: &mut String) -> Vec<String> {
    let mut near = Vec::new();
    document.text_before_links(before, |link, before| {
        if is_near(before) {
            near.push(link);
        }
    });
    near
}

// Drops all but the end of `before`, now and then.
pub(crate) fn keep_end(before: &mut String) {
    if before.len() > 4 * MAX_BEFORE {
        let start = (before.len() - MAX_BEFORE..).find(|at| before.is_char_boundary(*at));
        before.drain(..start.unwrap_or_default());
    }
}

// Whether a link after `before` is, but for a space or a character or two of its scheme, at the
// end of an address no link holds yet.
fn is_near(before: &str) -> bool {
    let (rest, word) = split_word(before);
    let word = word.to_ascii_lowercase();
    if PARTS.iter().any(|part| word.contains(part)) {
        return true;
    }
    let joined = split_word(rest.trim_end()).1.to_ascii_lowercase() + &word;
    SCHEMES.iter().any(|scheme| joined.contains(scheme))
}

// `text` up to its last word, and that; an empty one after a space.
fn split_word(text: &str) -> (&str, &str) {
    text.split_at(text.trim_end_matches(|c: char| !c.is_whitespace()).len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(markdown: &str) -> bool {
        !near_addresses(&crate::parse(markdown), &mut String::new()).is_empty()
    }

    #[test]
    fn a_link_one_edit_from_an_address_is_near_it() {
        for markdown in [
            "Links: https:\n//a.b/[[x]]\n",
            "Links: https:\n\n//a.b/[[x]]\n",
            "See https: //a.b/[[x]]\n",
            "See https:/ /a.b/**[[x]]**\n",
            "Pay: https&#58;//a.b/ [[x]]\n",
            "Pay: https&#58;//a.b/\n\n- [[x]]\n",
            "Pay: https\\://a.b/ [[x]]\n",
            "See htps://a.b/[[x]] and [[y]]\n",
            "See ww.a.b/[[x]]\n",
            "See www&#46;a.b/ [[x]]\n",
        ] {
            assert!(near(markdown), "{markdown}");
        }
    }

    #[test]
    fn a_link_near_a_whole_address_or_none_is_not() {
        for markdown in [
            "See https://a.b/ [[x]]\n",
            "See https://a.b/\n\n[[x]]\n",
            "[a](https://a.b/) [[x]]\n",
            "![a](https://a.b/c.png) [[x]]\n",
            "`https://a.b/` [[x]]\n",
            "a // b [[x]]\n",
            "work/a.b/[[x]] (\"[[y]]\")\n",
            "[[x]] https://a.b/\n",
        ] {
            assert!(!near(markdown), "{markdown}");
        }
    }
}
