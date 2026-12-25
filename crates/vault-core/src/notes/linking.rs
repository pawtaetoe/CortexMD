// Links written over a page's unlinked mentions, only where the page then reads the same but
// for them: after a backslash, in math or inside a tag, `[[…]]` is no link but text, which
// guests of a share see as stored.
use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, parse};

use crate::notes::mentions::{BodyMention, body_mentions};
use crate::notes::projection::{Tables, exposes_more, link_key, note_links};
use crate::notes::trial::Trial;

// Longest one page is tried, and most often: its other mentions stay text.
const MAX_TIME: Duration = Duration::from_secs(5);
const MAX_TRIES: usize = 32;
// Characters, besides letters and digits, that never keep a mention among them from being a link,
// and those a name, a page's slug and the inside of another link may have.
const PLAIN: &str = " \n.,;:?'\"()-*#+%>";
const PLAIN_NAME: &str = " -";
const PLAIN_SLUG: &str = " -_./";
const PLAIN_LINK: &str = " -_./|";
// What may take in more than the lines around it.
const OPENS_BLOCK: [&str; 4] = ["<", "$$", FENCE, "~~~"];
const TASKS: [&str; 2] = ["- [ ] ", "- [x] "];
const FENCE: &str = "```";
// Put on top of a body, so none of it is read as frontmatter.
const NO_FRONTMATTER: &str = "---\n---\n";

// The mentions of `name` in `body` that can each be made a link to `slug`, in order, with the
// rest of the page reading as before.
pub fn linkable_mentions(body: &str, name: &str, slug: &str) -> Vec<BodyMention> {
    let found = found_mentions(body, name);
    if found.is_empty() {
        return found;
    }
    let mut plain = PlainText::new(body, name, slug);
    let (mut kept, unsure): (Vec<_>, Vec<_>) =
        found.into_iter().partition(|mention| plain.holds(mention));
    if unsure.is_empty() {
        return kept;
    }
    let linking = Linking::new(body, slug);
    let mut left = vec![unsure];
    for _ in 0..MAX_TRIES {
        let Some(mut group) = left.pop() else { break };
        let mut tried = [&kept[..], &group].concat();
        tried.sort_by_key(|mention: &BodyMention| mention.start);
        let stay = linking.links(&tried);
        if stay.iter().all(|stays| *stays) {
            if linking.changes_nothing_else(&tried) {
                kept = tried;
                continue;
            }
        } else {
            let good: Vec<usize> = tried
                .iter()
                .zip(stay)
                .filter_map(|(mention, stays)| stays.then_some(mention.start))
                .collect();
            let before = group.len();
            group.retain(|mention| good.binary_search(&mention.start).is_ok());
            if group.is_empty() {
                continue;
            }
            if group.len() < before {
                left.push(group);
                continue;
            }
        }
        if group.len() > 1 {
            let rest = group.split_off(group.len() / 2);
            left.extend([rest, group]);
        }
    }
    kept
}

// The mentions of `name` in `body` but for those a `!` would make an embed.
fn found_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let mut found = body_mentions(body, name);
    found.retain(|mention| !body[..mention.start].ends_with('!'));
    found
}

// Whether `linkable_mentions` has any.
pub fn has_linkable_mention(body: &str, name: &str, slug: &str) -> bool {
    let mut plain = PlainText::new(body, name, slug);
    let found = found_mentions(body, name);
    found.iter().any(|mention| plain.holds(mention))
        || (!found.is_empty() && !linkable_mentions(body, name, slug).is_empty())
}

// `body` with the mention at `start` made a link to `slug`, keeping its text as written
// (`[[slug|Sync design]]`), or `[[slug]]` when the text is the slug; `None` when no mention of
// `name` that can be a link sits there.
pub fn link_mention(body: &str, name: &str, start: usize, slug: &str) -> Option<String> {
    let mention = linkable_mentions(body, name, slug)
        .into_iter()
        .find(|mention| mention.start == start)?;
    Some(Linking::new(body, slug).linked(&[mention], |_| String::new()))
}

