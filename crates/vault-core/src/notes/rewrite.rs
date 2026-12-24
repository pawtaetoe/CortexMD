// Whether the hidden links of a guest's text stay links once the owner edits the page: the
// editor reads and writes the whole of it, so a link in a shape it reads otherwise, such as
// one at the end of a web address, becomes text that projection shows as stored.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use md_codec::{Limits, Stopped};

use crate::error::{Result, VaultError};
use crate::notes::projection::{Projection, targets_of, token_counts};
use crate::notes::review::{note_text, settled};
use crate::notes::trial::Trial;
use crate::store::hash::RevHash;

// Longest one check runs.
const MAX_TIME: Duration = Duration::from_secs(20);

// A guest's text about to be stored, to be tried away from the vault, as a page of megabytes
// takes seconds.
#[derive(Debug)]
pub struct LinkCheck {
    // The note to store, as it is and with its comments settled.
    texts: Vec<String>,
    // The notes the guest was served, whose links may be in such shapes already.
    known: Vec<String>,
    // The links the guest can't see as they are, by `link_key`, with how often the text they
    // sent spells each out itself. 0 for a link to a page `known` hides one to: passing with the
    // name right but not with another would confirm it.
    hidden: BTreeMap<String, usize>,
}

impl LinkCheck {
    // The check that `stored` needs, at the guest's path `at`, made of their text `sent` and the
    // owner's links in `known`; `None` when it needs none. Refuses a text with a token left where one of
    // the owner's links was.
    pub(crate) fn of(
        view: &Projection,
        at: &str,
        sent: &str,
        stored: &str,
        known: &[&str],
    ) -> Result<Option<Self>> {
        if known.contains(&stored) {
            return Ok(None);
        }
        if leaves_token(view, stored, known) {
            return Err(Self::refusal(at));
        }
        // As it is stored.
        let stored = stored.replace("\r\n", "\n");
        let texts = forms(&stored);
        let mut typed = view.note_links(sent);
        let links = known.iter().flat_map(|text| view.hidden_links(text));
        let named: HashSet<String> = links.flat_map(|link| targets_of(&link)).collect();
        typed.retain(|link, _| !targets_of(link).iter().any(|name| named.contains(name)));
        let hidden: BTreeMap<String, usize> = texts
            .iter()
            .flat_map(|text| view.hidden_links(text))
            .map(|link| {
                let times = typed.get(&link).copied().unwrap_or(0);
                (link, times)
            })
            .collect();
        Ok((!hidden.is_empty()).then(|| Self {
            texts,
            known: known.iter().map(|&text| text.to_owned()).collect(),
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
        for texts in [&self.texts, &self.known] {
            texts.iter().for_each(|text| add(text));
            add("");
        }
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

    // Whether the owner's next edit leaves every hidden link one, but for those it would break
    // in a text the guest was served too. Stops where that takes more than about `memory` bytes
    // or too long, and soon after `goes_on` says nobody waits.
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
        let trial = Trial::new(self.hidden.keys(), limits);
        let broken = trial.broken(&self.texts)?;
        let typed = self.hidden.values();
        let mut stays: Vec<bool> = broken.iter().zip(typed).map(|(a, b)| a <= b).collect();
        for known in &self.known {
            if stays.iter().all(|stays| *stays) {
                break;
            }
            let before = trial.broken(&forms(known))?;
            for (stays, (count, before)) in stays.iter_mut().zip(broken.iter().zip(before)) {
                *stays |= *count <= before;
            }
        }
        Ok(stays.iter().all(|stays| *stays))
    }
}

// The note of `text` as it is, then once its comments are settled.
fn forms(text: &str) -> Vec<String> {
    [vec![note_text(text).to_owned()], settled(text)].concat()
}

// Whether `stored` holds a token that stands for a link of `known`, more often than any of them
// does itself: the owner's link would be gone, with nothing to tell which it was.
fn leaves_token(view: &Projection, stored: &str, known: &[&str]) -> bool {
    let counts = token_counts(note_text(stored));
    if counts.is_empty() {
        return false;
    }
    let before: Vec<HashMap<&str, usize>> = known.iter().map(|text| token_counts(text)).collect();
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
        ] {
            assert!(!may_store(PAGE, sent), "{sent}");
        }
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
