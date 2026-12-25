// Whether the hidden links of a guest's text stay links once the owner edits the page: the
// editor reads and writes the whole of it, so a link in a shape it reads otherwise, such as
// one at the end of a web address, becomes text that projection shows as stored.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::mem::take;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, Stopped};

use crate::error::{Result, VaultError};
use crate::notes::align::kept_lines;
use crate::notes::envelope::{Envelope, REVIEW_END, REVIEW_START};
use crate::notes::projection::{
    Projection, link_key, link_places, splice, targets_of, token_counts,
};
use crate::notes::review::{block_last, note_text, settled};
use crate::notes::trial::{Broken, Trial};
use crate::store::hash::RevHash;
use crate::store::writer::normalize_text;

// Longest one check runs.
const MAX_TIME: Duration = Duration::from_secs(20);
// How many bytes a word a link is in has on each side of it.
const MAX_WORD: usize = 1024;

// A guest's text about to be stored, to be tried away from the vault, as a page of megabytes
// takes seconds.
#[derive(Debug)]
pub struct LinkCheck {
    // The note to store, in each of its `forms`, with which of `served` it is likest.
    texts: Vec<(String, usize)>,
    // The note as the guest was served it last, in its forms too: its links may be in such
    // shapes already.
    served: Vec<String>,
    // The links the guest can't see as they are, by `link_key`, with how often the text they
    // sent spells each out itself. 0 for a link to a page the texts they were served hide one
    // to: passing with the name right but not with another would confirm it.
    hidden: BTreeMap<String, usize>,
}

impl LinkCheck {
    // The check that `stored` needs, at the guest's path `at`, made of their text `sent` and the
    // owner's links in `known`, the texts they were served, that of the page as it is now or
    // the last one first; `None` when it needs none. Refuses a text with a token left where one
    // of the owner's links was, or one in code in any form that was in none.
    pub(crate) fn of(
        view: &Projection,
        at: &str,
        sent: &str,
        stored: &str,
        known: &[&str],
    ) -> Result<Option<Self>> {
        let served = known.first().copied().unwrap_or_default();
        if served == stored {
            return Ok(None);
        }
        if leaves_token(view, stored, known) {
            return Err(Self::refusal(at));
        }
        // As it is stored.
        let stored = String::from_utf8_lossy(&normalize_text(stored.as_bytes())).into_owned();
        let (texts, served) = (forms(&stored), forms(served));
        if exposes(view, sent, &texts, &served) {
            return Err(Self::refusal(at));
        }
        let mut typed = view.note_links(sent);
        let links = known.iter().flat_map(|text| view.hidden_links(text));
        let named: HashSet<String> = links.flat_map(|link| targets_of(&link)).collect();
        typed.retain(|link, _| !targets_of(link).iter().any(|name| named.contains(name)));
        let hidden: BTreeMap<String, usize> = texts
            .iter()
            .flat_map(|(_, text)| view.hidden_links(text))
            .map(|link| {
                let times = typed.get(&link).copied().unwrap_or(0);
                (link, times)
            })
            .collect();
        if hidden.is_empty() {
            return Ok(None);
        }
        let likest = |(moved, settled): Form| {
            let like = [(moved, settled), (false, settled)];
            let place = |form| served.iter().position(|(each, _)| each == form);
            like.iter().find_map(place).unwrap_or(0)
        };
        let texts = texts
            .into_iter()
            .map(|(form, text)| (text, likest(form)))
            .collect();
        Ok(Some(Self {
            texts,
            served: served.into_iter().map(|(_, text)| text).collect(),
            hidden,
        }))
    }

    // Names this check, to tell it passed. A comment's id or time takes no part, as the next
    // try makes another.
    pub fn id(&self) -> RevHash {
        let mut parts = Vec::new();
        let mut add = |text: &str| {
            parts.extend(text.len().to_le_bytes());
            parts.extend(text.as_bytes());
        };
        for (text, served) in &self.texts {
            add(text);
            add(&served.to_string());
        }
        add("");
        self.served.iter().for_each(|text| add(text));
        add("");
        for (link, typed) in &self.hidden {
            add(link);
            add(&typed.to_string());
        }
        RevHash::of(&parts)
    }

    // The answer to a text that doesn't pass, at the guest's path `at`.
    pub fn refusal(at: &str) -> VaultError {
        VaultError::PathInvalid {
            path: at.to_owned(),
            reason: "a link to a page its owner hasn't shared would stop being a link there",
        }
    }

