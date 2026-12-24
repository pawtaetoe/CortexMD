// Whether the hidden links of a guest's text stay links once the owner edits the page: the
// editor reads and writes the whole of it, so a link in a shape it reads otherwise, such as
// one at the end of a web address, becomes text that projection shows as stored.
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use md_codec::{Document, Node, NodeKind};

use crate::error::{Result, VaultError};
use crate::notes::envelope::Envelope;
use crate::notes::projection::{Projection, link_key, note_links, token_counts};
use crate::notes::review::{note_text, settled};
use crate::store::hash::RevHash;

// Most times the editor's rewrite is tried. Nearly every text is as it stays after one.
const MAX_REWRITES: usize = 4;
// Longest one check runs before its text counts as failing. A list of 2 MB takes about 20 s.
const MAX_TIME: Duration = Duration::from_secs(60);

// A guest's text about to be stored, to be tried away from the vault, as a page of megabytes
// takes seconds.
#[derive(Debug)]
pub struct LinkCheck {
    // The note to store, as it is and with its comments settled.
    texts: Vec<String>,
    // The notes the guest was served, whose links may be in such shapes already.
    known: Vec<String>,
    // The links the guest can't see as they are, by `link_key`, with how often the text they
    // sent spells each out itself.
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
        let typed = note_links(sent);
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
        let parts = format!("{:?}{:?}{:?}", self.texts, self.known, self.hidden);
        RevHash::of(parts.as_bytes())
    }

    // The answer to a text that doesn't pass, at the guest's path `at`.
    pub fn refusal(at: &str) -> VaultError {
        VaultError::PathInvalid {
            path: at.to_owned(),
            reason: "a link to a page its owner hasn't shared would stop being a link there",
        }
    }

    // Whether the owner's next edit leaves every hidden link one, but for those it would break
    // in a text the guest was served too.
    pub fn passes(&self) -> bool {
        let until = Instant::now() + MAX_TIME;
        let Some(mut broken) = self.broken(&self.texts, until) else {
            return false;
        };
        broken.retain(|link, count| *count > self.hidden[link]);
        for known in &self.known {
            if broken.is_empty() {
                break;
            }
            let Some(before) = self.broken(&forms(known), until) else {
                return false;
            };
            broken.retain(|link, count| *count > before.get(link).copied().unwrap_or(0));
        }
        broken.is_empty()
    }

    // How many of each hidden link the editor would break, at most, in one of `texts`; `None`
    // when that isn't known by `until`.
    fn broken(&self, texts: &[String], until: Instant) -> Option<HashMap<String, usize>> {
        let mut broken: HashMap<String, usize> = HashMap::new();
        for text in texts {
            for (link, count) in self.lost(text, until)? {
                let most = broken.entry(link).or_default();
                *most = count.max(*most);
            }
        }
        Some(broken)
    }

    // How many of each hidden link are none any more, at most, over a few rewrites of `text` and
    // one with its paragraphs made into list items, which reads the lines in them anew.
    fn lost(&self, text: &str, until: Instant) -> Option<HashMap<String, usize>> {
        let mut links = note_links(text);
        links.retain(|link, _| self.hidden.contains_key(link));
        let mut lost: HashMap<String, usize> = HashMap::new();
        if links.is_empty() {
            return Some(lost);
        }
        let envelope = Envelope::split(text);
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        let mut count = |held: HashMap<String, usize>| {
            for (link, needed) in &links {
                let left = held.get(link).copied().unwrap_or(0);
                if left < *needed {
                    let most = lost.entry(link.clone()).or_default();
                    *most = (needed - left).max(*most);
                }
            }
        };
        let seen = |body: &str| note_links(&format!("{frontmatter}{body}"));
        let mut body = envelope.body.to_owned();
        for pass in 0..MAX_REWRITES {
            if Instant::now() > until {
                return None;
            }
            let document = md_codec::parse(&body);
            count(links_of(&document));
            let written = md_codec::serialize(&document);
            count(seen(&written));
            if pass == 0 {
                let listed = md_codec::serialize(&in_lists(document));
                count(links_of(&md_codec::parse(&listed)));
                count(seen(&listed));
            }
            if written == body {
                break;
            }
            body = written;
        }
        Some(lost)
    }
}

