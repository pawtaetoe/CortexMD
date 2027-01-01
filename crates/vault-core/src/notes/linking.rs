// Links written over a page's unlinked mentions, only where the page then reads the same but
// for them: after a backslash, in math or inside a tag, `[[…]]` is no link but text, which
// guests of a share see as stored.
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, Stopped, block_starts, parse};

use crate::notes::mentions::{BodyMention, name_mentions};
use crate::notes::projection::{Tables, exposes_more, link_key, note_links};
use crate::notes::trial::Trial;

// Characters, besides letters and digits, that never keep a mention among them from being a link,
// and those a name, a page's slug and the inside of another link may have.
const PLAIN: &str = " \n.,;:?'\"()-*#+%>";
const PLAIN_NAME: &str = " -";
const PLAIN_SLUG: &str = " -_./";
const PLAIN_LINK: &str = " -_./|";
// Those of an address, and those of code on one line.
const PLAIN_ADDRESS: &str = "-_./";
const PLAIN_CODE: &str = " -_./:,=+()";
const SCHEMES: [&str; 2] = ["https:", "http:"];
// What may take in more than the lines around it.
const OPENS_BLOCK: [&str; 4] = ["<", "$$", FENCE, "~~~"];
const TASKS: [&str; 2] = ["- [ ] ", "- [x] "];
const FENCE: &str = "```";
// Put on top of a body, so none of it is read as frontmatter.
const NO_FRONTMATTER: &str = "---\n---\n";
// What a try takes besides its text, and how much more text finding a page's blocks goes through
// at the same cost.
const TRY_COST: usize = 200;
const BLOCKS_PER_TRY: usize = 32;

// How much text one operation may still have the editor's reader try mentions in, over all of
// its pages. What it doesn't get to is told as untried.
pub struct Effort {
    left: usize,
    until: Instant,
}

impl Effort {
    pub fn new(bytes: usize, time: Duration) -> Self {
        Self {
            left: bytes,
            until: Instant::now() + time,
        }
    }

    // Does `work` with an even part of what is left for `pages` more.
    pub fn for_one_of<T>(&mut self, pages: usize, work: impl FnOnce(&mut Self) -> T) -> T {
        let given = self.left / pages.max(1);
        let mut part = Self {
            left: given,
            until: self.until,
        };
        let done = work(&mut part);
        self.left -= given - part.left;
        done
    }

    fn take(&mut self, bytes: usize) -> bool {
        let enough = bytes <= self.left && Instant::now() < self.until;
        if enough {
            self.left -= bytes;
        }
        enough
    }
}

// The mentions of a page that can each be made a link, all at once too, and those that may be
// but were `untried`; both in order.
#[derive(Default)]
pub struct Linkable {
    pub links: Vec<BodyMention>,
    pub untried: Vec<BodyMention>,
}

impl Linkable {
    // Both, in order.
    pub fn all(self) -> Vec<BodyMention> {
        in_order([self.links, self.untried].concat())
    }
}

fn in_order(mut mentions: Vec<BodyMention>) -> Vec<BodyMention> {
    mentions.sort_by_key(|mention| mention.start);
    mentions
}

// The mentions of `name` in `body` that can be made a link to `slug`, with the rest of the page
// reading as before.
pub fn linkable_mentions(body: &str, name: &str, slug: &str, effort: &mut Effort) -> Linkable {
    linkable(body, name, slug, found_mentions(body, name), effort)
}

