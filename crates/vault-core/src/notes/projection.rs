// Link projection for page shares (docs/06 §10, Link Projection): a share root's pages reach
// a guest at root-relative paths, and every link outside what the guest can see becomes an
// opaque `[[?<token>]]`, keyed per guest, so a hidden page and a missing one look the same.
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::error::{Result, VaultError};
use crate::index::extract::embed;
use crate::index::links::{embeds_file, note_line_links};
use crate::notes::addresses::as_served;
use crate::notes::align::{kept_lines, kept_spans};
use crate::notes::envelope::Envelope;
use crate::notes::path::ATTACHMENTS_PREFIX;
use crate::notes::review::{review_links, without_mark_tags};
use crate::store::hash::RevHash;
use crate::vault::CONFLICT_MARK;

const NOTE_EXT: &str = ".md";
// Starts every token; never in a page name (docs/03 §2).
const TOKEN_MARK: char = '?';
// Hex digits of every token.
pub const TOKEN_LEN: usize = 16;
// Opens the frontmatter block.
const FENCE: &str = "---\n";
// Frontmatter keys whose value may name an attachment (docs/01 §2).
const ATTACHMENT_KEYS: [&str; 2] = ["cover", "icon"];
const MAX_EXT_CHARS: usize = 10;
const CODE_MARK: char = '`';
const LINK_OPEN: &str = "[[";
const LINK_CLOSE: &str = "]]";
// Most links looked at that end in one place. A page's name may hold brackets too.
pub(crate) const MAX_NESTED: usize = 4;
// Longest note a guest may send, in bytes and in lines, as the vault waits while one is worked
// on. A page that is longer already may still be edited, and grow by a little each time.
const MAX_SENT: usize = 2 * 1024 * 1024;
const MAX_LINES: usize = 128 * 1024;
const MAX_ADDED: usize = 4 * 1024;
const MAX_ADDED_LINES: usize = 100;
// Most bytes the owner's links may add to what a guest sent, unless the page's do so already.
const MAX_GROWTH: usize = 1024 * 1024;
// Shortest text whose links are kept, and how many texts: those before and after a save, each
// as the owner and the guest see it.
const MIN_KEPT: usize = 64 * 1024;
const MAX_KEPT: usize = 4;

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
    pub attachments: &'a HashMap<String, String>,
    // Keyed already, as a page can hold many thousand links.
    mac: Hmac<Sha256>,
    // The links of the long texts read last, as each step of a save reads the same few again.
    read: RefCell<VecDeque<(RevHash, Vec<Wikilink>)>>,
}

