// Web addresses with a hidden link in them. The editor reads one as a link and writes it so,
// with the hidden link's token in the text as text: `[a/\[\[?…\]\]](a/[[?…]])`. Put back as it
// was served, as nothing would tell the owner's link from that text.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::iter;

use crate::notes::projection::{MAX_NESTED, link_key, link_places};

const SCHEMES: [&str; 3] = ["https://", "http://", "www."];
// What the editor puts before the address of one that starts with `www.`.
const ADDED_SCHEME: &str = "http://";
const TOKEN: &str = "[[?";
const BRACKET_AS_TEXT: &str = "\\[";
const OPEN_AS_TEXT: &str = "\\[\\[";
const CLOSE_AS_TEXT: &str = "\\]\\]";
const TOKEN_AS_TEXT: &str = "\\[\\[?";
// What an address doesn't end with, but text or marks around it do.
const TAIL: [char; 12] = ['.', ',', ':', ';', '!', '?', ')', '*', '_', '~', '\'', '"'];

// `sent` with each address of `seen` the editor wrote as a link as it is there.
pub(crate) fn as_served<'t>(sent: &'t str, seen: &[&str]) -> Cow<'t, str> {
    if !sent.contains(TOKEN_AS_TEXT) {
        return Cow::Borrowed(sent);
    }
    let served: HashSet<&str> = seen.iter().flat_map(|text| addresses(text)).collect();
    let mut text = String::new();
    let mut done = 0;
    let mut open = None;
    let mut bytes = sent.bytes().enumerate();
    while let Some((at, byte)) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next();
            }
            b'[' => open = Some(at),
            b']' => {
                let Some(start) = open.take() else { continue };
                let Some(target) = sent[at..].strip_prefix("](") else {
                    continue;
                };
                let Some((label, len)) = written_out(&sent[start + 1..at], target, &served) else {
                    continue;
                };
                let end = at + 2 + len + 1;
                if stands_apart(&sent[..start], &sent[end..]) {
                    text.push_str(&sent[done..start]);
                    text.push_str(&label);
                    done = end;
                }
            }
            _ => {}
        }
    }
    if done == 0 {
        return Cow::Borrowed(sent);
    }
    text.push_str(&sent[done..]);
    Cow::Owned(text)
}

// The addresses of `text` that hold a token.
fn addresses(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>'))
        .filter(|run| run.contains(TOKEN))
        .filter_map(|run| {
            let start = SCHEMES.iter().filter_map(|scheme| run.find(scheme)).min()?;
            let run = &run[start..];
            Some([run, run.split('|').next().unwrap_or(run)])
        })
        .flatten()
        .flat_map(|run| {
            let ended = run.trim_end_matches(TAIL);
            // One may close a bracket of its own.
            let closed = run[ended.len()..]
                .find(')')
                .map(|at| &run[..=ended.len() + at]);
            iter::once(ended).chain(closed)
        })
}

// How often the note of `text` holds each link, by `link_key`, with an address right before it:
// a mark or letter that comes or goes between them makes the link part of the address. One in a
// written link `[label](address)` ends there, but one with an empty label is none to the editor.
pub(crate) fn joined_links(text: &str) -> HashMap<String, usize> {
    let mut joined = HashMap::new();
    let (mut from, mut in_address) = (0, false);
    for place in link_places(text) {
        let before = &text[from..place.start];
        let word = before
            .rsplit(|c: char| c.is_whitespace() || c == '<')
            .next()
            .unwrap_or(before);
        let written = word.rfind("](").and_then(|at| {
            let end = word[at..].find(')')?;
            let (label, _) = before.rsplit_once("](")?;
            let open = label.rfind('[')?;
            let is_label = !label.ends_with(['[', '\\']) && !label[..open].ends_with('\\');
            is_label.then_some(&word[at + end..])
        });
        in_address &= word.len() == before.len() && written.is_none();
        let word = written.unwrap_or(word);
        in_address |= SCHEMES.iter().any(|scheme| word.contains(scheme));
        from = place.start;
        if in_address {
            *joined.entry(link_key(&text[place])).or_default() += 1;
        }
    }
    joined
}

