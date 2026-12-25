// Links written over a page's unlinked mentions, only where the page then reads the same but
// for them: after a backslash, in math or inside a tag, `[[…]]` is no link but text, which
// guests of a share see as stored.
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, Stopped, block_starts, parse, rewrite};

use crate::notes::mentions::{BodyMention, body_mentions};
use crate::notes::projection::{Tables, exposes_more, link_key, note_links};
use crate::notes::trial::Trial;

// Characters, besides letters and digits, that never keep a mention among them from being a link,
// and those a name, a page's slug and the inside of another link may have.
const PLAIN: &str = " \n.,;:?'\"()-#+%>";
const PLAIN_NAME: &str = " -";
const PLAIN_SLUG: &str = " -_./";
const PLAIN_LINK: &str = " -_./|";
// Those of an address, and those of code on one line.
const PLAIN_ADDRESS: &str = "-_./";
const PLAIN_CODE: &str = " -_./:,=+()";
const SCHEMES: [&str; 2] = ["https:", "http:"];
// A table's line under its top row, which may have no `|`.
const UNDER_TOP: [&str; 2] = [":-", "-:"];
// What may take in more than the lines around it.
const OPENS_BLOCK: [&str; 4] = ["<", "$$", FENCE, "~~~"];
const TASKS: [&str; 2] = ["- [ ] ", "- [x] "];
const FENCE: &str = "```";
// Put on top of a body, so none of it is read as frontmatter.
const NO_FRONTMATTER: &str = "---\n---\n";
// What a try takes besides its text.
const TRY_COST: usize = 200;
// Tries of a whole page before its blocks are tried one by one.
const WHOLE_TRIES: usize = 3;
const WHOLE_TIME: Duration = Duration::from_secs(2);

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

// What finding the blocks of a page takes: little next to a try, but some of those with one long
// line take time by the square of their length.
fn blocks_cost(bytes: usize) -> usize {
    bytes / 32 + bytes / 1024 * bytes / 1024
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
    if unsure.is_empty() || !effort.take(blocks_cost(body.len())) {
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
        tried.extend(group.iter().filter(|each| is_in(&good, each)).copied());
        untried.extend(group.iter().filter(|each| is_in(&unknown, each)).copied());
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
    };
    mentions.iter().map(moved).collect()
}