impl<'a> Projection<'a> {
    pub fn new(
        scope: &'a ShareScope,
        key: &'a [u8],
        attachments: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            scope,
            attachments,
            mac: KeyInit::new_from_slice(key).expect("HMAC takes a key of any length"),
            read: RefCell::default(),
        }
    }

    // `every_span` of `text`.
    fn every_span(&self, text: &str) -> Vec<Wikilink> {
        if text.len() < MIN_KEPT {
            return every_span(text);
        }
        let id = RevHash::of(text.as_bytes());
        let mut read = self.read.borrow_mut();
        if let Some((_, spans)) = read.iter().find(|(known, _)| *known == id) {
            return spans.clone();
        }
        let spans = every_span(text);
        read.push_back((id, spans.clone()));
        if read.len() > MAX_KEPT {
            read.pop_front();
        }
        spans
    }

    // `spans` of `text`.
    fn spans(&self, text: &str) -> Vec<Wikilink> {
        shown_spans(self.every_span(text))
    }

    // As `note_links`, for a text this projection reads again.
    pub(crate) fn note_links(&self, text: &str) -> HashMap<String, usize> {
        count_links(text, self.spans(text))
    }

    // The owner's path for guest path `guest`, when the guest can see what is there: a note
    // in the namespace, or a visible attachment.
    pub fn owner_path(&self, guest: &str) -> Option<String> {
        match guest.strip_prefix(ATTACHMENTS_PREFIX) {
            Some(name) => self
                .attachments
                .iter()
                .find(|(_, seen)| seen.as_str() == name)
                .map(|(owner, _)| format!("{ATTACHMENTS_PREFIX}{owner}")),
            None => self.scope.to_owner(guest),
        }
    }

    // The guest's path for owner path `owner`, when they can see it.
    pub fn guest_path(&self, owner: &str) -> Option<String> {
        match owner.strip_prefix(ATTACHMENTS_PREFIX) {
            Some(name) => self
                .attachments
                .get(name)
                .map(|guest| format!("{ATTACHMENTS_PREFIX}{guest}")),
            None => self.scope.to_guest(owner),
        }
    }

    // `text` as the guest sees it.
    pub fn project(&self, text: &str) -> String {
        let targets = self.spans(text).into_iter().filter_map(|link| {
            let projected = self.project_inner(&text[link.inner.clone()], link.embed)?;
            Some((link.inner, projected))
        });
        splice(text, targets).0
    }

    // The links in the note of `text` the guest doesn't see as they are, by `link_key`.
    pub(crate) fn hidden_links(&self, text: &str) -> HashSet<String> {
        in_note(text, self.spans(text))
            .filter(|link| {
                self.project_inner(&text[link.inner.clone()], link.embed)
                    .is_some()
            })
            .map(|link| link_key(&text[link.inner]))
            .collect()
    }

    // The links of `text` the guest would see hidden but for being in code, where they are shown
    // as stored, by `link_key`.
    pub(crate) fn exposed_links(&self, text: &str) -> HashSet<String> {
        let mut links = unlinked(text);
        links.retain(|(inner, embed)| self.project_inner(inner, *embed).is_some());
        links
            .into_iter()
            .map(|(inner, _)| link_key(inner))
            .collect()
    }

    // The tokens that stand for links of `text`.
    pub(crate) fn tokens_of(&self, text: &str) -> HashSet<String> {
        self.spans(text)
            .into_iter()
            .filter_map(|link| {
                let seen = self.project_inner(&text[link.inner], link.embed)?;
                is_token(&seen).then_some(seen)
            })
            .collect()
    }

    // Refuses a guest's `text` when it is too long, for a page they see as `seen`.
    pub fn check_size(text: &str, seen: &str) -> Result<()> {
        let lines = |text: &str| text.matches('\n').count();
        let fits = text.len() <= MAX_SENT.max(seen.len() + MAX_ADDED)
            && lines(text) <= MAX_LINES.max(lines(seen) + MAX_ADDED_LINES);
        fits.then_some(()).ok_or(VaultError::PageTooLarge)
    }

    // A guest's `pushed` text as the owner's: tokens and guest paths mapped back through
    // `known` (the owner's current text, then the base), each to the link it stood for there
    // (`Originals`); an embed of an attachment the guest can't see becomes a token. Nothing
    // goes back that would then show or open what is hidden (`put_back`). An address with a
    // token in it is read as it was served (`as_served`). Refuses text whose links would make
    // it far longer.
    pub fn unproject(&self, pushed: &str, known: &[&str]) -> Result<String> {
        let known_links: Vec<Originals> = known.iter().map(|text| self.originals(text)).collect();
        Self::check_size(pushed, known_links.first().map_or("", |links| &links.seen))?;
        let seen: Vec<&str> = known_links.iter().map(|links| &*links.seen).collect();
        let pushed = &*as_served(pushed, &seen);
        let mut links = self.every_span(pushed);
        let grown = |text: &&str, links: &Originals| text.len().saturating_sub(links.seen.len());
        let grown = known.iter().zip(&known_links).map(|(a, b)| grown(a, b));
        let room = grown.max().unwrap_or(0).max(MAX_GROWTH);
        let known_links: Vec<_> = known_links
            .into_iter()
            .map(|known| {
                let lines = kept_lines(&known.seen, pushed);
                (known, lines)
            })
            .collect();
        add_misread(&mut links, &known_links);
        let mut raws = kept_originals(pushed, &links, known_links);
        let by_guest_name: HashMap<&str, &str> = self
            .attachments
            .iter()
            .map(|(owner, guest)| (guest.as_str(), owner.as_str()))
            .collect();
        let targets = links.into_iter().enumerate().filter_map(|(index, link)| {
            let inner = &pushed[link.inner.clone()];
            if let Some(raw) = raws[index].take() {
                return (raw != inner).then_some((link, raw));
            }
            let mapped = match (link.in_code, link.embed) {
                (true, _) => None,
                (false, true) => self.owner_embed(inner, &by_guest_name),
                (false, false) => self.owner_link(inner),
            };
            Some((link, Cow::Owned(mapped?)))
        });
        let targets = within(targets, room)?;
        let current = known.first().copied().unwrap_or_default();
        Ok(self.put_back(pushed, targets, current))
    }

    // The links of `text` as the guest sees them, those the guest has in code apart: without an
    // alias's backtick, the others on its line can pair around a link.
    fn originals<'t>(&self, text: &'t str) -> Originals<'t> {
        let links = self.every_span(text);
        let targets = links.iter().map(|link| {
            let raw = &text[link.inner.clone()];
            let seen = match link.in_code {
                true => None,
                false => self.project_inner(raw, link.embed),
            };
            (
                link.inner.clone(),
                seen.map_or(Cow::Borrowed(raw), Cow::Owned),
            )
        });
        let (seen, places) = splice(text, targets);
        let shown = self.spans(&seen);
        let links = links
            .iter()
            .zip(places)
            .map(|(link, place)| (link, !is_shown(&shown, &place), place))
            .filter(|(link, in_code, _)| !(link.in_code && *in_code))
            .map(|(link, in_code, place)| Original {
                place,
                in_code,
                embed: link.embed,
                value: link.value,
                raw: &text[link.inner.clone()],
            })
            .collect();
        Originals { seen, links }
    }

    // `pushed` with the owner's text put back in each target. The result must show the guest
    // each one projected, and open no hidden file that `current` doesn't:
    // - A backtick in the owner's text can put a link in code, which is shown as stored. On
    //   such a line the names and aliases that bring one lose it, once what the guest had in
    //   code is left there.
    // - What still wouldn't stay hidden is left as the guest sent it.
    fn put_back(
        &self,
        pushed: &str,
        targets: Vec<(Wikilink, Cow<'_, str>)>,
        current: &str,
    ) -> String {
        if targets.is_empty() {
            return pushed.to_owned();
        }
        let opened: HashSet<&str> = self
            .hidden_files_opened(current, &self.spans(current), false)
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
                    Some((index, (link.inner.clone(), raw)))
                })
                .unzip();
            let (text, places) = splice(pushed, chosen.into_iter());
            let shown = self.spans(&text);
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
                        .and_then(|path| path.strip_prefix(ATTACHMENTS_PREFIX))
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
    ) -> Result<String> {
        let tokens = |text: &str| -> HashSet<(bool, String)> {
            self.spans(text)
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
            for link in self.spans(&served) {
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
            return Ok(text);
        }
        let mut used: HashMap<(bool, String), usize> = HashMap::new();
        let targets = self.spans(&text).into_iter().filter_map(|link| {
            let key = (link.embed, text[link.inner.clone()].to_owned());
            let raws = found.get(&key)?;
            let count = used.entry(key).or_default();
            let raw = raws[(*count).min(raws.len() - 1)].as_str();
            *count += 1;
            Some((link, Cow::Borrowed(raw)))
        });
        let targets = within(targets, MAX_GROWTH)?;
        Ok(self.put_back(&text, targets, ""))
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
    pub(crate) fn token(&self, target: &str, embed: bool) -> String {
        let mut mac = self.mac.clone();
        mac.update(if embed { b"embed:" } else { b"link:" });
        mac.update(target.to_ascii_lowercase().as_bytes());
        let digest = mac.finalize().into_bytes();
        let (half, _) = digest.split_first_chunk().expect("a digest is longer");
        format!("{TOKEN_MARK}{:0TOKEN_LEN$x}", u64::from_be_bytes(*half))
    }
}

// What is in a link's brackets however it is written: a table's cell escapes the `|`, and the
// editor trims both parts and leaves out an empty name.
pub(crate) fn link_key(raw: &str) -> String {
    let raw = raw.replace("\\|", "|");
    let (target, name) = raw.split_once('|').unwrap_or((&raw, ""));
    match (target.trim(), name.trim()) {
        (target, "") => target.to_owned(),
        (target, name) => format!("{target}|{name}"),
    }
}

// What a link or embed of `key`, a `link_key`, names, as two of one token do alike.
pub(crate) fn targets_of(key: &str) -> [String; 2] {
    [false, true].map(|embed| split_target(key, embed).0.trim().to_ascii_lowercase())
}

// Those of `spans`, of `text`, in its note, its frontmatter and comments apart.
fn in_note(text: &str, spans: Vec<Wikilink>) -> impl Iterator<Item = Wikilink> {
    let envelope = Envelope::split(text);
    let start = envelope.frontmatter.map_or(0, str::len);
    let body = start..start + envelope.body.len();
    spans
        .into_iter()
        .filter(move |link| body.contains(&link.inner.start))
}

// How often the note of `text` holds each link, by `link_key`.
pub(crate) fn note_links(text: &str) -> HashMap<String, usize> {
    count_links(text, spans(text))
}

// Where the inside of each link in the note of `text` is.
pub(crate) fn link_places(text: &str) -> Vec<Range<usize>> {
    in_note(text, spans(text)).map(|link| link.inner).collect()
}

// What `text` has in `[[…]]` that is no link there, as in code: the inside, and whether it would
// be an embed. Of many that end at the same `]]`, the first and the last few.
fn unlinked(text: &str) -> Vec<(&str, bool)> {
    let starts = link_starts(text);
    let mut starts = starts.iter().peekable();
    let mut found = Vec::new();
    // The next `]` or line end, and how many found end there.
    let (mut end, mut same) = (0, 0);
    let mut from = 0;
    while let Some(at) = text[from..].find(LINK_OPEN) {
        let open = from + at;
        let inner = open + LINK_OPEN.len();
        while starts.next_if(|start| **start < inner).is_some() {}
        if end < inner {
            let next = text[inner..].find([']', '\n']);
            (end, same) = (next.map_or(text.len(), |next| inner + next), 0);
        }
        from = inner;
        if starts.peek() == Some(&&inner) {
            continue;
        }
        // A link further in ends there instead.
        let has_link = starts.peek().is_some_and(|start| **start < end);
        if !has_link && text[end..].starts_with(LINK_CLOSE) {
            if same == MAX_NESTED {
                found.remove(found.len() + 1 - MAX_NESTED);
                same -= 1;
            }
            found.push((&text[inner..end], text[..open].ends_with('!')));
            same += 1;
        }
        // The brackets of `[[[a]]` open it one later.
        from = open + 1;
    }
    found
}

// Whether `text`, put together from `parts`, shows guests a link as stored that is hidden from
// them, or not there, in each part.
pub(crate) fn exposes_more(text: &str, parts: &[&str]) -> bool {
    let exposed = |text: &str| -> HashSet<String> {
        let links = unlinked(text).into_iter();
        links.map(|(inner, _)| link_key(inner)).collect()
    };
    let new = exposed(text);
    !new.is_empty() && {
        let known: HashSet<String> = parts.iter().flat_map(|part| exposed(part)).collect();
        !new.is_subset(&known)
    }
}

// Where the inside of each link of `text` starts, in its review block too.
pub(crate) fn link_starts(text: &str) -> Vec<usize> {
    spans(text)
        .into_iter()
        .map(|link| link.inner.start)
        .collect()
}

fn count_links(text: &str, spans: Vec<Wikilink>) -> HashMap<String, usize> {
    let mut links = HashMap::new();
    for link in in_note(text, spans) {
        *links.entry(link_key(&text[link.inner])).or_default() += 1;
    }
    links
}

// How often `text` holds each token, in a link or not.
pub(crate) fn token_counts(text: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for (at, _) in text.match_indices(TOKEN_MARK) {
        if let Some(token) = text.get(at..=at + TOKEN_LEN).filter(|name| is_token(name)) {
            *counts.entry(token).or_default() += 1;
        }
    }
    counts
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

// One of the owner's links, and how and where the guest sees it.
struct Original<'t> {
    place: Range<usize>,
    in_code: bool,
    embed: bool,
    value: bool,
    raw: &'t str,
}

// The owner's links that a guest's text can hold, and the text as the guest sees it.
struct Originals<'t> {
    seen: String,
    links: Vec<Original<'t>>,
}