// `body` with every mention of `name` that can be one made a link to `slug`; `None` when it has
// none.
pub fn link_every_mention(body: &str, name: &str, slug: &str) -> Option<String> {
    let mentions = linkable_mentions(body, name, slug);
    (!mentions.is_empty()).then(|| Linking::new(body, slug).linked(&mentions, |_| String::new()))
}

// Where a mention can be a link for sure, with no need to try: among letters, digits, `PLAIN`
// and plain links alone up to the blank lines around it, with nothing above that may go on past
// those.
struct PlainText<'a> {
    body: &'a str,
    // Where that ends, 0 when the link itself isn't plain.
    end: usize,
    // The lines looked at last, and whether they are such.
    last: (Range<usize>, bool),
}

impl<'a> PlainText<'a> {
    fn new(body: &'a str, name: &str, slug: &str) -> Self {
        let end = match is_plain(name, PLAIN_NAME) && is_plain(slug, PLAIN_SLUG) {
            true => plain_end(body),
            false => 0,
        };
        Self {
            body,
            end,
            last: (0..0, false),
        }
    }

    fn holds(&mut self, mention: &BodyMention) -> bool {
        if mention.end > self.end {
            return false;
        }
        if !self.last.0.contains(&mention.start) {
            let start = self.body[..mention.start].rfind("\n\n");
            let start = start.map_or(0, |at| at + 2);
            let end = self.body[mention.end..].find("\n\n");
            let end = end.map_or(self.body.len(), |at| mention.end + at);
            self.last = (start..end, end <= self.end && self.are_plain(start..end));
        }
        self.last.1
    }

    fn are_plain(&self, lines: Range<usize>) -> bool {
        // An address may start in the word above.
        let above = self.body[..lines.start].split_whitespace().next_back();
        let joins = |word: &str| word.contains('/') || has_www(word);
        let text = &self.body[lines];
        !above.is_some_and(joins)
            && !text.starts_with(' ')
            && !text.contains("    ")
            && !has_www(text)
            && without_plain_links(text).is_some_and(|text| is_plain(&text, PLAIN))
    }
}

fn is_plain(text: &str, others: &str) -> bool {
    text.chars().all(|c| match c.is_ascii() {
        true => c.is_ascii_alphanumeric() || others.contains(c),
        false => !c.is_whitespace() && !c.is_control(),
    })
}

// Where in `body` the first line is that may take in more than those around it. Code between
// fences of their own is passed over.
fn plain_end(body: &str) -> usize {
    let (mut at, mut above) = (0, "\n");
    let mut lines = body.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let start = at;
        at += line.len();
        if let ("\n", Some(language)) = (above, line.trim_end().strip_prefix(FENCE)) {
            let closes = |line: &str| {
                at += line.len();
                line.trim_end_matches('\n') == FENCE
            };
            if !is_plain(language, "") || !lines.by_ref().any(closes) {
                return start;
            }
        } else if OPENS_BLOCK.iter().any(|open| line.contains(open)) {
            return start;
        }
        above = line;
    }
    body.len()
}

// `text` without its `[[links]]` and the boxes of its tasks; `None` when a link holds anything
// special.
fn without_plain_links(text: &str) -> Option<Cow<'_, str>> {
    if !text.contains('[') {
        return Some(Cow::Borrowed(text));
    }
    let text = TASKS
        .iter()
        .fold(text.to_owned(), |text, task| text.replace(task, "- "));
    let mut parts = text.split("[[");
    let mut rest = parts.next()?.to_owned();
    for part in parts {
        let (inner, after) = part.split_once("]]")?;
        if inner.is_empty() || !is_plain(inner, PLAIN_LINK) {
            return None;
        }
        rest.push_str(after);
    }
    Some(Cow::Owned(rest))
}

// Whether `text` has what may be a part of `www.`.
fn has_www(text: &str) -> bool {
    text.to_ascii_lowercase().contains("ww")
}

struct Linking<'a> {
    body: &'a str,
    slug: &'a str,
    tables: Tables,
    until: Instant,
}

impl<'a> Linking<'a> {
    fn new(body: &'a str, slug: &'a str) -> Self {
        Self {
            body,
            slug,
            tables: Tables::of(body),
            until: Instant::now() + MAX_TIME,
        }
    }