// The mentions of `name` in `body` but for those a `!` would make an embed, a backslash text, or
// a `[[` part of another link.
fn found_mentions(body: &str, name: &str) -> Vec<BodyMention> {
    let mut found = body_mentions(body, name);
    found.retain(|mention| {
        let before = &body[..mention.start];
        let is_in_link = before
            .strip_suffix("[[")
            .is_some_and(|rest| !is_escaped(rest));
        !before.ends_with('!') && !is_escaped(before) && !is_in_link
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

// A page's body once some of its mentions are links, `None` when none can be, and where in the
// body as it was the first is that there was no effort left to try.
pub struct Linked {
    pub body: Option<String>,
    pub untried: Option<usize>,
}

// Makes each mention of `name` in `body` that starts where `is_wanted` says and can be a link
// one to `slug`, keeping its text as written (`[[slug|Sync design]]`), or `[[slug]]` when the
// text is the slug.
pub fn link_mentions(
    body: &str,
    name: &str,
    slug: &str,
    is_wanted: impl Fn(usize) -> bool,
    effort: &mut Effort,
) -> Linked {
    let mut found = found_mentions(body, name);
    found.retain(|mention| is_wanted(mention.start));
    let linking = Linking::new(body, slug);
    let mut plain = PlainText::new(body, name, slug);
    let all_plain = !found.is_empty() && found.iter().all(|mention| plain.holds(mention));
    if all_plain && linking.outlast_a_save(&found, effort.until) {
        return Linked {
            body: Some(linking.linked(&found, |_| String::new())),
            untried: None,
        };
    }
    // Mostly the whole page can be tried at once; its blocks are where that takes too long.
    let mut whole = Effort {
        left: WHOLE_TRIES * (body.len() + TRY_COST),
        until: effort.until.min(Instant::now() + WHOLE_TIME),
    };
    let (mut links, unknown) = linking.good(Vec::new(), found, &mut whole);
    let mut untried = Vec::new();
    if !unknown.is_empty() {
        let left = in_order([links, unknown].concat());
        Linkable { links, untried } = linkable(body, name, slug, left, effort);
    }
    Linked {
        body: (!links.is_empty()).then(|| linking.linked(&links, |_| String::new())),
        untried: untried.first().map(|mention| mention.start),
    }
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
        let is_name = name.starts_with(char::is_alphanumeric)
            && name.ends_with(char::is_alphanumeric)
            && is_plain(name, PLAIN_NAME);
        let is_plain_link =
            is_name && is_plain(slug, PLAIN_SLUG) && !has_www(&[name, slug].join(" "));
        Self {
            body,
            end: if is_plain_link { plain_end(body) } else { 0 },
            is_plain_link,
            last: (0..0, false),
        }
    }

    fn holds(&mut self, mention: &BodyMention) -> bool {
        if mention.end > self.end || self.may_number(mention) {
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
            && !mentions.iter().any(|mention| self.may_number(mention))
    }

    // Whether `mention` may be the number of a list's item, as in `2024. Plans`: no letter is
    // near before it on its line.
    fn may_number(&self, mention: &BodyMention) -> bool {
        const NEAR: usize = 100;
        let mut before = self.body[..mention.start].chars().rev().take(NEAR);
        self.body[mention.end..].starts_with(['.', ')'])
            && before
                .find(|c| *c == '\n' || c.is_alphabetic())
                .is_none_or(|c| c == '\n')
    }

    fn are_plain(&self, lines: Range<usize>) -> bool {
        let above = self.body[..lines.start].split_whitespace().rev();
        let text = &self.body[lines];
        !may_join(above)
            && !text.starts_with(' ')
            && !text.contains("    ")
            && !has_www(text)
            && !UNDER_TOP.iter().any(|line| text.contains(line))
            && without_plain_parts(text).is_some_and(|text| is_plain(&text, PLAIN))
    }
}

// Whether an address that starts in the words `above`, last first, may go on below them, past
// those that may be signs alone, as a list's number is.
fn may_join<'a>(above: impl Iterator<Item = &'a str>) -> bool {
    const MOST_SIGNS: usize = 8;
    for (index, word) in above.enumerate() {
        if index == MOST_SIGNS || word.contains('/') || has_www(word) {
            return true;
        }
        if word.contains(char::is_alphanumeric) && !word.ends_with(['.', ')', ']']) {
            return false;
        }
    }
    false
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
    let unmarked = without_stars(text)?;
    if !unmarked.contains(SIGNS) {
        return Some(unmarked);
    }
    let text = &*unmarked;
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
            (is_words(code, PLAIN_CODE) && !after.starts_with('`')).then_some(after)?
        } else if let Some(host) = part.strip_prefix("//") {
            let scheme = SCHEMES.iter().find(|scheme| rest.ends_with(*scheme))?;
            let before = &rest[..rest.len() - scheme.len()];
            let len = part.find(char::is_whitespace).unwrap_or(part.len());
            let is_apart = before.is_empty() || before.ends_with(char::is_whitespace);
            let ends = !part[..len].ends_with(['.', '_', '-']);
            let has_host = host.starts_with(char::is_alphanumeric);
            (is_apart && has_host && ends && is_address(&[scheme, &part[..len]].concat()))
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
        if !part.starts_with("//") {
            // What comes after it doesn't go on from what is before.
            rest.push('.');
        }
        left = after;
    }
    rest.push_str(left);
    Some(Cow::Owned(rest))
}

// `text` with `- ` for each bullet and what stars mark without them; `None` when any mark
// nothing, or it isn't plain what.
fn without_stars(text: &str) -> Option<Cow<'_, str>> {
    const ENDS: [char; 8] = [' ', '\n', '.', ',', ';', ':', '?', ')'];
    if !text.contains('*') {
        return Some(Cow::Borrowed(text));
    }
    let mut unmarked = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut left = match line.strip_prefix("* ") {
            Some(item) => {
                unmarked.push_str("- ");
                item
            }
            None => line,
        };
        while let Some((before, marked)) = left.split_once('*') {
            let marks = if marked.starts_with('*') { "**" } else { "*" };
            let (words, after) = marked[marks.len() - 1..].split_once(marks)?;
            let is_apart = before.is_empty() || before.ends_with([' ', '(']);
            let ends = after.is_empty() || after.starts_with(ENDS);
            let is_plain = !words.is_empty() && words.trim() == words && !words.contains('*');
            (is_apart && ends && is_plain).then_some(())?;
            unmarked.extend([before, words]);
            left = after;
        }
        unmarked.push_str(left);
    }
    Some(Cow::Owned(unmarked))
}