// The lines of an `Originals` a guest's text still has (`kept_lines`).
type KeptLines = Vec<(Range<usize>, usize)>;

impl<'t> Originals<'t> {
    // Those on `line` of the text, with their index.
    fn in_line(&self, line: &Range<usize>) -> impl Iterator<Item = (usize, &Original<'t>)> {
        let first = self
            .links
            .partition_point(|link| link.place.start < line.start);
        let end = line.end;
        (first..)
            .zip(&self.links[first..])
            .take_while(move |(_, link)| link.place.start < end)
    }
}

// Adds to `links`, the `every_span` of `pushed`, those of `known` that a line it kept reads
// otherwise now, as if in code. A token has none of what a hidden link's alias held:
// - A backtick there kept the line from opening a code fence.
// - An empty part there kept the brackets before it from being part of the link.
fn add_misread(links: &mut Vec<Wikilink>, known: &[(Originals, KeptLines)]) {
    let mut misread: Vec<Wikilink> = Vec::new();
    for (known, lines) in known {
        for (line, start) in lines {
            for (_, original) in known.in_line(line) {
                let at = start + original.place.start - line.start;
                let inner = at..at + original.place.len();
                let read = links.partition_point(|link| link.inner.start < at);
                if links.get(read).is_none_or(|link| link.inner != inner) {
                    misread.push(Wikilink {
                        inner,
                        embed: original.embed,
                        value: original.value,
                        in_code: true,
                    });
                }
            }
        }
    }
    misread.sort_by_key(|link| link.inner.start);
    let mut end = 0;
    misread.retain(|link| {
        let apart = link.inner.start >= end;
        if apart {
            end = link.inner.end;
        }
        apart
    });
    links.retain(|link| {
        let next = misread.partition_point(|other| other.inner.end <= link.inner.start);
        misread
            .get(next)
            .is_none_or(|other| other.inner.start >= link.inner.end)
    });
    links.extend(misread);
    links.sort_by_key(|link| link.inner.start);
}