// How often `text` holds each link as text, by `link_key`, with its brackets escaped. Of many
// that end at the same brackets, the last few.
pub(crate) fn escaped_links(text: &str) -> HashMap<String, usize> {
    let mut found = HashMap::new();
    for line in text.lines() {
        let mut parts = line.split(CLOSE_AS_TEXT).peekable();
        while let Some(part) = parts.next()
            && parts.peek().is_some()
        {
            let brackets = part.rmatch_indices(BRACKET_AS_TEXT).take(MAX_NESTED);
            for inner in brackets.filter_map(|(at, _)| part[at..].strip_prefix(OPEN_AS_TEXT)) {
                *found.entry(link_key(&without_escapes(inner))).or_default() += 1;
            }
        }
    }
    found
}

// The words of a link written `[label](target)…` without its escapes, and how long the target
// is, when both are one of `served` but for the marks around the words.
fn written_out(label: &str, target: &str, served: &HashSet<&str>) -> Option<(String, usize)> {
    if !label.contains(TOKEN_AS_TEXT) {
        return None;
    }
    let label = without_escapes(label);
    let start = SCHEMES.iter().filter_map(|each| label.find(each)).min()?;
    let (before, words) = label.split_at(start);
    let added = match words.starts_with("www.") {
        true => ADDED_SCHEME,
        false => "",
    };
    let shared = target.strip_prefix(added)?.bytes().zip(words.bytes());
    let len = shared.take_while(|(a, b)| a == b).count();
    let address = served.get(words.get(..len)?)?;
    let marks_only = [before, &words[address.len()..]]
        .iter()
        .all(|part| is_marks(part));
    let len = added.len() + len;
    (marks_only && target[len..].starts_with(')')).then_some((label, len))
}

// Whether `text` holds nothing but the tags and signs of marks.
fn is_marks(text: &str) -> bool {
    let mut in_tag = false;
    text.chars().all(|c| {
        let of_tag = in_tag || c == '<';
        in_tag = of_tag && c != '>';
        of_tag || matches!(c, '*' | '_' | '~')
    })
}

fn without_escapes(text: &str) -> String {
    let text = text.replace("&amp;", "&");
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escapes = c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation);
        plain.push(if escapes {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    plain
}

// Whether an address between `before` and `after` neither reads on into them nor is an image.
fn stands_apart(before: &str, after: &str) -> bool {
    let starts = |c: char| !c.is_alphanumeric() && c != '!';
    let ends = |c: char| c.is_whitespace() || matches!(c, '<' | '|');
    before.chars().next_back().is_none_or(starts)
        && after
            .trim_start_matches(TAIL)
            .chars()
            .next()
            .is_none_or(ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: &str = "| https://a.b/[[?0123456789abcdef]] |\n\n\
        **www.c.d/x_y/[[?0123456789abcdef]]** (https://a.b/q?a=1&b=([[?0123456789abcdef]])).\n";

    #[test]
    fn an_address_the_editor_wrote_as_a_link_is_put_back() {
        for page in [
            "New https://a.b/[[?0123456789abcdef]] words.\n",
            "To (https://a.b/q?a=1&b=([[?0123456789abcdef]])) now\n",
            "**www.c.d/x_y/[[?0123456789abcdef]]** and https://a.b/[[?0123456789abcdef]].\n",
            "<mark data-c=\"c1\">https://a.b/[[?0123456789abcdef]]</mark>, so\n",
        ] {
            let sent = md_codec::serialize(&md_codec::parse(page));
            assert_ne!(sent, page);
            assert_eq!(as_served(&sent, &[SEEN]), page);
        }
    }

    #[test]
    fn any_other_link_stays_as_sent() {
        let token = "[[?0123456789abcdef]]";
        let words = "\\[\\[?0123456789abcdef\\]\\]";
        for sent in [
            // Not an address of the page.
            format!("[https://x.y/{words}](https://x.y/{token})\n"),
            format!("[https://a.b/{words}](https://x.y/{token})\n"),
            format!("[see https://a.b/{words}](https://a.b/{token})\n"),
            // It would read on into the word.
            format!("[https://a.b/{words}](https://a.b/{token})more\n"),
            format!("![https://a.b/{words}](https://a.b/{token})\n"),
        ] {
            assert_eq!(as_served(&sent, &[SEEN]), sent);
        }
    }
}