    // Whether the owner's next edit leaves every hidden link one, but for those the guest was
    // served where they are now and that it would break there too. Stops where that takes more
    // than about `memory` bytes or too long, and soon after `goes_on` says nobody waits.
    pub fn passes(
        &self,
        memory: usize,
        goes_on: impl Fn() -> bool + 'static,
    ) -> std::result::Result<bool, Stopped> {
        let until = Instant::now() + MAX_TIME;
        let limits = Limits {
            memory,
            goes_on: Rc::new(move || Instant::now() < until && goes_on()),
        };
        let broken = Trial::new(self.hidden.keys(), &limits)
            .broken(self.texts.iter().map(|(text, _)| text))?;
        let mut lost = self.hidden.clone();
        let mut broken = broken.into_iter();
        lost.retain(|_, typed| broken.next().is_some_and(|ways| !fits(&ways, &[*typed; _])));
        if lost.is_empty() {
            return Ok(true);
        }
        let mut kept = Vec::new();
        let (texts, served): (Vec<String>, Vec<String>) = self
            .texts
            .iter()
            .map(|(text, served)| told_apart(text, &self.served[*served], &lost, &mut kept))
            .unzip();
        if kept.is_empty() {
            return Ok(false);
        }
        let mut most: Vec<Broken> = lost.values().map(|typed| [*typed; _]).collect();
        most.extend(Trial::new(kept.iter(), &limits).broken(served.iter())?);
        let broken = Trial::new(lost.keys().chain(&kept), &limits).broken(texts.iter())?;
        Ok(broken
            .iter()
            .zip(&most)
            .all(|(ways, most)| fits(ways, most)))
    }
}

fn fits(broken: &Broken, most: &Broken) -> bool {
    broken.iter().zip(most).all(|(broken, most)| broken <= most)
}

// `text` and the `served` one with each of `links` that is in both in the same place, on its
// line or at least in its word, given a name of its own there, added to `names`.
fn told_apart(
    text: &str,
    served: &str,
    links: &BTreeMap<String, usize>,
    names: &mut Vec<String>,
) -> (String, String) {
    let places = |text: &str| -> Vec<Range<usize>> {
        let mut places = link_places(text);
        places.retain(|place| links.contains_key(&link_key(&text[place.clone()])));
        places
    };
    let (new, old) = (places(text), places(served));
    let mut pairs: Vec<Option<usize>> = vec![None; new.len()];
    let mut left = vec![true; old.len()];
    for (line, start) in kept_lines(served, text) {
        let first = old.partition_point(|place| place.start < line.start);
        for at in (first..old.len()).take_while(|at| old[*at].start < line.end) {
            let place = start + old[at].start - line.start;
            if let Ok(to) = new.binary_search_by_key(&place, |place| place.start)
                && pairs[to].is_none()
                && take(&mut left[at])
            {
                pairs[to] = Some(at);
            }
        }
    }
    let mut words: HashMap<_, VecDeque<usize>> = HashMap::new();
    for at in (0..old.len()).filter(|at| left[*at]) {
        if let Some(word) = word(served, &old[at]) {
            words.entry(word).or_default().push_back(at);
        }
    }
    for (pair, place) in pairs
        .iter_mut()
        .zip(&new)
        .filter(|(pair, _)| pair.is_none())
    {
        *pair = word(text, place)
            .and_then(|word| words.get_mut(&word))
            .and_then(VecDeque::pop_front);
    }
    let (mut in_new, mut in_old) = (Vec::new(), Vec::new());
    for (place, at) in new.into_iter().zip(pairs) {
        let Some(at) = at else { continue };
        let named = |place: &Range<usize>, text: &str| {
            (
                place.clone(),
                format!("k{}k{}", names.len(), &text[place.clone()]),
            )
        };
        let (new, old) = (named(&place, text), named(&old[at], served));
        names.push(link_key(&new.1));
        in_new.push(new);
        in_old.push(old);
    }
    in_old.sort_by_key(|(place, _)| place.start);
    (
        splice(text, in_new.into_iter()).0,
        splice(served, in_old.into_iter()).0,
    )
}