// The owner's text for each of `links`, those of `pushed`, from the first of `known` that has it.
// Links to one page look the same to a guest, so each is told by its place:
// - The one in the same line, wherever that line is now.
// - The one between the same words, in an edited line.
// - The next one not taken yet, or the last one when all are, as after a copy.
// One that isn't in its own line any more is written as its new place needs (`Tables::fitted`).
fn kept_originals<'t>(
    pushed: &str,
    links: &[Wikilink],
    known: Vec<(Originals<'t>, KeptLines)>,
) -> Vec<Option<Cow<'t, str>>> {
    let mut raws = vec![None; links.len()];
    let mut taken: Vec<Vec<bool>> = known
        .iter()
        .map(|(known, _)| vec![false; known.links.len()])
        .collect();
    // An edit of its line can bring a link out of code, so one in code counts for it too.
    let same = |index: usize, seen: &str, original: &Original| {
        let link = &links[index];
        link.embed == original.embed
            && (!link.in_code || original.in_code)
            && pushed[link.inner.clone()] == seen[original.place.clone()]
    };
    for ((known, lines), taken) in known.iter().zip(&mut taken) {
        for (line, start) in lines {
            for (at, original) in known.in_line(line) {
                let place = start + original.place.start - line.start;
                let index = links.binary_search_by_key(&place, |link| link.inner.start);
                if let Ok(index) = index
                    && raws[index].is_none()
                    && same(index, &known.seen, original)
                {
                    raws[index] = Some(original.raw);
                    taken[at] = true;
                }
            }
        }
    }
    let in_place: Vec<bool> = raws.iter().map(Option::is_some).collect();
    for ((known, _), taken) in known.iter().zip(&mut taken) {
        let left: Vec<usize> = (0..taken.len()).filter(|at| !taken[*at]).collect();
        let lost: Vec<usize> = (0..raws.len()).filter(|at| raws[*at].is_none()).collect();
        let old: Vec<_> = left
            .iter()
            .map(|at| known.links[*at].place.clone())
            .collect();
        let new: Vec<_> = lost.iter().map(|at| links[*at].inner.clone()).collect();
        for (from, to) in kept_spans(&known.seen, &old, pushed, &new) {
            let original = &known.links[left[from]];
            if same(lost[to], &known.seen, original) {
                raws[lost[to]] = Some(original.raw);
                taken[left[from]] = true;
            }
        }
    }
    // Those not taken by how the guest sees them, then the last of each, which stays.
    let mut left: HashMap<(bool, bool, &str), VecDeque<&str>> = HashMap::new();
    let mut last = HashMap::new();
    for ((known, _), taken) in known.iter().zip(&taken) {
        for (original, taken) in known.links.iter().zip(taken) {
            let seen = &known.seen[original.place.clone()];
            let key = (original.in_code, original.embed, seen);
            last.insert(key, original.raw);
            if !taken {
                left.entry(key).or_default().push_back(original.raw);
            }
        }
    }
    for (raw, link) in raws.iter_mut().zip(links).filter(|(raw, _)| raw.is_none()) {
        let mut key = (link.in_code, link.embed, &pushed[link.inner.clone()]);
        if !link.in_code && !last.contains_key(&key) {
            key.0 = true;
        }
        *raw = left
            .get_mut(&key)
            .and_then(VecDeque::pop_front)
            .or_else(|| last.get(&key).copied());
    }
    let tables = Tables::of(pushed);
    raws.into_iter()
        .zip(links)
        .zip(in_place)
        .map(|((raw, link), in_place)| {
            raw.map(|raw| match in_place {
                true => Cow::Borrowed(raw),
                false => tables.fitted(raw, link.inner.start),
            })
        })
        .collect()
}

