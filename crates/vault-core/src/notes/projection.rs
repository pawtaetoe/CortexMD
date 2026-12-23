// Link projection for page shares (docs/06 §10, Link Projection): a share root's pages reach
// a guest at root-relative paths, and every link outside what the guest can see becomes an
// opaque `[[?<token>]]`, keyed per guest, so a hidden page and a missing one look the same.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::index::extract::embed;
use crate::index::links::{embeds_file, note_line_links};
use crate::notes::envelope::Envelope;
use crate::notes::review::{review_links, without_mark_tags};

const NOTE_EXT: &str = ".md";
const CONFLICT_MARK: &str = ".conflict-";
// Starts every token; never in a page name (docs/03 §2).
const TOKEN_MARK: char = '?';
// Hex digits of every token.
pub const TOKEN_LEN: usize = 16;
// Opens the frontmatter block.
const FENCE: &str = "---\n";
const ATTACHMENTS_DIR: &str = ".attachments/";
// Frontmatter keys whose value may name an attachment (docs/01 §2).
const ATTACHMENT_KEYS: [&str; 2] = ["cover", "icon"];
const MAX_EXT_CHARS: usize = 10;
const CODE_MARK: char = '`';

// Where a share root sits in its owner's vault: the folder above it and its file stem. The
// root's namespace is the page, its sub-page folder and their conflict copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareScope {
    // `work/clients/`, or empty at the top level.
    parent: String,
    stem: String,
}

impl ShareScope {
    // The scope of the share root at owner path `root` (a note).
    pub fn new(root: &str) -> Self {
        let slug = root.strip_suffix(NOTE_EXT).unwrap_or(root);
        let (parent, stem) = match slug.rsplit_once('/') {
            Some((parent, stem)) => (format!("{parent}/"), stem),
            None => (String::new(), slug),
        };
        Self {
            parent,
            stem: stem.to_owned(),
        }
    }

    // The root's file stem, which names it to guests.
    pub fn stem(&self) -> &str {
        &self.stem
    }

    // The root page's owner path.
    pub fn root(&self) -> String {
        format!("{}{}{NOTE_EXT}", self.parent, self.stem)
    }

    // The root page's guest path.
    pub fn guest_root(&self) -> String {
        format!("{}{NOTE_EXT}", self.stem)
    }

    // What every owner path in the namespace starts with, to scan the index by.
    pub fn owner_prefix(&self) -> String {
        format!("{}{}", self.parent, self.stem)
    }

    // The guest path of owner note `owner`, when it is in the namespace.
    pub fn to_guest(&self, owner: &str) -> Option<String> {
        let slug = owner.strip_suffix(NOTE_EXT)?;
        let relative = slug.strip_prefix(self.parent.as_str())?;
        self.covers(relative, false)
            .then(|| format!("{relative}{NOTE_EXT}"))
    }

    // The owner path of guest note `guest`, when it is in the namespace.
    pub fn to_owner(&self, guest: &str) -> Option<String> {
        let slug = guest.strip_suffix(NOTE_EXT)?;
        self.covers(slug, false)
            .then(|| format!("{}{slug}{NOTE_EXT}", self.parent))
    }

    // Whether root-relative `slug` is the root, below it, or a conflict copy of it; links
    // match ASCII case-insensitively (`fold`), as the index resolves them.
    fn covers(&self, slug: &str, fold: bool) -> bool {
        let Some(head) = slug.get(..self.stem.len()) else {
            return false;
        };
        let same = match fold {
            true => head.eq_ignore_ascii_case(&self.stem),
            false => head == self.stem,
        };
        let rest = &slug[self.stem.len()..];
        same && (rest.is_empty()
            || (rest.starts_with('/') && rest.len() > 1)
            || rest.starts_with(CONFLICT_MARK))
    }

    // An owner link slug as the guest's, keeping the root's stem and the rest as typed.
    fn guest_slug(&self, slug: &str) -> Option<String> {
        let head = slug.get(..self.parent.len())?;
        let relative = &slug[self.parent.len()..];
        (head.eq_ignore_ascii_case(&self.parent) && self.covers(relative, true))
            .then(|| format!("{}{}", self.stem, &relative[self.stem.len()..]))
    }