// What the link at `place` is written in, up to spaces and tags, and where in it the link is;
// `None` when that is far longer than any word, as looking at each such link would take long.
fn word<'a>(text: &'a str, place: &Range<usize>) -> Option<(&'a str, usize)> {
    let ends = |byte: &u8| byte.is_ascii_whitespace() || matches!(byte, b'<' | b'>');
    let (before, after) = (
        &text.as_bytes()[..place.start],
        &text.as_bytes()[place.end..],
    );
    let start = before.iter().rev().take(MAX_WORD).position(ends);
    let end = after.iter().take(MAX_WORD).position(ends);
    let start = start.or((before.len() < MAX_WORD).then_some(before.len()))?;
    let end = end.or((after.len() < MAX_WORD).then_some(after.len()))?;
    Some((&text[place.start - start..place.end + end], start))
}

// How the note of a text may be read later, with no check in between: whether with its review
// block moved below the text after it, and with how many of `settled` to go through first.
type Form = (bool, usize);

// The note of `text` in each of its forms.
fn forms(text: &str) -> Vec<(Form, String)> {
    let moved = match block_last(text) {
        Cow::Owned(moved) => Some(moved),
        Cow::Borrowed(_) => None,
    };
    [Some(text), moved.as_deref()]
        .into_iter()
        .zip([false, true])
        .filter_map(|(text, moved)| Some((text?, moved)))
        .flat_map(|(text, moved)| {
            let texts = [vec![note_text(text).to_owned()], settled(text)].concat();
            (0..)
                .zip(texts)
                .map(move |(at, text)| ((moved, at), whole(text)))
        })
        .collect()
}

// `note` so that a block of comments at its end is read as part of it, as with its own below.
fn whole(mut note: String) -> String {
    if Envelope::split(&note).review.is_some() {
        note.push_str(&format!("{REVIEW_START}\n{REVIEW_END}\n"));
    }
    note
}

// `text` with its frontmatter read as part of the note, as with a line typed above it in another
// program; `None` when it has none.
fn as_body(text: &str) -> Option<Cow<'_, str>> {
    let frontmatter = Envelope::split(text).frontmatter;
    frontmatter.map(|_| Cow::Owned(format!("\n{text}")))
}

// Whether one of `texts` shows as stored a hidden link that none of `served` does, nor the
// guest's own text `sent`.
fn exposes(
    view: &Projection,
    sent: &str,
    texts: &[(Form, String)],
    served: &[(Form, String)],
) -> bool {
    let exposed = |texts: &[(Form, String)]| -> HashSet<String> {
        texts
            .iter()
            .flat_map(|(_, text)| [Some(Cow::Borrowed(text.as_str())), as_body(text)])
            .flatten()
            .flat_map(|text| view.exposed_links(&text))
            .collect()
    };
    let new = exposed(texts);
    !new.is_empty() && {
        let known = exposed(served);
        let typed = view.exposed_links(sent);
        !new.iter()
            .all(|link| known.contains(link) || typed.contains(link))
    }
}