// Where the lines of a text start, which of them are rows of a table and which hold a `|`.
pub(crate) struct Tables {
    starts: Vec<usize>,
    rows: Vec<bool>,
    piped: Vec<bool>,
}

impl Tables {
    // The rows as the editor writes them, each with a `|` before its first cell.
    pub(crate) fn of(text: &str) -> Self {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let starts = lines
            .iter()
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len();
                Some(start)
            })
            .collect();
        let cells: Vec<Option<Vec<&str>>> = lines.iter().map(|line| cells(line)).collect();
        let mut rows = vec![false; lines.len()];
        for at in 1..lines.len() {
            let (Some(above), Some(row)) = (&cells[at - 1], &cells[at]) else {
                continue;
            };
            if rows[at - 1] {
                rows[at] = true;
            } else if above.len() == row.len() && row.iter().all(|cell| is_delimiter(cell)) {
                rows[at - 1] = true;
                rows[at] = true;
            }
        }
        let piped = lines.iter().map(|line| line.contains('|')).collect();
        Self {
            starts,
            rows,
            piped,
        }
    }

    // The owner's `raw` for a link now at `at`. In a table the `|` before an alias is escaped, or
    // it ends the cell; anywhere else the escape would be part of the link's target.
    pub(crate) fn fitted<'r>(&self, raw: &'r str, at: usize) -> Cow<'r, str> {
        if !raw.contains('|') {
            return Cow::Borrowed(raw);
        }
        let bare = raw.replace("\\|", "|");
        let row = self.starts.partition_point(|start| *start <= at) - 1;
        if self.rows[row] {
            return Cow::Owned(bare.replace('|', "\\|"));
        }
        // Perhaps a table's row written another way.
        match self.piped[row] {
            true => Cow::Borrowed(raw),
            false => Cow::Owned(bare),
        }
    }
}