    // A guest link slug as the owner's.
    fn owner_slug(&self, slug: &str) -> Option<String> {
        self.covers(slug, true)
            .then(|| format!("{}{}{}", self.parent, self.stem, &slug[self.stem.len()..]))
    }
}

// How one guest's text is projected: the scope, the guest's key, and the attachments the
// guest can see, by owner file name (`<id>.<ext>`) to the name the guest knows them by.
pub struct Projection<'a> {
    pub scope: &'a ShareScope,
    pub key: &'a [u8],
    pub attachments: &'a HashMap<String, String>,
}

impl Projection<'_> {
    // The owner's path for guest path `guest`, when the guest can see what is there: a note
    // in the namespace, or a visible attachment.
    pub fn owner_path(&self, guest: &str) -> Option<String> {
        match guest.strip_prefix(ATTACHMENTS_DIR) {
            Some(name) => self
                .attachments
                .iter()
                .find(|(_, seen)| seen.as_str() == name)
                .map(|(owner, _)| format!("{ATTACHMENTS_DIR}{owner}")),
            None => self.scope.to_owner(guest),
        }
    }

    // The guest's path for owner path `owner`, when they can see it.
    pub fn guest_path(&self, owner: &str) -> Option<String> {
        match owner.strip_prefix(ATTACHMENTS_DIR) {
            Some(name) => self
                .attachments
                .get(name)
                .map(|guest| format!("{ATTACHMENTS_DIR}{guest}")),
            None => self.scope.to_guest(owner),
        }
    }

    // `text` as the guest sees it.
    pub fn project(&self, text: &str) -> String {
        let targets = spans(text).into_iter().filter_map(|link| {
            let projected = self.project_inner(&text[link.inner.clone()], link.embed)?;
            Some((link.inner, projected))
        });
        splice(text, targets).0
    }

    // A guest's `pushed` text as the owner's: tokens and guest paths mapped back through
    // `known` (the owner's current text, then the base), the k-th use of a token to the k-th
    // link it stands for; an embed of an attachment the guest can't see becomes a token.
    // Nothing goes back that would then show or open what is hidden (`put_back`).
    pub fn unproject(&self, pushed: &str, known: &[&str]) -> String {
        // The owner's links by how the guest sees them, those the guest's text has in code
        // apart: without an alias's backtick, the others on its line can pair around a link.
        let mut originals: HashMap<(bool, bool, String), Vec<&str>> = HashMap::new();
        for text in known {
            let links = every_span(text);
            let targets = links.iter().map(|link| {
                let raw = &text[link.inner.clone()];
                let seen = match link.in_code {
                    true => None,
                    false => self.project_inner(raw, link.embed),
                };
                (link.inner.clone(), seen.unwrap_or_else(|| raw.to_owned()))
            });
            let (seen, places) = splice(text, targets);
            let shown = spans(&seen);
            for (link, place) in links.iter().zip(places) {
                let in_code = !is_shown(&shown, &place);
                if link.in_code && in_code {
                    continue;
                }
                originals
                    .entry((in_code, link.embed, seen[place].to_owned()))
                    .or_default()
                    .push(&text[link.inner.clone()]);
            }
        }
        let by_guest_name: HashMap<&str, &str> = self
            .attachments
            .iter()
            .map(|(owner, guest)| (guest.as_str(), owner.as_str()))
            .collect();
        let mut used: HashMap<(bool, bool, String), usize> = HashMap::new();
        let targets = every_span(pushed).into_iter().filter_map(|link| {
            let inner = &pushed[link.inner.clone()];
            let mut key = (link.in_code, link.embed, inner.to_owned());
            // An edit of its line can bring a link out of code.
            if !link.in_code && !originals.contains_key(&key) {
                key.0 = true;
            }
            if let Some(raws) = originals.get(&key) {
                let count = used.entry(key).or_default();
                let raw = raws[(*count).min(raws.len() - 1)];
                *count += 1;
                return (raw != inner).then(|| (link, raw.to_owned()));
            }
            let mapped = match (link.in_code, link.embed) {
                (true, _) => None,
                (false, true) => self.owner_embed(inner, &by_guest_name),
                (false, false) => self.owner_link(inner),
            };
            Some((link, mapped?))
        });
        let current = known.first().copied().unwrap_or_default();
        self.put_back(pushed, targets.collect(), current)
    }

    // `pushed` with the owner's text put back in each target. The result must show the guest
    // each one projected, and open no hidden file that `current` doesn't:
    // - A backtick in the owner's text can put a link in code, which is shown as stored. On
    //   such a line the names and aliases that bring one lose it, once what the guest had in
    //   code is left there.
    // - What still wouldn't stay hidden is left as the guest sent it.
    fn put_back(&self, pushed: &str, targets: Vec<(Wikilink, String)>, current: &str) -> String {
        if targets.is_empty() {
            return pushed.to_owned();
        }
        let opened: HashSet<&str> = self
            .hidden_files_opened(current, &spans(current), false)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        let mut lines = Vec::with_capacity(targets.len());
        let (mut line, mut counted) = (0, 0);
        for (link, _) in &targets {
            line += pushed[counted..link.inner.start].matches('\n').count();
            counted = link.inner.start;
            lines.push(line);
        }
        let mut forms = vec![Form::Whole; targets.len()];
        // Lines where a link the guest had in code would have stayed there.
        let mut coded: HashSet<usize> = HashSet::new();
        // Each pass only takes forms down, so a few settle it.
        loop {
            let (indices, chosen): (Vec<usize>, Vec<_>) = targets
                .iter()
                .zip(&forms)
                .enumerate()
                .filter_map(|(index, ((link, raw), form))| {
                    let raw = form.of(raw, &pushed[link.inner.clone()], link.embed)?;
                    Some((index, (link.inner.clone(), raw.into_owned())))
                })
                .unzip();
            let (text, places) = splice(pushed, chosen.into_iter());
            let shown = spans(&text);
            let hidden: Vec<usize> = indices
                .iter()
                .zip(&places)
                .filter(|(_, place)| !is_shown(&shown, place))
                .map(|(index, _)| *index)
                .collect();
            let mut exposed: HashSet<usize> = hidden.iter().map(|index| lines[*index]).collect();
            let opens: HashSet<usize> = self
                .hidden_files_opened(&text, &shown, true)
                .into_iter()
                .filter(|(_, name)| !opened.contains(name))
                .map(|(start, _)| start)
                .collect();
            let mut settled = exposed.is_empty();
            for (index, place) in indices.iter().zip(&places) {
                if opens.contains(&place.start) {
                    forms[*index] = Form::Left;
                    settled = false;
                }
            }
            if settled {
                return text;
            }
            // First those the guest had in code, then every such one of a line that needs more.
            let mut recoded = HashSet::new();
            for index in hidden {
                if targets[index].0.in_code {
                    forms[index] = Form::Left;
                    recoded.insert(lines[index]);
                }
            }
            for (form, ((link, _), line)) in forms.iter_mut().zip(targets.iter().zip(&lines)) {
                if link.in_code && coded.contains(line) && recoded.contains(line) {
                    *form = Form::Left;
                }
            }
            exposed.retain(|line| !recoded.contains(line));
            coded.extend(recoded);
            for (form, line) in forms.iter_mut().zip(&lines) {
                if exposed.contains(line) {
                    *form = form.next();
                }
            }
        }
    }

    // The files the guest can't see that `links`, the `spans` of `text`, would open to them:
    // where each is named, and its name. An embed opens its file alone on a line, as the index
    // reads it, or once the line's comment marks are gone; `unsure` answers for marks forged
    // to leave another one behind.
    fn hidden_files_opened<'t>(
        &self,
        text: &'t str,
        links: &[Wikilink],
        unsure: bool,
    ) -> Vec<(usize, &'t str)> {
        let mut found = Vec::new();
        // The last line looked at: where it ends, and the file it opens, `Err` when unsure.
        let mut line = (0, Ok(None));
        for link in links.iter().filter(|link| link.embed) {
            let raw = &text[link.inner.clone()];
            let name = split_target(raw, true).0.trim();
            let hidden = !is_token(name) && !self.attachments.contains_key(name);
            if !hidden || !(link.value || embeds_file(raw)) {
                continue;
            }
            if !link.value && link.inner.start >= line.0 {
                let start = text[..link.inner.start].rfind('\n').map_or(0, |at| at + 1);
                let end = text[link.inner.end..]
                    .find('\n')
                    .map_or(text.len(), |at| link.inner.end + at);
                let opened = without_mark_tags(&text[start..end])
                    .map(|line| embed(&line).map(|file| file.path))
                    .ok_or(());
                line = (end, opened);
            }
            let opens = link.value
                || match &line.1 {
                    Ok(path) => path
                        .as_deref()
                        .and_then(|path| path.strip_prefix(ATTACHMENTS_DIR))
                        .is_some_and(|file| file == name),
                    Err(()) => unsure,
                };
            if opens {
                found.push((link.inner.start, name));
            }
        }
        found
    }

    // Puts back the links whose tokens `unproject` found in no `known` text, as after a cut, a
    // save and a paste: from the `earlier` texts this guest was served, the first that has the
    // link. A token of a file stays, as embedding the file would let the guest open it.
    pub fn restore_links(
        &self,
        text: String,
        known: &[&str],
        earlier: impl IntoIterator<Item = String>,
    ) -> String {
        let tokens = |text: &str| -> HashSet<(bool, String)> {
            spans(text)
                .into_iter()
                .filter(|link| is_token(&text[link.inner.clone()]))
                .map(|link| (link.embed, text[link.inner].to_owned()))
                .collect()
        };
        let mut lost = tokens(&text);
        for known in known {
            for token in tokens(known) {
                lost.remove(&token);
            }
        }
        let mut found: HashMap<(bool, String), Vec<String>> = HashMap::new();
        let mut earlier = earlier.into_iter();
        while !lost.is_empty()
            && let Some(served) = earlier.next()
        {
            for link in spans(&served) {
                let raw = &served[link.inner];
                let name = split_target(raw, link.embed).0.trim();
                let file = link.embed && (embeds_file(raw) || is_attachment_name(name));
                // A backtick could put the link after it in code, which is shown as stored.
                if file || raw.contains(CODE_MARK) {
                    continue;
                }
                let key = self
                    .project_inner(raw, link.embed)
                    .map(|token| (link.embed, token));
                if let Some(key) = key.filter(|key| lost.contains(key)) {
                    found.entry(key).or_default().push(raw.to_owned());
                }
            }
            lost.retain(|token| !found.contains_key(token));
        }
        if found.is_empty() {
            return text;
        }
        let mut used: HashMap<(bool, String), usize> = HashMap::new();
        let targets = spans(&text).into_iter().filter_map(|link| {
            let key = (link.embed, text[link.inner.clone()].to_owned());
            let raws = found.get(&key)?;
            let count = used.entry(key).or_default();
            let raw = raws[(*count).min(raws.len() - 1)].clone();
            *count += 1;
            Some((link, raw))
        });
        self.put_back(&text, targets.collect(), "")
    }

    // A link's or embed's inner text as the guest sees it; `None` when unchanged.
    fn project_inner(&self, inner: &str, embed: bool) -> Option<String> {
        let (target, rest) = split_target(inner, embed);
        let name = target.trim();
        if name.is_empty() || is_token(name) {
            return None;
        }
        if embed {
            return match self.attachments.get(name) {
                Some(guest) if guest == name => None,
                Some(guest) => Some(format!("{guest}{rest}")),
                None => Some(self.token(name, true)),
            };
        }
        match self.scope.guest_slug(name) {
            Some(guest) if guest == target => None,
            Some(guest) => Some(format!("{guest}{rest}")),
            None => Some(self.token(name, false)),
        }
    }

    // A guest's new embed: an attachment the guest can see, by its owner name, or a token.
    fn owner_embed(&self, inner: &str, by_guest_name: &HashMap<&str, &str>) -> Option<String> {
        let (target, rest) = split_target(inner, true);
        let name = target.trim();
        if name.is_empty() || is_token(name) {
            return None;
        }
        match by_guest_name.get(name) {
            Some(owner) if *owner == name => None,
            Some(owner) => Some(format!("{owner}{rest}")),
            None => Some(self.token(name, true)),
        }
    }

    // A guest's new link: a path in the namespace becomes the owner's; any other is kept.
    fn owner_link(&self, inner: &str) -> Option<String> {
        let (target, rest) = split_target(inner, false);
        let owner = self.scope.owner_slug(target.trim())?;
        Some(format!("{owner}{rest}"))
    }

    // `?` and TOKEN_LEN hex digits of the guest's key over the lowercased target.
    fn token(&self, target: &str, embed: bool) -> String {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(self.key)
            .expect("HMAC takes a key of any length");
        mac.update(if embed { b"embed:" } else { b"link:" });
        mac.update(target.to_ascii_lowercase().as_bytes());
        let digest = mac.finalize().into_bytes();
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{TOKEN_MARK}{}", &hex[..TOKEN_LEN])
    }
}