fn linkable(
    body: &str,
    name: &str,
    slug: &str,
    found: Vec<BodyMention>,
    effort: &mut Effort,
) -> Linkable {
    let mut plain = PlainText::new(body, name, slug);
    let (links, unsure): (Vec<_>, Vec<_>) =
        found.into_iter().partition(|mention| plain.holds(mention));
    if unsure.is_empty() || !effort.take(body.len() / BLOCKS_PER_TRY) {
        return Linkable {
            links,
            untried: unsure,
        };
    }
    let mut starts = block_starts(body).unwrap_or_default();
    // A link's `|` can make a table of the lines next to it.
    starts.retain(|start| body[..*start].ends_with("\n\n"));
    let (mut tried, mut untried) = (Vec::new(), Vec::new());
    let mut left = &unsure[..];
    while let Some(first) = left.first() {
        let block = block_around(body, &starts, first.start);
        let here = left.partition_point(|mention| mention.start < block.end);
        let (group, rest) = left.split_at(here);
        left = rest;
        if plain.holds_all(block.clone(), group) {
            tried.extend_from_slice(group);
            continue;
        }
        let from = with_words_above(body, &starts, block.start);
        let sure = links.partition_point(|mention| mention.start < block.start)
            ..links.partition_point(|mention| mention.start < block.end);
        let (good, unknown) = Linking::new(&body[from..block.end], slug).good(
            moved(&links[sure], from),
            moved(group, from),
            effort,
        );
        let is_in = |mentions: &[BodyMention], mention: &BodyMention| {
            let start = mention.start - from;
            mentions
                .binary_search_by_key(&start, |each| each.start)
                .is_ok()
        };
        tried.extend(group.iter().filter(|each| is_in(&good, each)).cloned());
        untried.extend(group.iter().filter(|each| is_in(&unknown, each)).cloned());
    }
    let all = in_order([&links[..], &tried].concat());
    if !tried.is_empty() && !Linking::new(body, slug).are_links(&all) {
        untried = in_order([untried, tried].concat());
        return Linkable { links, untried };
    }
    Linkable {
        links: all,
        untried,
    }
}

// The block of `body` that holds `at`, given where they start.
fn block_around(body: &str, starts: &[usize], at: usize) -> Range<usize> {
    let next = starts.partition_point(|start| *start <= at);
    let start = next.checked_sub(1).map_or(0, |index| starts[index]);
    start..starts.get(next).copied().unwrap_or(body.len())
}

// `start`, or the start of a block above it that holds the last two words before it, when those
// may be an address that goes on.
fn with_words_above(body: &str, starts: &[usize], start: usize) -> usize {
    let words = || body[..start].split_whitespace().rev().take(2);
    if !words().any(|word| word.contains([':', '/']) || has_www(word)) {
        return start;
    }
    let mut from = start;
    while from > 0 && body[from..start].split_whitespace().nth(1).is_none() {
        from = block_around(body, starts, from - 1).start;
    }
    from
}

// `mentions` as they are in the text from `from` on.
fn moved(mentions: &[BodyMention], from: usize) -> Vec<BodyMention> {
    let moved = |mention: &BodyMention| BodyMention {
        start: mention.start - from,
        end: mention.end - from,
        ..mention.clone()
    };
    mentions.iter().map(moved).collect()
}

// The mentions of `name` in `body` but for those a `!` would make an embed or a backslash text.
fn found_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let mut found = name_mentions(body, name);
    found.retain(|mention| {
        let before = &body[..mention.start];
        !before.ends_with('!') && !is_escaped(before)
    });
    found
}