// Whether `text` is plain with nothing at its ends.
fn is_words(text: &str, others: &str) -> bool {
    !text.is_empty() && text.trim() == text && is_plain(text, others)
}

fn is_address(text: &str) -> bool {
    let rest = SCHEMES.iter().find_map(|scheme| text.strip_prefix(scheme));
    rest.and_then(|rest| rest.strip_prefix("//"))
        .is_some_and(|rest| rest.is_ascii() && is_words(rest, PLAIN_ADDRESS) && !has_www(rest))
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
            if group.is_empty() {
                continue;
            }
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
            let name = mention.name(body);
            let link = match name == target {
                true => target,
                false => format!("{target}|{name}"),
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

    // Whether each of `mentions` is a link once all are, and in the page as the editor next saves
    // it: enough for those the shortcut is sure of, in far less time than `links` takes.
    fn outlast_a_save(&self, mentions: &[BodyMention], until: Instant) -> bool {
        let (text, keys) = self.marked(mentions);
        let limits = Limits {
            memory: usize::MAX,
            goes_on: Rc::new(move || Instant::now() < until),
        };
        let body = &text[NO_FRONTMATTER.len()..];
        rewrite(body, &limits, |document| [document]).is_ok_and(|saved| {
            let [written] = saved.written;
            [text, NO_FRONTMATTER.to_owned() + &written]
                .iter()
                .map(|text| note_links(text))
                .all(|links| keys.iter().all(|key| links.get(key) == Some(&1)))
        })
    }

    // The body with each of `mentions` a link that is no other, and their keys.
    fn marked(&self, mentions: &[BodyMention]) -> (String, Vec<String>) {
        let mark = |index: usize| format!("k{index}k");
        let text = NO_FRONTMATTER.to_owned() + &self.linked(mentions, mark);
        let key = |(index, mention): (usize, &BodyMention)| {
            link_key(&format!(
                "{}{}|{}",
                mark(index),
                self.slug,
                mention.name(self.body)
            ))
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
    use crate::notes::projection::{Projection, ShareScope};

    fn effort() -> Effort {
        Effort::new(usize::MAX, Duration::from_secs(60))
    }

    fn link_mention(body: &str, name: &str, start: usize, slug: &str) -> Option<String> {
        link_mentions(body, name, slug, |at| at == start, &mut effort()).body
    }

    fn link_every_mention(body: &str, name: &str, slug: &str) -> Option<String> {
        link_mentions(body, name, slug, |_| true, &mut effort()).body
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
            "Pay x**Title**y\n",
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

    // Whether guests see the target of a link in `text`, now or once the editor saves it.
    fn shows_target(text: &str) -> bool {
        let (scope, none) = (ShareScope::new("work/acme"), HashMap::new());
        let guest = Projection::new(&scope, b"key", &none);
        let saved = md_codec::serialize(&parse(text));
        [text, &saved]
            .iter()
            .any(|text| guest.project(text).contains("pay"))
    }

    #[test]
    fn a_mention_whose_link_would_make_or_end_a_table_or_marks_stays_text() {
        for body in [
            "Owner\n:-:\nTitle\n",
            "Owner\n-:\nTitle\n",
            "Title\n:-\nx\n",
            "Title\n-|-\nx\n",
            "**Title**x\n",
            "***Title**\n",
            "https://\n\n-\n\n| Title |\n| --- |\n",
            "https://\n1. \n\nTitle\n",
            "https:$//A Title.\n",
            "See https://é.b Title/x\n",
            "https:///\nTitle\n",
            "https:[[a|b]]//Title\n",
        ] {
            let found = linkable_mentions(body, "Title", "hr/pay", &mut effort());
            assert!(are_links_to_the_editor(body, &found.links), "{body}");
            for text in [
                link_every_mention(body, "Title", "hr/pay"),
                link_mention(body, "Title", body.find("Title").unwrap(), "hr/pay"),
            ] {
                assert!(!shows_target(text.as_deref().unwrap_or(body)), "{body}");
            }
        }
    }

    #[test]
    fn a_link_to_a_page_named_as_an_address_is_one_to_the_editor() {
        let body = "Ask Title now.\n\nThen Title(x)Title.\n";
        let text = link_every_mention(body, "Title", "www.pay.b/x").unwrap();
        assert!(!shows_target(&text), "{text}");
    }

    #[test]
    fn a_mention_after_open_brackets_or_that_numbers_a_list_stays_text() {
        assert_eq!(
            link_every_mention("[[Title(x)Title\n", "Title", "hr/pay"),
            None,
        );
        assert_eq!(link_every_mention("2024. x\n", "2024", "hr/pay"), None);
        assert_eq!(
            link_every_mention("In 2024. Then 2024.\n", "2024", "hr/pay").unwrap(),
            "In [[hr/pay|2024]]. Then [[hr/pay|2024]].\n",
        );
    }

    #[test]
    fn mentions_on_one_long_line_become_links() {
        let body = format!("{}Title ~ end\n", "so Title goes *on* & ".repeat(4_000));
        let linked = link_every_mention(&body, "Title", "hr/pay").unwrap();
        assert_eq!(linked, body.replace("Title", "[[hr/pay|Title]]"));
        let last = body.rfind("Title").unwrap();
        let one = link_mention(&body, "Title", last, "hr/pay").unwrap();
        assert!(one.ends_with("& [[hr/pay|Title]] ~ end\n"));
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
            ("Pay: [Title\n", "Pay: \\[[[hr/pay|Title]]\n"),
            (
                "[Title] and [x Title]\n",
                "\\[[[hr/pay|Title]]] and [x [[hr/pay|Title]]]\n",
            ),
            (
                "> [!tip]+ My Title\n> Title\n",
                "> [!tip]+ My [[hr/pay|Title]]\n> [[hr/pay|Title]]\n",
            ),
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

    // Lines a mention may stand in or near.
    const LINES: [&str; 76] = [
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
        "See `a/b.c`, Title",
        "`a` Title `b_c`.",
        "[a b](https://a.b/x_y), Title",
        "- https://a.b/c-d",
        "https://a.b/ Title",
        "Costs $5 & Title",
        "a_Title/b_c/Title",
        "Wow! Title",
        "Title!",
        "| `a` | Title & x |",
        "x**Title**y",
        "**Title**",
        "*Title",
        "> [!note] Title",
        "\t- Title",
        "<details><summary>Title</summary>",
        "</details>",
        "<u>Title</u>",
        "<a href=\"x\">",
        "a < 3 Title",
        "[a]: https://a.b",
        "[Title][a] [a]",
        "    - Title",
        "    text",
        "Title [^1]",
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
            prop_assert!(are_links_to_the_editor(&body, &found), "{body:?}");
        }

        #[test]
        fn a_mention_tried_in_its_block_is_a_link_in_the_page(
            lines in proptest::collection::vec(proptest::sample::select(&LINES[..]), 1..8),
        ) {
            let body = lines.join("\n");
            let found = linkable_mentions(&body, "Title", "hr/pay", &mut effort());
            prop_assert!(found.untried.is_empty(), "{body:?}");
            prop_assert!(are_links_to_the_editor(&body, &found.links), "{body:?}");
        }
    }
}