// The note of `text` as it is, then once its comments are settled.
fn forms(text: &str) -> Vec<String> {
    [vec![note_text(text).to_owned()], settled(text)].concat()
}

fn links_of(document: &Document) -> HashMap<String, usize> {
    let mut held = HashMap::new();
    for link in document.links() {
        *held.entry(link_key(&link)).or_default() += 1;
    }
    held
}

// `document` with each paragraph not in another block made a list item.
fn in_lists(document: Document) -> Document {
    let listed = |node: Node| match node.kind {
        NodeKind::Paragraph { .. } => {
            let item = NodeKind::ListItem {
                content: Some(vec![node]),
            };
            Node::from(NodeKind::BulletList {
                content: Some(vec![Node::from(item)]),
            })
        }
        _ => node,
    };
    Document {
        content: document.content.into_iter().map(listed).collect(),
    }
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

    // `work` by a guest as the server does it: again once its links are checked.
    pub(crate) fn checked<T>(
        vault: &mut Vault,
        work: impl Fn(&mut Vault) -> Result<T>,
    ) -> Result<T> {
        match work(vault) {
            Err(VaultError::LinksUnchecked(check)) if check.passes() => {
                vault.links_passed(check.id());
                work(vault)
            }
            Err(VaultError::LinksUnchecked(_)) => Err(LinkCheck::refusal("")),
            done => done,
        }
    }

    // Whether a guest served `served` may store what they send with `LINK` in the place of its
    // hidden link.
    fn may_store(served: &str, sent: &str) -> bool {
        let (scope, none) = (ShareScope::new("work/acme.md"), HashMap::new());
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        let seen = view.project(served);
        let at = seen.find("[[?").unwrap();
        let end = at + seen[at..].find("]]").unwrap() + 2;
        let sent = sent.replace("LINK", &seen[at..end]);
        let stored = view.unproject(&sent, &[served]);
        match LinkCheck::of(&view, "acme.md", &sent, &stored, &[served]) {
            Ok(check) => check.is_none_or(|check| check.passes()),
            Err(_) => false,
        }
    }

    const PAGE: &str = "See [[hr/pay#May|the pay]] for it.\n";

    #[test]
    fn a_hidden_link_the_editor_would_spell_out_is_refused() {
        for sent in [
            "See https://example.com/LINK for it.\n",
            "See www.example.com/LINK for it.\n",
            "1. ````\n  LINK\n",
            "a\n\n    ```\n    LINK\n",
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
        let view = Projection {
            scope: &scope,
            key: b"k",
            attachments: &none,
        };
        let (aliased, escaped) = ("[[hr/pay#May|the pay]]", "[[hr/pay#May\\|the pay]]");
        for place in [
            table,
            "> | a | b |\n> | :-- | --: |\n> | LINK | x |\n",
            "- a\n  | LINK |\n  | --- |\n",
        ] {
            let served = format!("{aliased}\n\nEnd.\n");
            let sent = place.replace("LINK", &format!("[[{}]]", view.token("hr/pay", false)));
            let inside = view.unproject(&sent, &[&served]);
            assert_eq!(inside, place.replace("LINK", escaped));
            let sent = view.project(&served);
            assert_eq!(view.unproject(&sent, &[&inside]), served);
        }
        // Not a table.
        let sent = format!("| [[{}]] |\n", view.token("hr/pay", false));
        let stored = view.unproject(&sent, &[&format!("{aliased}\n")]);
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
    fn a_name_the_guest_typed_is_theirs() {
        assert!(may_store("[[hr/pay]]\n", "https://a.b/[[hr/pay]]\n"));
    }
}