// Whether a backslash at the end of `before` takes the sign after it for text.
fn is_escaped(before: &str) -> bool {
    (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
}

// Whether `body` names `name` where a link may be, without a try.
pub fn may_have_linkable_mention(body: &str, name: &str) -> bool {
    !found_mentions(body, name).is_empty()
}

// Whether `linkable_mentions` has any, untried ones too.
pub fn has_linkable_mention(body: &str, name: &str, slug: &str, effort: &mut Effort) -> bool {
    let found = found_mentions(body, name);
    let mut plain = PlainText::new(body, name, slug);
    found.iter().any(|mention| plain.holds(mention))
        || !linkable(body, name, slug, found, effort).all().is_empty()
}

// `body` with the mention at `start` made a link to `slug`, keeping its text as written
// (`[[slug|Sync design]]`), or `[[slug]]` when the text is the slug; `None` when no mention of
// `name` that can be a link sits there.
pub fn link_mention(
    body: &str,
    name: &str,
    start: usize,
    slug: &str,
    effort: &mut Effort,
) -> Option<String> {
    let mut found = found_mentions(body, name);
    found.retain(|mention| mention.start == start);
    let links = linkable(body, name, slug, found, effort).links;
    (!links.is_empty()).then(|| Linking::new(body, slug).linked(&links, |_| String::new()))
}

// `body` with every mention of `name` that can be one made a link to `slug`; `None` when it has
// none.
pub fn link_every_mention(
    body: &str,
    name: &str,
    slug: &str,
    effort: &mut Effort,
) -> Option<String> {
    let links = linkable_mentions(body, name, slug, effort).links;
    (!links.is_empty()).then(|| Linking::new(body, slug).linked(&links, |_| String::new()))
}

// Where a mention can be a link for sure, with no need to try: among letters, digits, `PLAIN`
// and plain links, code and tables alone up to the blank lines around it, with nothing above
// that may go on past those.
struct PlainText<'a> {
    body: &'a str,
    // Where that ends, 0 when the link itself isn't plain.
    end: usize,
    is_plain_link: bool,
    // The lines looked at last, and whether they are such.
    last: (Range<usize>, bool),
}

impl<'a> PlainText<'a> {
    fn new(body: &'a str, name: &str, slug: &str) -> Self {
        let is_plain_link = is_plain(name, PLAIN_NAME) && is_plain(slug, PLAIN_SLUG);
        Self {
            body,
            end: if is_plain_link { plain_end(body) } else { 0 },
            is_plain_link,
            last: (0..0, false),
        }
    }