// The cells of a table's row, which may be in a quote or a list; `None` for another line.
fn cells(line: &str) -> Option<Vec<&str>> {
    let line = line.trim().trim_start_matches(['>', ' ', '\t', '-']);
    let row = line.strip_prefix('|')?;
    let mut cells = Vec::new();
    let mut start = 0;
    for (at, _) in row.match_indices('|') {
        if !row[..at].ends_with('\\') {
            cells.push(&row[start..at]);
            start = at + 1;
        }
    }
    if start < row.len() {
        cells.push(&row[start..]);
    }
    Some(cells)
}

// Whether `cell` is of the row under a table's head, such as `:---`.
fn is_delimiter(cell: &str) -> bool {
    let dashes = cell.trim();
    let dashes = dashes.strip_prefix(':').unwrap_or(dashes);
    let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
    !dashes.is_empty() && dashes.bytes().all(|byte| byte == b'-')
}

#[derive(Clone)]
struct Wikilink {
    inner: Range<usize>,
    embed: bool,
    // Whether it is a frontmatter value rather than in brackets.
    value: bool,
    // Whether it is in inline code, where it links nothing and is shown as stored.
    in_code: bool,
}

// `targets`, what goes in the place of a text's links, unless they make it more than `room`
// longer: a guest could write one long link and then its token many times.
fn within<'t>(
    targets: impl Iterator<Item = (Wikilink, Cow<'t, str>)>,
    room: usize,
) -> Result<Vec<(Wikilink, Cow<'t, str>)>> {
    let mut grown = 0;
    let mut kept = Vec::new();
    for (link, raw) in targets {
        grown += raw.len().saturating_sub(link.inner.len());
        if grown > room {
            return Err(VaultError::PageTooLarge);
        }
        kept.push((link, raw));
    }
    Ok(kept)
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
    shown_spans(every_span(text))
}