    // The body with each of `mentions` a link, its target after what `mark` gives for it.
    fn linked(&self, mentions: &[BodyMention], mark: impl Fn(usize) -> String) -> String {
        let (body, slug) = (self.body, self.slug);
        let mut text = String::with_capacity(body.len() + mentions.len() * (slug.len() + 5));
        let mut copied = 0;
        for (index, mention) in mentions.iter().enumerate() {
            text.push_str(&body[copied..mention.start]);
            let target = mark(index) + slug;
            let link = match mention.name == target {
                true => target,
                false => format!("{target}|{}", mention.name),
            };
            let link = self.tables.fitted(&link, mention.start);
            text.extend(["[[", &link, "]]"]);
            copied = mention.end;
        }
        text.push_str(&body[copied..]);
        text
    }

    // Whether each of `mentions` is a link once all are, and stays one as the editor writes the
    // page.
    fn links(&self, mentions: &[BodyMention]) -> Vec<bool> {
        let mark = |index: usize| format!("k{index}k");
        let text = NO_FRONTMATTER.to_owned() + &self.linked(mentions, mark);
        let keys: Vec<String> = mentions
            .iter()
            .enumerate()
            .map(|(index, mention)| {
                link_key(&format!("{}{}|{}", mark(index), self.slug, mention.name))
            })
            .collect();
        let until = self.until;
        let limits = Limits {
            memory: usize::MAX,
            goes_on: Rc::new(move || Instant::now() < until),
        };
        let read = note_links(&text);
        let Ok(broken) = Trial::new(keys.iter(), &limits).broken([text].iter()) else {
            return vec![false; mentions.len()];
        };
        keys.iter()
            .zip(broken)
            .map(|(key, broken)| {
                read.get(key) == Some(&1) && broken.iter().all(|count| *count == 0)
            })
            .collect()
    }