// Whether `name` is a token as projection writes them.
fn is_token(name: &str) -> bool {
    name.strip_prefix(TOKEN_MARK)
        .is_some_and(|hex| hex.len() == TOKEN_LEN && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

// A link's target and what follows it: `#heading|alias` for a link, `|name` for an embed.
fn split_target(inner: &str, embed: bool) -> (&str, &str) {
    let end = match embed {
        true => inner.find('|'),
        false => inner.find(['|', '#']),
    };
    inner.split_at(end.unwrap_or(inner.len()))
}

struct Wikilink {
    inner: Range<usize>,
    embed: bool,
    // Whether it is a frontmatter value rather than in brackets.
    value: bool,
    // Whether it is in inline code, where it links nothing and is shown as stored.
    in_code: bool,
}

// How much of the owner's text goes back into a guest's.
#[derive(Clone, Copy)]
enum Form {
    Whole,
    // Without the backticks it would bring.
    Plain,
    // None of it: what the guest sent stays.
    Left,
}

impl Form {
    fn next(self) -> Self {
        match self {
            Self::Whole => Self::Plain,
            Self::Plain | Self::Left => Self::Left,
        }
    }

    // The owner's `raw` in this form, in place of the guest's `inner`.
    fn of<'t>(self, raw: &'t str, inner: &str, embed: bool) -> Option<Cow<'t, str>> {
        let ticks = |text: &str| text.matches(CODE_MARK).count();
        match self {
            Self::Whole => Some(Cow::Borrowed(raw)),
            Self::Plain if ticks(raw) == ticks(inner) => Some(Cow::Borrowed(raw)),
            Self::Plain => {
                let (target, rest) = split_target(raw, embed);
                let plain = format!("{target}{}", rest.replace(CODE_MARK, ""));
                (!target.contains(CODE_MARK)).then_some(Cow::Owned(plain))
            }
            Self::Left => None,
        }
    }
}