fn shown_spans(mut spans: Vec<Wikilink>) -> Vec<Wikilink> {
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
pub(crate) fn splice(
    text: &str,
    targets: impl Iterator<Item = (Range<usize>, impl AsRef<str>)>,
) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut places = Vec::new();
    let mut copied = 0;
    for (range, replacement) in targets {
        out.push_str(&text[copied..range.start]);
        let start = out.len();
        out.push_str(replacement.as_ref());
        places.push(start..out.len());
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    (out, places)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::index::links::rewrite_links;
    use crate::notes::envelope::keep_member_keys;
    use crate::notes::review::{link_guest_text, with_review_of};

    const KEY: &[u8] = b"guest key";

    fn projection<'a>(
        scope: &'a ShareScope,
        attachments: &'a HashMap<String, String>,
    ) -> Projection<'a> {
        Projection::new(scope, KEY, attachments)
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
        let other = Projection::new(&scope, b"other", &none);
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
        assert_eq!(p.unproject(&p.project(&raw), &[&raw]).unwrap(), raw);
        let typed = p.unproject(&text("secret.jpg", "mine.png"), &[]).unwrap();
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
        let back = p.unproject(&edited, &[raw]).unwrap();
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

    // Editors keep such text as a source block, saved as it was read.
    #[test]
    fn a_link_past_the_nesting_limit_is_hidden_put_back_and_renamed() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        for levels in [101, 600] {
            for marks in [">".repeat(levels), "- ".repeat(levels)] {
                let raw = format!("{marks} See [[work/hr/salary]]\n");
                let seen = view.project(&raw);
                assert!(seen.contains("[[?") && !seen.contains("salary"), "{seen}");
                let back = view.unproject(&format!("{seen}\nMore\n"), &[&raw]).unwrap();
                assert_eq!(back, format!("{raw}\nMore\n"));
                let renamed = rewrite_links(&raw, |slug| {
                    (slug == "work/hr/salary").then(|| "work/hr/pay".to_owned())
                });
                assert_eq!(renamed, Some(raw.replace("salary", "pay")));
            }
        }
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
        let back = p.unproject(&pushed, &[raw]).unwrap();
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
        assert_eq!(p.unproject(&projected, &[raw]).unwrap(), raw);
    }

    #[test]
    fn a_line_keeps_the_owners_backticks_unless_they_would_show_a_link() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let text = "It`s [[work/pay|a ` b]] and [[work/hr]]\n\n[[work/`x`]]\n";
        let seen = view.project(text);
        let edited = seen.replace("and", "or");
        assert_eq!(
            view.unproject(&edited, &[text]).unwrap(),
            text.replace("and", "or"),
        );
        // A target can't lose its backticks, so that copy stays a token.
        let token = seen.lines().last().unwrap();
        let copied = format!("{seen}\n` {token}\n");
        let stored = view.unproject(&copied, &[text]).unwrap();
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
            let stored = view.unproject(&line, &[known]).unwrap();
            assert!(view.project(&stored) == line, "{start}{token}");
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    // Each has a `|`, which a table's row would escape.
    #[test]
    fn putting_back_many_names_on_one_line_stays_quick() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let known = "[[work/pay|the pay]]\n";
        let link = view.project(known);
        let started = std::time::Instant::now();
        for (row, name) in [("", "|the pay"), ("| a |\n| - |\n| ", "\\|the pay")] {
            let sent = format!("{row}{}\n", link.trim().repeat(90_000));
            let stored = view.unproject(&sent, &[known]).unwrap();
            let own = format!("[[work/pay{name}]]");
            assert!(stored == format!("{row}{}\n", own.repeat(90_000)), "{row}");
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn putting_back_many_links_from_code_stays_quick() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        // In the second, code cuts the first link of each pair to some readers.
        for pair in [
            "[[work/pay|a ` b]] [[work/hr]] ` x ` ",
            "[[work/pay|a ` b]] ` [[work/hr]] ` x ` ",
        ] {
            let time_for = |count: usize| {
                let own = pair.repeat(count);
                let started = std::time::Instant::now();
                let seen = view.project(&own);
                assert!(!seen.contains("work/"), "{pair}");
                assert!(view.unproject(&seen, &[&own]).unwrap() == own, "{pair}");
                // Pairs moved by one more backtick, and copies that are all in code.
                let token = &seen[seen.rfind("[[").unwrap()..seen.rfind("]]").unwrap() + 2];
                for line in [
                    format!("` {seen}"),
                    format!("`{}`", token.repeat(count * 2)),
                    format!("`{token}` [[").repeat(count),
                ] {
                    let stored = view.unproject(&line, &[&own]).unwrap();
                    assert!(!view.project(&stored).contains("work/"), "{pair}");
                }
                started.elapsed()
            };
            // Four times the links take about 4 times as long; quadratic work would take 16. A
            // busy machine slows both sizes; the quickest of a few rounds count.
            let mut quickest = [std::time::Duration::MAX; 2];
            let quick = (0..5).any(|_| {
                for _ in 0..2 {
                    quickest[0] = quickest[0].min(time_for(2_500));
                }
                quickest[1] = quickest[1].min(time_for(10_000));
                quickest[1] < quickest[0] * 8
            });
            assert!(quick, "{pair}: a quarter and the whole took {quickest:?}");
        }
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
        assert_eq!(view.unproject(&seen, &[&text]).unwrap(), text);
    }

    // An edit to the owner's text, and the same edit as the guest sends it.
    #[test]
    fn links_to_one_hidden_page_are_told_apart_after_an_edit() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let (first, second, third) = (
            "[[work/hr#Pay|pay]]",
            "[[work/hr#Leave|leave]]",
            "[[work/hr|all of it]]",
        );
        let list = format!("- One {first}\n- Two {second}\n- Three {third}\n");
        let line = format!("Pay {first}, leave {second}, all {third}.\n");
        for (name, own, edited) in [
            (
                "first line deleted",
                &list,
                format!("- Two {second}\n- Three {third}\n"),
            ),
            (
                "line moved",
                &list,
                format!("- Three {third}\n- One {first}\n- Two {second}\n"),
            ),
            (
                "one deleted, the next reworded",
                &list,
                format!("- Two now {second}!\n- Three {third}\n"),
            ),
            (
                "line copied",
                &list,
                format!("{list}\nAgain:\n\n- One {first}\n"),
            ),
            (
                "first of a line deleted",
                &line,
                format!("Leave {second}, all {third}.\n"),
            ),
            (
                "middle of a line deleted",
                &line,
                format!("Pay {first}, all {third}.\n"),
            ),
        ] {
            let pushed = view.project(&edited);
            assert!(!pushed.contains("work/hr"), "{name}: {pushed}");
            assert_eq!(view.unproject(&pushed, &[own]).unwrap(), edited, "{name}");
        }
    }

    #[test]
    fn telling_many_links_apart_stays_quick() {
        let scope = ShareScope::new("work/acme.md");
        let none = HashMap::new();
        let view = projection(&scope, &none);
        let links = |from: usize, end: &str| -> String {
            (from..20_000)
                .map(|at| format!("Row {at} [[work/hr|see {at}]]{end}"))
                .collect()
        };
        let started = std::time::Instant::now();
        for end in ["\n", " "] {
            let own = links(0, end);
            let edited = links(1, end);
            assert!(view.unproject(&view.project(&edited), &[&own]).unwrap() == edited);
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    // What a page is made of, whole or cut anywhere.
    const PIECES: [&str; 30] = [
        "[[work/hr/salary|see pay]]",
        "[[work/hr/salary#Top]]",
        "[[work/hr|a ` b]]",
        "[[work/acme/notes]]",
        "![[pay.png]]",
        "![[work/hr]]",
        "[[",
        "]]",
        "|",
        "`",
        "``",
        "```",
        "```\n",
        "~~~\n",
        "\\",
        "\n",
        "\n\n",
        "- ",
        "> ",
        "    ",
        "words ",
        "<!-- ",
        " -->",
        "<mark data-c=\"c1\">",
        "</mark>",
        "---\n",
        "---\nid: 0123456789ab\nwrite_policy: hybrid\ncover: \"![[pay.png]]\"\n---\n",
        "write_policy: 5\n",
        "# Title\n",
        "\u{e9}",
    ];
    const BLOCK: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] \u{201c}x\u{201d} (`mode: comment_only` \u{b7} `status: open`)\n> **alice:** See [[work/hr/salary]]\n<!-- cortex-review:end -->\n";

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        // As a link's save and an invited guest's push go.
        #[test]
        fn an_unmodified_guest_save_leaves_the_page(
            pieces in proptest::collection::vec(proptest::sample::select(&PIECES[..]), 0..24),
            commented in proptest::bool::ANY,
        ) {
            let scope = ShareScope::new("work/acme.md");
            let none = HashMap::new();
            let view = projection(&scope, &none);
            let mut own = pieces.concat();
            if commented {
                if !own.is_empty() && !own.ends_with('\n') {
                    own.push('\n');
                }
                own.push_str(BLOCK);
            }
            let seen = view.project(&own);
            let pushed = keep_member_keys(&seen, &seen);
            prop_assert_eq!(&view.unproject(&pushed, &[&own]).unwrap(), &own);
            let note = keep_member_keys(&link_guest_text(&seen, &own), &seen);
            let raw = view.unproject(&note, &[&own]).unwrap();
            prop_assert_eq!(with_review_of(&raw, &own), Some(own));
        }

        // Links that go back where a guest's edit left them never show their names.
        #[test]
        fn an_edited_guest_save_shows_no_hidden_name(
            pieces in proptest::collection::vec(proptest::sample::select(&PIECES[..]), 0..16),
            edits in proptest::collection::vec(
                (0..400_usize, 0..12_usize, proptest::sample::select(&PIECES[6..])),
                1..5,
            ),
        ) {
            let scope = ShareScope::new("work/acme.md");
            let none = HashMap::new();
            let view = projection(&scope, &none);
            let own = pieces.concat();
            let seen = view.project(&own);
            // A link in code is shown already.
            if seen.contains("work/hr") {
                return Ok(());
            }
            let mut pushed: Vec<char> = seen.chars().collect();
            for (at, len, typed) in edits {
                let start = at % (pushed.len() + 1);
                let end = (start + len).min(pushed.len());
                pushed.splice(start..end, typed.chars());
            }
            let pushed: String = pushed.into_iter().collect();
            let stored = view.unproject(&pushed, &[&own]).unwrap();
            let shown = view.project(&stored);
            prop_assert!(!shown.contains("work/hr"), "{:?} stored as {:?}", pushed, stored);
        }
    }
}