    // Whether the page reads as before but for the links `mentions` become.
    fn changes_nothing_else(&self, mentions: &[BodyMention]) -> bool {
        let text = self.linked(mentions, |_| String::new());
        let (mut old, mut new) = (parse(self.body), parse(&text));
        let (before, after) = (old.unlink(self.slug), new.unlink(self.slug));
        if after != before + mentions.len() || old != new || exposes_more(&text, &[self.body]) {
            return false;
        }
        let now = note_links(&[NO_FRONTMATTER, &text].concat());
        note_links(&[NO_FRONTMATTER, self.body].concat())
            .iter()
            .all(|(link, count)| now.get(link) >= Some(count))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn linking_one_mention_keeps_its_text_and_the_rest() {
        let body = "See sync design. Then Sync Design again.\n";
        let second = body_mentions(body, "Sync design")[1].start;
        assert_eq!(
            link_mention(body, "Sync design", second, "projects/sync-design").unwrap(),
            "See sync design. Then [[projects/sync-design|Sync Design]] again.\n",
        );
        assert_eq!(link_mention(body, "Sync design", 1, "x"), None);
        assert_eq!(
            link_mention("About roadmap.\n", "Roadmap", 6, "roadmap").unwrap(),
            "About [[roadmap]].\n",
        );
    }

    #[test]
    fn linking_every_mention_links_each_once() {
        let body = "Ada and ada.\n`Ada` stays.\n";
        assert_eq!(
            link_every_mention(body, "Ada", "people/ada").unwrap(),
            "[[people/ada|Ada]] and [[people/ada|ada]].\n`Ada` stays.\n",
        );
        assert_eq!(link_every_mention("Nobody.\n", "Ada", "people/ada"), None);
    }

    #[test]
    fn a_mention_that_would_be_no_link_stays_text() {
        for body in [
            "Pay: \\Title\n",
            "Pay: !Title\n",
            "Pay: \\!Title\n",
            "Pay: [Title\n",
            "`a\nTitle b`\n",
            "Sum $Title + 1$ here\n",
            "$$\nTitle\n$$\n",
            "<a href=\"x\" title=\"Title\">x</a>\n",
            "See www.a.b/Title\n",
            "See ftp://a.b/Title\n",
            "Mail me@Title.com\n",
            "[Title]: https://a.b\n",
            "See [Title][a]\n\n[a]: https://a.b\n",
            "    Title in code\n",
        ] {
            assert_eq!(link_every_mention(body, "Title", "hr/pay"), None, "{body}");
            let start = body.find("Title").unwrap();
            assert_eq!(link_mention(body, "Title", start, "hr/pay"), None, "{body}");
            let mixed = format!("A Title first.\n\n{body}\nThe Title last.\n");
            let expected = mixed
                .replace("A Title", "A [[hr/pay|Title]]")
                .replace("The Title", "The [[hr/pay|Title]]");
            let linked = link_every_mention(&mixed, "Title", "hr/pay").unwrap();
            assert_eq!(linked, expected, "{body}");
        }
    }

    #[test]
    fn a_mention_in_marks_lists_and_tables_becomes_a_link() {
        for (body, expected) in [
            ("**Title** is due\n", "**[[hr/pay|Title]]** is due\n"),
            ("- [ ] Ask Title\n", "- [ ] Ask [[hr/pay|Title]]\n"),
            (
                "<div>\nTitle\n</div>\n",
                "<div>\n[[hr/pay|Title]]\n</div>\n",
            ),
            ("<!-- Title -->\n", "<!-- [[hr/pay|Title]] -->\n"),
            ("## Title\n", "## [[hr/pay|Title]]\n"),
            (
                "| a | b |\n| --- | --- |\n| Title | 1 |\n",
                "| a | b |\n| --- | --- |\n| [[hr/pay\\|Title]] | 1 |\n",
            ),
            (
                "Title and [[hr/pay|Title]] and \\\\Title\n",
                "[[hr/pay|Title]] and [[hr/pay|Title]] and \\\\[[hr/pay|Title]]\n",
            ),
        ] {
            let linked = link_every_mention(body, "Title", "hr/pay");
            assert_eq!(linked.as_deref(), Some(expected));
        }
    }

    #[test]
    fn many_mentions_that_can_be_no_link_are_told_apart_quickly() {
        let body = "\\Title and Title\n".repeat(2_000);
        let started = Instant::now();
        let found = linkable_mentions(&body, "Title", "hr/pay");
        assert_eq!(found.len(), 2_000);
        assert!(started.elapsed() < MAX_TIME);
    }

    // Lines a mention may stand in or near.
    const LINES: [&str; 51] = [
        "",
        "",
        "",
        "Title",
        "A Title here.",
        "- Title",
        "  - Title",
        "1. Title",
        "    Title",
        "   Title",
        "# Title",
        "Title\n---",
        "+ Title:",
        "*Title* (Title)",
        "**Title",
        "\\Title",
        "!Title",
        "[Title",
        "Title]",
        "[[a",
        "$Title",
        "a$",
        "$$",
        "<div>",
        "</div>",
        "<!--",
        "-->",
        "`Title",
        "```",
        "~~~",
        "| Title | b |",
        "| --- | --- |",
        "> Title",
        "https:",
        "//a.b/",
        "ww",
        "w. Title",
        "www",
        "#Title 100%",
        "[Title]: x",
        "[[a|b]] Title",
        "[[a|b]]",
        "---",
        "\n```rust\n<p>\n\nTitle\n```\n",
        "```\n",
        "- [ ] Title",
        "- [x] ",
        "a - [ ] Title",
        ">> Title",
        "同步，Title。",
        "— Title…",
    ];

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        #[test]
        fn a_mention_taken_for_plain_text_is_a_link_to_the_editor(
            lines in proptest::collection::vec(proptest::sample::select(&LINES[..]), 1..8),
        ) {
            let body = lines.join("\n");
            let mut plain = PlainText::new(&body, "Title", "hr/pay");
            let mut found = found_mentions(&body, "Title");
            found.retain(|mention| plain.holds(mention));
            let linking = Linking::new(&body, "hr/pay");
            prop_assert!(linking.links(&found).iter().all(|stays| *stays), "{body:?}");
            prop_assert!(linking.changes_nothing_else(&found), "{body:?}");
        }
    }
}