// Every place projection rewrites, in order: wikilinks and embeds, and frontmatter values
// naming an attachment, which are projected as embeds.
fn spans(text: &str) -> Vec<Wikilink> {
    let mut spans = every_span(text);
    spans.retain(|span| !span.in_code);
    spans
}

// As `spans`, with links in inline code. The review block is read on its own, so a code
// fence left open in the body can't hide its links.
fn every_span(text: &str) -> Vec<Wikilink> {
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let block = text.len() - review.len();
    let note = note_line_links(envelope.frontmatter.unwrap_or_default(), envelope.body);
    let in_review = review_links(review).into_iter().map(|link| link.at(block));
    let mut spans: Vec<Wikilink> = note
        .into_iter()
        .chain(in_review)
        .map(|link| Wikilink {
            inner: link.inner,
            embed: link.embedded,
            value: false,
            in_code: link.in_code,
        })
        .collect();
    spans.extend(attachment_values(text).into_iter().map(|inner| Wikilink {
        inner,
        embed: true,
        value: true,
        in_code: false,
    }));
    spans.sort_by_key(|span| span.inner.start);
    spans
}

// Whether `place` is one of `shown`, the `spans` of its text.
fn is_shown(shown: &[Wikilink], place: &Range<usize>) -> bool {
    shown
        .binary_search_by_key(&place.start, |link| link.inner.start)
        .is_ok_and(|at| shown[at].inner == *place)
}