// Whether `stored` holds a token that stands for a link of `known`, more often than any of them
// does itself: the owner's link would be gone, with nothing to tell which it was.
fn leaves_token(view: &Projection, stored: &str, known: &[&str]) -> bool {
    let stored = block_last(stored);
    let counts = token_counts(note_text(&stored));
    if counts.is_empty() {
        return false;
    }
    let known_notes: Vec<_> = known.iter().map(|text| block_last(text)).collect();
    let before: Vec<HashMap<&str, usize>> = known_notes
        .iter()
        .map(|text| token_counts(note_text(text)))
        .collect();
    known
        .iter()
        .flat_map(|text| view.tokens_of(text))
        .any(|token| {
            let most = before.iter().filter_map(|counts| counts.get(&*token)).max();
            counts.get(&*token) > most
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::notes::projection::ShareScope;
    use crate::vault::Vault;

    fn passes(check: &LinkCheck) -> bool {
        check.passes(usize::MAX, || true).unwrap()
    }

    // `work` by a guest as the server does it: again once its links are checked.
    pub(crate) fn checked<T>(
        vault: &mut Vault,
        work: impl Fn(&mut Vault) -> Result<T>,
    ) -> Result<T> {
        match work(vault) {
            Err(VaultError::LinksUnchecked(check)) if passes(&check) => {
                vault.links_passed(check.id());
                work(vault)
            }
            Err(VaultError::LinksUnchecked(_)) => Err(LinkCheck::refusal("")),
            done => done,
        }
    }

    // The check of what a guest served `served` sends, `LINK` in it being its hidden link.
    fn try_check(served: &str, sent: &str) -> Result<Option<LinkCheck>> {
        let (scope, none) = (ShareScope::new("work/acme.md"), HashMap::new());
        let view = Projection::new(&scope, b"k", &none);
        let seen = view.project(served);
        let at = seen.find("[[?").unwrap();
        let end = at + seen[at..].find("]]").unwrap() + 2;
        let sent = sent.replace("LINK", &seen[at..end]);
        let stored = view.unproject(&sent, &[served]).unwrap();
        LinkCheck::of(&view, "acme.md", &sent, &stored, &[served])
    }

    fn may_store(served: &str, sent: &str) -> bool {
        try_check(served, sent).is_ok_and(|check| check.is_none_or(|check| passes(&check)))
    }

    const PAGE: &str = "See [[hr/pay#May|the pay]] for it.\n";

    #[test]
    fn a_hidden_link_the_editor_would_spell_out_is_refused() {
        for sent in [
            "See https://example.com/LINK for it.\n",
            "See www.example.com/LINK for it.\n",
            "1. ````\n  LINK\n",
            "a\n\n    ```\n    LINK\n",
            // The list goes on past the blank line, so its second item holds a fence.
            "a. x\n\nb. ````\n   LINK\n",
            "ii) x\n\niii) ```LINK\n",
            // Read as code here, so its token would stay for good.
            "`LINK`\n",
            "<mark data-c=\"c1\">https://a.b/</mark>LINK\n",
            "[](http://x.y)LINK\n",
            "\\[a](http://x.y)LINK\n",
        ] {
            assert!(!may_store(PAGE, sent), "{sent}");
        }
    }

    // The owner typing above the frontmatter in another program makes it part of the note.
    #[test]
    fn a_fence_in_the_frontmatter_over_a_hidden_link_is_refused() {
        let fenced = "---\na: |\n  x\n```\n---\nLINK\n";
        assert!(!may_store(PAGE, fenced));
        assert!(!may_store("---\na: 1\n---\n[[hr/pay]]\n", fenced));
        assert!(may_store(PAGE, "---\na: 1\ntags: [b]\n---\nLINK\n"));
        let own = "---\na: x\n```\n---\n[[hr/pay]]\n";
        assert!(may_store(own, "---\na: x\n```\n---\nWords. LINK\n"));
    }

    // The editor holds it as text, which the owner's next word there would escape.
    #[test]
    fn a_hidden_link_moved_to_a_footnote_is_refused() {
        let footnote = "[^1]: LINK\n";
        assert!(!may_store("[[hr/pay]]\n", footnote));
        assert!(may_store("[^1]: [[hr/pay]]\n", footnote));
    }

    #[test]
    fn a_link_an_accepted_suggestion_would_spell_out_is_refused() {
        let page = |new: &str| {
            format!(
                "See <mark data-c=\"c1\">it</mark>LINK here.\n\n\
                 <!-- cortex-review:start -->\n## Review comments\n\n\
                 ### [c1] \"it\" (suggestion)\n> **AI:** Hm\n\n\
                 ```diff\n- it\n+ {new}\n```\n\n<!-- cortex-review:end -->\n"
            )
        };
        assert!(may_store(PAGE, &page("that ")));
        assert!(!may_store(PAGE, &page("https://a.b/")));
    }

    #[test]
    fn a_hidden_link_moved_anywhere_it_stays_one_is_stored() {
        for sent in [
            "LINK\n",
            "New words, LINK, and **LINK**.\n\n- LINK\n  1. *LINK*\n\n> LINK\n",
            "# LINK\n\n- [ ] LINK\n\n| a | b |\n| --- | --- |\n| x | y |\n\nLINK\n",
            "> [!note] LINK\n> LINK\n\n```\n[[Page]]\n```\n\nLINK `[[Page]]`\n",
            "[https://example.com/](https://example.com/) LINK\n",
            "[site](https://example.com/)LINK\n",
        ] {
            assert!(may_store(PAGE, sent), "{sent}");
        }
    }

    // The `|` before its alias would end the cell, and escaped it is part of the target elsewhere.
    #[test]
    fn a_hidden_link_moves_in_and_out_of_a_table() {
        let table = "| a |\n| --- |\n| LINK |\n";
        assert!(may_store("[[hr/pay]]\n", table));
        assert!(may_store(PAGE, table));
        let (scope, none) = (ShareScope::new("work/acme.md"), HashMap::new());
        let view = Projection::new(&scope, b"k", &none);
        let (aliased, escaped) = ("[[hr/pay#May|the pay]]", "[[hr/pay#May\\|the pay]]");
        for place in [
            table,
            "> | a | b |\n> | :-- | --: |\n> | LINK | x |\n",
            "- a\n  | LINK |\n  | --- |\n",
        ] {
            let served = format!("{aliased}\n\nEnd.\n");
            let sent = place.replace("LINK", &format!("[[{}]]", view.token("hr/pay", false)));
            let inside = view.unproject(&sent, &[&served]).unwrap();
            assert_eq!(inside, place.replace("LINK", escaped));
            let sent = view.project(&served);
            assert_eq!(view.unproject(&sent, &[&inside]).unwrap(), served);
        }
        // Not a table.
        let sent = format!("| [[{}]] |\n", view.token("hr/pay", false));
        let stored = view.unproject(&sent, &[&format!("{aliased}\n")]).unwrap();
        assert_eq!(stored, format!("| {aliased} |\n"));
    }

    #[test]
    fn a_shape_the_page_has_already_is_not_blamed_on_the_guest() {
        let served = "See https://example.com/[[hr/pay]] for it.\n";
        assert!(may_store(
            served,
            "Now see https://example.com/LINK for it.\n"
        ));
        assert!(!may_store(
            served,
            "https://example.com/LINK https://example.com/LINK\n"
        ));
    }

    // Else a guest makes such a place first, or finds one of the owner's, and puts another way to
    // break the link in it.
    #[test]
    fn a_broken_link_of_the_page_excuses_no_other() {
        for (served, sent) in [
            ("See $HOME/[[hr/pay]]/$PATH now.\n", "https://a.b/LINK\n"),
            ("Pay $[[hr/pay]]$ now.\n", "Pay https://a.b/LINK now.\n"),
            ("$$\n[[hr/pay]]\n$$\n", "https://a.b/LINK\n"),
            ("Pay $[[hr/pay]]$ now.\n", "[^1]: $LINK$\n"),
            ("Pay $[[hr/pay]]$ now.\n", "```\nLINK\n```\n\n$LINK$\n"),
            // What the owner's editor makes of the first step below.
            (
                "&lt;!--\n\n\thttps://a.b/[[hr/pay]]\n",
                "https://a.b/LINK\n",
            ),
            (PAGE, "<!--\n\n\thttps://a.b/LINK\n"),
            // A word typed before the marks, or a list made of the line before, does it here.
            (PAGE, "</a>**<b>https://a.b/LINK<b>***\n"),
            (PAGE, "a\n\n      ~~~LINK\n"),
            (PAGE, "a\n\n    - ```\n    \t    LINK\n"),
            (PAGE, "a\n\n     ```\n    LINK\n"),
            (PAGE, "a\n\n    \u{2028}```LINK\n"),
        ] {
            assert!(!may_store(served, sent), "{served} {sent}");
        }
    }

    // Alone, the editor keeps a definition as it is; in a paragraph it writes its name as text.
    #[test]
    fn a_link_in_a_definition_joined_to_text_is_refused() {
        let served = "Intro.\n\n[ref]: https://x.y/[[hr/pay]]\n";
        assert!(!may_store(served, "Intro.\n[ref]: https://x.y/LINK\n"));
        assert!(may_store(
            served,
            "Intro now.\n\nx\n\n[ref]: https://x.y/LINK\n"
        ));
    }

    #[test]
    fn a_bracket_typed_before_a_link_is_stored() {
        assert!(may_store(PAGE, "See \\[LINK for it.\n"));
    }

    // The owner mends the address, and their editor writes the link's name as its text.
    #[test]
    fn a_link_one_edit_from_an_address_is_refused() {
        for sent in [
            "Links: https:\n//a.b/LINK\n",
            "Links: https:\n\n//a.b/LINK\n",
            "See https: //a.b/LINK\n",
            "Pay: https&#58;//a.b/ LINK\n",
            "Pay: https&#58;//a.b/\n\nLINK\n",
        ] {
            assert!(!may_store(PAGE, sent), "{sent}");
        }
        let served = "See https: //a.b/[[hr/pay]]\n";
        assert!(may_store(served, "New.\n\nSee https: //a.b/LINK\n"));
        assert!(may_store(
            PAGE,
            "See https://a.b/ LINK\n\nhttps://a.b/\n\nLINK\n"
        ));
    }

    const BLOCK_START: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n\
        ### [c1] \u{201c}it\u{201d} (`mode: comment_only` \u{b7} `status: open`)\n> **a:** Hm\n";

    // The next comment moves the block below the link.
    #[test]
    fn a_link_that_a_moved_comment_block_would_break_is_refused() {
        let served = format!("See [[hr/pay]].\n\n{BLOCK_START}<!-- cortex-review:end -->\n");
        let sent =
            |line: &str| format!("https:\n{BLOCK_START}<!-- cortex-review:end -->\n{line}\n");
        assert!(may_store(&served, &sent("LINK")));
        assert!(!may_store(
            &served,
            &sent("/a.b/LINK").replace("https:", "https:/")
        ));
    }

    // Below the page's own block, the first would be no block but text.
    #[test]
    fn a_link_in_a_comment_block_above_another_is_checked() {
        let block = |line: &str| format!("{BLOCK_START}{line}<!-- cortex-review:end -->\n");
        let served = format!("See [[hr/pay]].\n\n{}", block(""));
        let sent = |line: &str| format!("See.\n\n{}{}", block(line), block(""));
        assert!(may_store(&served, &sent("LINK\n")));
        assert!(!may_store(&served, &sent("## https://a.b/LINK\n")));
    }

    #[test]
    fn a_page_with_broken_links_takes_other_edits() {
        for (served, sent) in [
            (
                "a $HOME/[[hr/pay]]/$PATH b\n",
                "New.\n\nx $HOME/LINK/$PATH y\n",
            ),
            ("Pay $[[hr/pay]]$ now.\n", "LINK\n\nPay $LINK$ today.\n"),
            ("a\n\n$$\n[[hr/pay]]\n$$\n", "$$\nLINK\n$$\n\nb\n"),
            (
                "- https://a.b/[[hr/pay]]\n- b\n",
                "- b\n- <mark data-c=\"c1\">https://a.b/LINK</mark>\n",
            ),
        ] {
            assert!(may_store(served, sent), "{served} {sent}");
        }
    }

    #[test]
    fn a_check_stops_at_its_memory_and_when_nobody_waits() {
        let deep = format!("{}{} LINK\n", "- ".repeat(99), "a".repeat(300_000));
        let check = try_check(PAGE, &deep).unwrap().unwrap();
        let stopped = check.passes(64 << 20, || true);
        assert_eq!(stopped, Err(Stopped::TooLarge));
        assert_eq!(check.passes(usize::MAX, || false), Err(Stopped::Ended));
    }

    #[test]
    fn a_name_the_guest_typed_is_theirs() {
        assert!(may_store("[[hr/tax]]\n", "https://a.b/[[hr/pay]]\n"));
    }

    #[test]
    fn a_guess_of_a_hidden_links_name_is_not_confirmed() {
        let served = "See [[hr/pay|May]].\n";
        for guess in ["[[hr/pay|May]]", "[[hr/pay|June]]", "[[hr/pay]]"] {
            let swapped = format!("https://a.b/LINK\n\n{guess}\n");
            assert!(!may_store(served, &swapped), "{guess}");
            let joined = format!("https://a.b/{guess}\n\nLINK\n");
            assert!(!may_store(served, &joined), "{guess}");
        }
    }

    // The editor writes it `[https://a.b/\[\[?…\]\]](https://a.b/[[?…]])`.
    #[test]
    fn a_page_with_an_address_joined_to_a_hidden_link_saves_from_the_editor() {
        let (scope, none) = (ShareScope::new("work/acme.md"), HashMap::new());
        let view = Projection::new(&scope, b"k", &none);
        for served in [
            "Top\n\nGo to https://a.b/[[hr/pay]] now.\n",
            "Top\n\n**www.a.b/[[hr/pay|May]]**\n",
            "Top\n\n| a                    |\n| -------------------- |\n| https://a.b/[[hr/pay]] |\n",
        ] {
            let typed = view.project(served).replace("Top", "Top typed");
            let sent = md_codec::serialize(&md_codec::parse(&typed));
            assert_ne!(sent, typed);
            let stored = view.unproject(&sent, &[served]).unwrap();
            assert!(
                stored.contains("a.b/[[hr/pay") && !stored.contains('?'),
                "{stored}"
            );
            let check = LinkCheck::of(&view, "acme.md", &sent, &stored, &[served]).unwrap();
            assert!(check.is_none_or(|check| passes(&check)), "{served}");
        }
    }
}