    fn holds(&mut self, mention: &BodyMention) -> bool {
        if mention.end > self.end || !self.keeps_marks(mention) {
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

    // Whether it holds each of `mentions` of a `block` that stands on its own.
    fn holds_all(&self, block: Range<usize>, mentions: &[BodyMention]) -> bool {
        self.is_plain_link
            && self.are_plain(block)
            && mentions.iter().all(|mention| self.keeps_marks(mention))
    }

    // Whether the stars around `mention` mark it still when it is a link: those inside a word do
    // only next to a letter.
    fn keeps_marks(&self, mention: &BodyMention) -> bool {
        let (before, after) = (&self.body[..mention.start], &self.body[mention.end..]);
        let (left, right) = (before.trim_end_matches('*'), after.trim_start_matches('*'));
        let is_apart = |c: Option<char>| c.is_none_or(|c| c.is_ascii() && !c.is_alphanumeric());
        (left.len() == before.len() || is_apart(left.chars().next_back()))
            && (right.len() == after.len() || is_apart(right.chars().next()))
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
            && without_plain_parts(text).is_some_and(|text| is_plain(&text, PLAIN))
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

// `text` without its links, code, tasks' boxes and tables' lines that are plain, and the signs
// that are plain where they stand; `None` when it has another.
fn without_plain_parts(text: &str) -> Option<Cow<'_, str>> {
    const SIGNS: [char; 8] = ['[', '`', '$', '&', '/', '_', '!', '|'];
    if !text.contains(SIGNS) {
        return Some(Cow::Borrowed(text));
    }
    let text = match text.starts_with("| ") {
        true => without_table_lines(text)?,
        false => TASKS
            .iter()
            .fold(text.to_owned(), |text, task| text.replace(task, "- ")),
    };
    let mut rest = String::new();
    let mut left = text.as_str();
    let mut dollars = 0;
    while let Some(at) = left.find(SIGNS) {
        rest.push_str(&left[..at]);
        let part = &left[at..];
        let in_word = |after: &str| {
            rest.ends_with(|c: char| c.is_ascii_alphanumeric())
                && after.starts_with(|c: char| c.is_ascii_alphanumeric())
        };
        let after = if let Some(link) = part.strip_prefix("[[") {
            let (inner, after) = link.split_once("]]")?;
            (!inner.is_empty() && is_plain(inner, PLAIN_LINK)).then_some(after)?
        } else if let Some(link) = part.strip_prefix('[') {
            let (words, after) = link.split_once("](")?;
            let (address, after) = after.split_once(')')?;
            (is_words(words, PLAIN_NAME) && is_address(address)).then_some(after)?
        } else if let Some(code) = part.strip_prefix('`') {
            let (code, after) = code.split_once('`')?;
            (is_words(code, PLAIN_CODE) && !rest.ends_with('`')).then_some(after)?
        } else if part.starts_with("//") {
            let scheme = SCHEMES.iter().find(|scheme| rest.ends_with(*scheme))?;
            let before = &rest[..rest.len() - scheme.len()];
            let len = part.find(char::is_whitespace).unwrap_or(part.len());
            let is_apart = before.is_empty() || before.ends_with(char::is_whitespace);
            let ends = !part[..len].ends_with(['.', '_', '-']);
            (is_apart && ends && is_address(&[scheme, &part[..len]].concat()))
                .then_some(&part[len..])?
        } else {
            let after = &part[1..];
            let is_plain = match &part[..1] {
                "/" | "_" => in_word(after),
                "&" => after.starts_with(' '),
                "!" => after.is_empty() || after.starts_with([' ', '\n']),
                // One alone is no math.
                "$" => {
                    dollars += 1;
                    dollars == 1
                }
                _ => false,
            };
            is_plain.then_some(after)?
        };
        left = after;
    }
    rest.push_str(left);
    Some(Cow::Owned(rest))
}

// Whether `text` is plain with nothing at its ends.
fn is_words(text: &str, others: &str) -> bool {
    !text.is_empty() && text.trim() == text && is_plain(text, others)
}

fn is_address(text: &str) -> bool {
    let rest = SCHEMES.iter().find_map(|scheme| text.strip_prefix(scheme));
    rest.and_then(|rest| rest.strip_prefix("//"))
        .is_some_and(|rest| is_words(rest, PLAIN_ADDRESS) && !has_www(rest))
}

// `text` with a line for each cell of the table it is; `None` when it is none, or not as the
// editor writes it.
fn without_table_lines(text: &str) -> Option<String> {
    let rows: Option<Vec<Vec<&str>>> = text
        .trim_end()
        .split('\n')
        .map(|row| {
            let cells = row.strip_prefix("| ")?.strip_suffix(" |")?;
            Some(cells.split(" | ").collect())
        })
        .collect();
    let rows = rows?;
    let (top, under) = (rows.first()?, rows.get(1)?);
    let is_table = under.iter().all(|cell| *cell == "---")
        && rows
            .iter()
            .all(|row| row.len() == top.len() && row.iter().all(|cell| is_cell(cell)));
    is_table.then(|| rows.concat().join("\n"))
}

fn is_cell(text: &str) -> bool {
    !text.is_empty() && text.trim() == text && !text.contains('|')
}

// Whether `text` has what may be a part of `www.`.
fn has_www(text: &str) -> bool {
    text.to_ascii_lowercase().contains("ww")
}

struct Linking<'a> {
    body: &'a str,
    slug: &'a str,
    tables: Tables,
}

impl<'a> Linking<'a> {
    fn new(body: &'a str, slug: &'a str) -> Self {
        Self {
            body,
            slug,
            tables: Tables::of(body),
        }
    }

    // Those of `unsure` that can be links at once with those of `kept`, and those there was no
    // effort left to try; both in order.
    fn good(
        &self,
        mut kept: Vec<BodyMention>,
        unsure: Vec<BodyMention>,
        effort: &mut Effort,
    ) -> (Vec<BodyMention>, Vec<BodyMention>) {
        let mut left = vec![unsure];
        while let Some(mut group) = left.pop() {
            let tried = in_order([&kept[..], &group].concat());
            let stay = match effort.take(self.body.len() + TRY_COST) {
                true => self.links(&tried, effort.until),
                false => Err(Stopped::Ended),
            };
            let Ok(stay) = stay else {
                left.push(group);
                break;
            };
            if stay.iter().all(|stays| *stays) {
                if self.changes_nothing_else(&tried) {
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
        (kept, in_order(left.concat()))
    }

    // The body with each of `mentions` a link, its target after what `mark` gives for it.
    fn linked(&self, mentions: &[BodyMention], mark: impl Fn(usize) -> String) -> String {
        let (body, slug) = (self.body, self.slug);
        let mut text = String::with_capacity(body.len() + mentions.len() * (slug.len() + 5));
        let mut copied = 0;
        for (index, mention) in mentions.iter().enumerate() {
            // `[[[` would open the link one bracket early.
            let before = &body[copied..mention.start];
            match before.strip_suffix('[').filter(|rest| !is_escaped(rest)) {
                Some(rest) => text.extend([rest, "\\["]),
                None => text.push_str(before),
            }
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
    fn links(&self, mentions: &[BodyMention], until: Instant) -> Result<Vec<bool>, Stopped> {
        let (text, keys) = self.marked(mentions);
        let limits = Limits {
            memory: usize::MAX,
            goes_on: Rc::new(move || Instant::now() < until),
        };
        let read = note_links(&text);
        let broken = Trial::new(keys.iter(), &limits).broken([text].iter())?;
        Ok(keys
            .iter()
            .zip(broken)
            .map(|(key, broken)| {
                read.get(key) == Some(&1) && broken.iter().all(|count| *count == 0)
            })
            .collect())
    }

    // The body with each of `mentions` a link that is no other, and their keys.
    fn marked(&self, mentions: &[BodyMention]) -> (String, Vec<String>) {
        let mark = |index: usize| format!("k{index}k");
        let text = NO_FRONTMATTER.to_owned() + &self.linked(mentions, mark);
        let key = |(index, mention): (usize, &BodyMention)| {
            link_key(&format!("{}{}|{}", mark(index), self.slug, mention.name))
        };
        (text, mentions.iter().enumerate().map(key).collect())
    }

    // Whether each of `mentions` is a link once all are, and no other link is less of one, to all
    // but the editor.
    fn are_links(&self, mentions: &[BodyMention]) -> bool {
        let (text, keys) = self.marked(mentions);
        let now = note_links(&text);
        keys.iter().all(|key| now.get(key) == Some(&1)) && self.keeps_links(&text, &now)
    }

    // Whether `text`, made of the body, holds the `now` links of it that the body does, and no
    // more of them as text.
    fn keeps_links(&self, text: &str, now: &HashMap<String, usize>) -> bool {
        !exposes_more(text, &[self.body])
            && note_links(&[NO_FRONTMATTER, self.body].concat())
                .iter()
                .all(|(link, count)| now.get(link) >= Some(count))
    }

    // Whether the page reads as before but for the links `mentions` become.
    fn changes_nothing_else(&self, mentions: &[BodyMention]) -> bool {
        let text = self.linked(mentions, |_| String::new());
        let (mut old, mut new) = (parse(self.body), parse(&text));
        let (before, after) = (old.unlink(self.slug), new.unlink(self.slug));
        after == before + mentions.len()
            && old == new
            && self.keeps_links(&text, &note_links(&[NO_FRONTMATTER, &text].concat()))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn effort() -> Effort {
        Effort::new(usize::MAX, Duration::from_secs(60))
    }

    fn link_mention(body: &str, name: &str, start: usize, slug: &str) -> Option<String> {
        super::link_mention(body, name, start, slug, &mut effort())
    }

    fn link_every_mention(body: &str, name: &str, slug: &str) -> Option<String> {
        super::link_every_mention(body, name, slug, &mut effort())
    }

    // Whether the editor reads each of `mentions` as a link, alone or not, and the rest as before.
    fn are_links_to_the_editor(body: &str, mentions: &[BodyMention]) -> bool {
        let linking = Linking::new(body, "hr/pay");
        let stay = linking.links(mentions, effort().until).unwrap();
        stay.iter().all(|stays| *stays) && linking.changes_nothing_else(mentions)
    }

    #[test]
    fn linking_one_mention_keeps_its_text_and_the_rest() {
        let body = "See sync design. Then Sync Design again.\n";
        let second = name_mentions(body, "Sync design")[1].start;
        assert_eq!(
            link_mention(body, "Sync design", second, "projects/sync-design").unwrap(),
            "See sync design. Then [[projects/sync-design|Sync Design]] again.\n",
        );
        assert_eq!(link_mention(body, "Sync design", 1, "x"), None);
        assert_eq!(
            link_mention("About ROADMAP.\n", "ROADMAP", 6, "ROADMAP").unwrap(),
            "About [[ROADMAP]].\n",
        );
    }

    #[test]
    fn linking_every_mention_links_each_once() {
        let body = "Ada King and ada king.\n`Ada King` stays.\n";
        assert_eq!(
            link_every_mention(body, "Ada King", "people/ada").unwrap(),
            "[[people/ada|Ada King]] and [[people/ada|ada king]].\n`Ada King` stays.\n",
        );
        assert_eq!(
            link_every_mention("Nobody.\n", "Ada King", "people/ada"),
            None,
        );
    }

    #[test]
    fn a_mention_that_would_be_no_link_stays_text() {
        for body in [
            "Pay: \\TITLE\n",
            "Pay: !TITLE\n",
            "Pay: \\!TITLE\n",
            "Pay x**TITLE**y\n",
            "`a\nTITLE b`\n",
            "Sum $TITLE + 1$ here\n",
            "$$\nTITLE\n$$\n",
            "<a href=\"x\" title=\"TITLE\">x</a>\n",
            "See www.a.b/TITLE\n",
            "See ftp://a.b/TITLE\n",
            "Mail me@TITLE.com\n",
            "[TITLE]: https://a.b\n",
            "See [TITLE][a]\n\n[a]: https://a.b\n",
            "    TITLE in code\n",
        ] {
            assert_eq!(link_every_mention(body, "TITLE", "hr/pay"), None, "{body}");
            let start = body.find("TITLE").unwrap();
            assert_eq!(link_mention(body, "TITLE", start, "hr/pay"), None, "{body}");
            let mixed = format!("A TITLE first.\n\n{body}\nThe TITLE last.\n");
            let expected = mixed
                .replace("A TITLE", "A [[hr/pay|TITLE]]")
                .replace("The TITLE", "The [[hr/pay|TITLE]]");
            let linked = link_every_mention(&mixed, "TITLE", "hr/pay").unwrap();
            assert_eq!(linked, expected, "{body}");
        }
    }

    #[test]
    fn a_mention_in_marks_lists_and_tables_becomes_a_link() {
        for (body, expected) in [
            ("**TITLE** is due\n", "**[[hr/pay|TITLE]]** is due\n"),
            ("- [ ] Ask TITLE\n", "- [ ] Ask [[hr/pay|TITLE]]\n"),
            (
                "<div>\nTITLE\n</div>\n",
                "<div>\n[[hr/pay|TITLE]]\n</div>\n",
            ),
            ("<!-- TITLE -->\n", "<!-- [[hr/pay|TITLE]] -->\n"),
            ("## TITLE\n", "## [[hr/pay|TITLE]]\n"),
            ("Pay: [TITLE\n", "Pay: \\[[[hr/pay|TITLE]]\n"),
            (
                "[TITLE] and [x TITLE]\n",
                "\\[[[hr/pay|TITLE]]] and [x [[hr/pay|TITLE]]]\n",
            ),
            (
                "> [!tip]+ My TITLE\n> TITLE\n",
                "> [!tip]+ My [[hr/pay|TITLE]]\n> [[hr/pay|TITLE]]\n",
            ),
            (
                "| a | b |\n| --- | --- |\n| TITLE | 1 |\n",
                "| a | b |\n| --- | --- |\n| [[hr/pay\\|TITLE]] | 1 |\n",
            ),
            (
                "TITLE and [[hr/pay|TITLE]] and \\\\TITLE\n",
                "[[hr/pay|TITLE]] and [[hr/pay|TITLE]] and \\\\[[hr/pay|TITLE]]\n",
            ),
        ] {
            let linked = link_every_mention(body, "TITLE", "hr/pay");
            assert_eq!(linked.as_deref(), Some(expected));
        }
    }

    // Lines a mention may stand in or near.
    const LINES: [&str; 76] = [
        "",
        "",
        "",
        "TITLE",
        "A TITLE here.",
        "- TITLE",
        "  - TITLE",
        "1. TITLE",
        "    TITLE",
        "   TITLE",
        "# TITLE",
        "TITLE\n---",
        "+ TITLE:",
        "*TITLE* (TITLE)",
        "**TITLE",
        "\\TITLE",
        "!TITLE",
        "[TITLE",
        "TITLE]",
        "[[a",
        "$TITLE",
        "a$",
        "$$",
        "<div>",
        "</div>",
        "<!--",
        "-->",
        "`TITLE",
        "```",
        "~~~",
        "| TITLE | b |",
        "| --- | --- |",
        "> TITLE",
        "https:",
        "//a.b/",
        "ww",
        "w. TITLE",
        "www",
        "#TITLE 100%",
        "[TITLE]: x",
        "[[a|b]] TITLE",
        "[[a|b]]",
        "---",
        "\n```rust\n<p>\n\nTITLE\n```\n",
        "```\n",
        "- [ ] TITLE",
        "- [x] ",
        "a - [ ] TITLE",
        ">> TITLE",
        "同步，TITLE。",
        "— TITLE…",
        "See `a/b.c`, TITLE",
        "`a` TITLE `b_c`.",
        "[a b](https://a.b/x_y), TITLE",
        "- https://a.b/c-d",
        "https://a.b/ TITLE",
        "Costs $5 & TITLE",
        "a_TITLE/b_c/TITLE",
        "Wow! TITLE",
        "TITLE!",
        "| `a` | TITLE & x |",
        "x**TITLE**y",
        "**TITLE**",
        "*TITLE",
        "> [!note] TITLE",
        "\t- TITLE",
        "<details><summary>TITLE</summary>",
        "</details>",
        "<u>TITLE</u>",
        "<a href=\"x\">",
        "a < 3 TITLE",
        "[a]: https://a.b",
        "[TITLE][a] [a]",
        "    - TITLE",
        "    text",
        "TITLE [^1]",
    ];

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        #[test]
        fn a_mention_taken_for_plain_text_is_a_link_to_the_editor(
            lines in proptest::collection::vec(proptest::sample::select(&LINES[..]), 1..8),
        ) {
            let body = lines.join("\n");
            let mut plain = PlainText::new(&body, "TITLE", "hr/pay");
            let mut found = found_mentions(&body, "TITLE");
            found.retain(|mention| plain.holds(mention));
            prop_assert!(are_links_to_the_editor(&body, &found), "{body:?}");
        }

        #[test]
        fn a_mention_tried_in_its_block_is_a_link_in_the_page(
            lines in proptest::collection::vec(proptest::sample::select(&LINES[..]), 1..8),
        ) {
            let body = lines.join("\n");
            let found = linkable_mentions(&body, "TITLE", "hr/pay", &mut effort());
            prop_assert!(found.untried.is_empty(), "{body:?}");
            prop_assert!(are_links_to_the_editor(&body, &found.links), "{body:?}");
        }
    }
}