// The attachment names the frontmatter's `cover` and `icon` give, tokens left out.
pub(crate) fn frontmatter_attachments(text: &str) -> Vec<&str> {
    attachment_values(text)
        .into_iter()
        .map(|range| &text[range])
        .filter(|name| !is_token(name))
        .collect()
}

// Ranges of the leading frontmatter's `cover` and `icon` values, quotes left out, where they
// name an attachment file or are a token.
fn attachment_values(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let Some(rest) = text.strip_prefix(FENCE) else {
        return ranges;
    };
    let mut offset = text.len() - rest.len();
    for line in rest.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        if content == FENCE.trim_end() {
            break;
        }
        if let Some((key, value)) = content.split_once(':')
            && ATTACHMENT_KEYS.contains(&key)
        {
            let lead = value.len() - value.trim_start().len();
            let trimmed = value.trim();
            let unquoted = ['"', '\'']
                .iter()
                .find_map(|quote| trimmed.strip_prefix(*quote)?.strip_suffix(*quote));
            let (name, quote) = unquoted.map_or((trimmed, 0), |name| (name, 1));
            if is_attachment_name(name) || is_token(name) {
                let start = offset + key.len() + 1 + lead + quote;
                ranges.push(start..start + name.len());
            }
        }
        offset += line.len();
    }
    ranges
}

// `<name>.<ext>` with no space, slash or link syntax: an attachment, as `cover` names one.
fn is_attachment_name(value: &str) -> bool {
    let Some((name, ext)) = value.rsplit_once('.') else {
        return false;
    };
    let plain = !value.contains(|c: char| c.is_whitespace() || "/\\[]|#".contains(c));
    plain
        && !name.is_empty()
        && (1..=MAX_EXT_CHARS).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

// `text` with each range, in order, replaced, and where each replacement is.
fn splice(
    text: &str,
    targets: impl Iterator<Item = (Range<usize>, String)>,
) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut places = Vec::new();
    let mut copied = 0;
    for (range, replacement) in targets {
        out.push_str(&text[copied..range.start]);
        places.push(out.len()..out.len() + replacement.len());
        out.push_str(&replacement);
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    (out, places)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"guest key";

    fn projection<'a>(
        scope: &'a ShareScope,
        attachments: &'a HashMap<String, String>,
    ) -> Projection<'a> {
        Projection {
            scope,
            key: KEY,
            attachments,
        }
    }

    #[test]
    fn paths_map_only_inside_the_namespace() {
        let scope = ShareScope::new("work/clients/acme.md");
        assert_eq!(scope.to_guest("work/clients/acme.md").unwrap(), "acme.md");
        assert_eq!(
            scope.to_guest("work/clients/acme/a/b.md").unwrap(),
            "acme/a/b.md"
        );
        assert_eq!(
            scope.to_guest("work/clients/acme.conflict-d1.md").unwrap(),
            "acme.conflict-d1.md",
        );
        for outside in [
            "work/clients/acme2.md",
            "work/clients/acme-x.md",
            "work/clients.md",
            "acme.md",
            "work/clients/Acme.md",
            "work/clients/acme/pic.png",
        ] {
            assert_eq!(scope.to_guest(outside), None, "{outside}");
        }
        assert_eq!(
            scope.to_owner("acme/x.md").unwrap(),
            "work/clients/acme/x.md"
        );
        assert_eq!(scope.to_owner("other.md"), None);
        assert_eq!(scope.to_owner("acme/"), None);
        let top = ShareScope::new("acme.md");
        assert_eq!(top.to_guest("acme/x.md").unwrap(), "acme/x.md");
        assert_eq!(top.to_owner("acme.md").unwrap(), "acme.md");
    }

    #[test]
    fn links_outside_become_tokens_that_hide_whether_a_page_exists() {
        let scope = ShareScope::new("work/clients/acme.md");
        let none = HashMap::new();
        let text = "[[work/clients/acme/notes#Plan|the plan]] and [[Work/Salary Review#Q3|pay]] \
                    and [[Salary Review]] and [[gh:o/r#1]] and `[[code]]`\n";
        let projected = projection(&scope, &none).project(text);
        assert!(projected.starts_with("[[acme/notes#Plan|the plan]] and [[?"));
        assert!(!projected.contains("Salary") && !projected.contains("pay"));
        assert!(!projected.contains("gh:") && projected.contains("`[[code]]`"));
        // Same target, same token, whatever its heading or alias or case.
        let hidden = projection(&scope, &none).project("[[work/salary review]]");
        assert!(projected.contains(&hidden));
        // A missing page projects as a hidden one: only the typed text matters.
        let a = projection(&scope, &none).project("[[no such page]]");
        assert_eq!(a.len(), "[[?]]".len() + TOKEN_LEN);
        // Another guest's key gives another token.
        let other = Projection {
            key: b"other",
            ..projection(&scope, &none)
        };
        assert_ne!(other.project("[[no such page]]"), a);
    }

    #[test]
    fn embeds_show_only_visible_attachments() {
        let scope = ShareScope::new("acme.md");
        let visible = HashMap::from([
            ("aaa.png".to_owned(), "aaa.png".to_owned()),
            ("fresh01.png".to_owned(), "mine.png".to_owned()),
        ]);
        let text = "![[aaa.png|Logo]]\n![[bbb.pdf|Salary.pdf]]\n![[fresh01.png]]\n";
        let projected = projection(&scope, &visible).project(text);
        let lines: Vec<&str> = projected.lines().collect();
        assert_eq!(lines[0], "![[aaa.png|Logo]]");
        assert!(lines[1].starts_with("![[?") && !lines[1].contains("Salary"));
        assert_eq!(lines[2], "![[mine.png]]");
    }

    #[test]
    fn covers_and_icons_naming_attachments_project_as_embeds() {
        let scope = ShareScope::new("acme.md");
        let visible = HashMap::from([
            ("aaa.png".to_owned(), "aaa.png".to_owned()),
            ("fresh01.png".to_owned(), "mine.png".to_owned()),
        ]);
        let p = projection(&scope, &visible);
        let text =
            |cover: &str, icon: &str| format!("---\ncover: {cover}\nicon: {icon}\n---\n# A\n");
        assert_eq!(
            p.project(&text("aaa.png", "\"fresh01.png\"")),
            text("aaa.png", "\"mine.png\"")
        );
        assert_eq!(
            p.project(&text("aaa.png", "\"🧠\"")),
            text("aaa.png", "\"🧠\"")
        );
        // A hidden cover and a missing one look the same: a token of the typed name.
        let hidden = p.project(&text("secret.jpg", "x"));
        let missing = p.project(&text("nothing.jpg", "x"));
        let token = |text: &str| {
            text.lines()
                .nth(1)
                .unwrap()
                .trim_start_matches("cover: ")
                .to_owned()
        };
        assert!(
            is_token(&token(&hidden)) && is_token(&token(&missing)),
            "{hidden}"
        );
        assert_eq!(token(&hidden).len(), token(&missing).len());
        assert!(!hidden.contains("secret"));
        // Pushed back unchanged, the token is the owner's cover again; a typed hidden name
        // becomes a token, and a visible guest name the owner's.
        let raw = text("secret.jpg", "x");
        assert_eq!(p.unproject(&p.project(&raw), &[&raw]), raw);
        let typed = p.unproject(&text("secret.jpg", "mine.png"), &[]);
        assert!(typed.starts_with("---\ncover: ?"), "{typed}");
        assert!(typed.contains("icon: fresh01.png\n"), "{typed}");
        // Outside the frontmatter, `cover:` is only text.
        let body = "# A\ncover: secret.jpg\n";
        assert_eq!(p.project(body), body);
    }

    #[test]
    fn a_push_maps_tokens_and_guest_paths_back() {
        let scope = ShareScope::new("work/clients/acme.md");
        let none = HashMap::new();
        let p = projection(&scope, &none);
        let raw = "A [[work/hr/salary#Q3|pay]] B [[work/hr/salary]] C [[work/clients/acme/x]]\n";
        let projected = p.project(raw);
        let edited = format!(
            "{projected}New [[acme/y|why]] and [[Salary Review]] and [[?0123456789abcdef]]\n"
        );
        let back = p.unproject(&edited, &[raw]);
        assert_eq!(
            back,
            format!(
                "{raw}New [[work/clients/acme/y|why]] and [[Salary Review]] and [[?0123456789abcdef]]\n"
            ),
        );
        // A typed link to a hidden page projects as one the owner wrote.
        let typed = p.project("[[Work/HR/Salary]]");
        assert!(projected.contains(&typed[2..typed.len() - 2]));
    }

    #[test]
    fn a_guest_typed_embed_never_reaches_a_hidden_file() {
        let scope = ShareScope::new("acme.md");
        let visible = HashMap::from([("aaa.png".to_owned(), "aaa.png".to_owned())]);
        let p = projection(&scope, &visible);
        let raw = "![[secret.pdf]]\n[[hidden]]\n";
        let projected = p.project(raw);
        // Turning a hidden link's token into an embed doesn't make an embed of it.
        let link_token = projected.lines().nth(1).unwrap().trim_matches(['[', ']']);
        let pushed = format!("{projected}![[secret.pdf]]\n![[aaa.png]]\n![[{link_token}]]\n");
        let back = p.unproject(&pushed, &[raw]);
        let lines: Vec<&str> = back.lines().collect();
        assert_eq!(&lines[..2], ["![[secret.pdf]]", "[[hidden]]"]);
        assert!(lines[2].starts_with("![[?"), "{}", lines[2]);
        assert_eq!(lines[3], "![[aaa.png]]");
        assert_eq!(lines[4], format!("![[{link_token}]]"));
    }

    #[test]
    fn a_fence_left_open_in_the_body_never_shows_a_comments_links() {
        let scope = ShareScope::new("work/clients/acme.md");
        let none = HashMap::new();
        let p = projection(&scope, &none);
        let raw = "```\n[[work/hr/bonus]]\n\n<!-- cortex-review:start -->\n### [c1] “x”\n> **alice:** See [[work/hr/salary]] and [[work/clients/acme/x]]\n<!-- cortex-review:end -->\n";
        let projected = p.project(raw);
        assert!(!projected.contains("salary"), "{projected}");
        assert!(projected.contains("and [[acme/x]]"), "{projected}");
        assert_eq!(p.unproject(&projected, &[raw]), raw);
    }

    #[test]
    fn a_line_keeps_the_owners_backticks_unless_they_would_show_a_link() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let text = "It`s [[work/pay|a ` b]] and [[work/hr]]\n\n[[work/`x`]]\n";
        let seen = view.project(text);
        let edited = seen.replace("and", "or");
        assert_eq!(view.unproject(&edited, &[text]), text.replace("and", "or"),);
        // A target can't lose its backticks, so that copy stays a token.
        let token = seen.lines().last().unwrap();
        let copied = format!("{seen}\n` {token}\n");
        let stored = view.unproject(&copied, &[text]);
        assert_eq!(stored, format!("{text}\n` {token}\n"));
        assert_eq!(view.project(&stored), copied);
    }

    #[test]
    fn putting_back_many_links_on_one_line_stays_quick() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let known = "[[work/pay|a ` b]]\n\n> ![[pay.png]]\n";
        let seen = view.project(known);
        let link = seen.lines().next().unwrap();
        let embed = seen.lines().last().unwrap().trim_start_matches("> ");
        let started = std::time::Instant::now();
        for (start, token) in [("", link), ("", embed), ("<mark data-c=\"", embed)] {
            let line = format!("{start}{}\n", token.repeat(20_000));
            let stored = view.unproject(&line, &[known]);
            assert!(view.project(&stored) == line, "{start}{token}");
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn putting_back_many_links_from_code_stays_quick() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let own = "[[work/pay|a ` b]] ` [[work/hr]] ` x ` ".repeat(10_000);
        let seen = view.project(&own);
        let started = std::time::Instant::now();
        assert!(view.unproject(&seen, &[&own]) == own);
        // Pairs moved by one more backtick, and copies that are all in code.
        let token = &seen[seen.rfind("[[").unwrap()..seen.rfind("]]").unwrap() + 2];
        for line in [
            format!("` {seen}"),
            format!("`{}`", token.repeat(20_000)),
            format!("`{token}` [[").repeat(10_000),
        ] {
            let stored = view.unproject(&line, &[&own]);
            assert!(!view.project(&stored).contains("work/"));
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn a_backtick_in_a_title_or_change_never_shows_a_link() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let heading = "### [c1] “a ` b [[work/hr]]” (`mode: suggest` · `status: open`)";
        let text = format!(
            "x\n\n<!-- cortex-review:start -->\n## Agent Review\n\n{heading}\n```diff\n- a ` b [[work/hr]]\n+ [[work/hr]]\n```\n<!-- cortex-review:end -->\n"
        );
        let seen = view.project(&text);
        assert!(!seen.contains("work/hr"), "{seen}");
        assert_eq!(view.unproject(&seen, &[&text]), text);
    }
}
