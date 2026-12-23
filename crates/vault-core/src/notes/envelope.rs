use std::borrow::Cow;

use serde_norway::{Mapping, Value};

use crate::error::{Result, VaultError};
use crate::notes::path::VaultPath;
use crate::notes::yaml::{MAX_BYTES, read_yaml};

const FENCE: &str = "---";
const RULE: &str = "***";
pub(crate) const REVIEW_START: &str = "<!-- cortex-review:start -->";
pub(crate) const REVIEW_END: &str = "<!-- cortex-review:end -->";
// A shared page's stable id (docs/01 §2): hidden from views, never copied to a new page.
pub(crate) const PAGE_ID_KEY: &str = "id";
// What agents may do to a page (docs/01 §2).
pub(crate) const WRITE_POLICY_KEY: &str = "write_policy";
// Keys only a page's own members set.
const MEMBER_KEYS: [&str; 2] = [PAGE_ID_KEY, WRITE_POLICY_KEY];
// Far more than unreadable frontmatter has entries for one key.
const MAX_ENTRY_READS: usize = 1000;

// A note split into frontmatter, body, and trailing review block.
// Concatenating the three raw slices reproduces the file byte-for-byte.
#[derive(Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub frontmatter: Option<&'a str>,
    pub body: &'a str,
    pub review: Option<&'a str>,
}

impl<'a> Envelope<'a> {
    pub fn split(text: &'a str) -> Self {
        let (frontmatter, rest) = match frontmatter_len(text) {
            Some(len) => (Some(&text[..len]), &text[len..]),
            None => (None, text),
        };
        let (body, review) = match review_start(rest) {
            Some(start) => (&rest[..start], Some(&rest[start..])),
            None => (rest, None),
        };
        Self {
            frontmatter,
            body,
            review,
        }
    }

    // YAML between the fences, without them.
    pub fn frontmatter_yaml(&self) -> Option<&'a str> {
        let block = self.frontmatter?;
        let inner = block.strip_prefix(FENCE)?;
        let inner = inner
            .trim_start_matches([' ', '\t', '\r'])
            .strip_prefix('\n')?;
        let close = inner.rfind(FENCE)?;
        Some(&inner[..close])
    }

    // Parsed frontmatter keys; `None` when absent or not a YAML mapping.
    pub fn frontmatter_map(&self) -> Option<Mapping> {
        read_yaml(self.frontmatter_yaml()?).ok()
    }

    // The page id in the frontmatter, `map` once parsed.
    pub(crate) fn page_id(&self, map: Option<&Mapping>) -> Option<String> {
        self.value(map, PAGE_ID_KEY)?.as_str().map(str::to_owned)
    }

    // The value of top-level `key`, `map` once parsed. While the rest isn't YAML, as when half
    // typed, the first entry giving it as text still counts, so the page's links keep working.
    fn value(&self, map: Option<&Mapping>, key: &str) -> Option<Value> {
        if let Some(map) = map {
            return map.get(key).cloned();
        }
        let mut reader = EntryReader::new(key);
        let mut given = entries(self.frontmatter_yaml()?)
            .filter_map(|entry| reader.value(entry))
            .filter(|value| !value.is_null())
            .peekable();
        let first = given.peek().cloned();
        given.find(Value::is_string).or(first)
    }

    // The 1-based line of the file the body starts on.
    pub fn body_line(&self) -> usize {
        self.frontmatter
            .map_or(0, |block| block.matches('\n').count())
            + 1
    }

    pub fn assemble(&self) -> String {
        [
            self.frontmatter.unwrap_or_default(),
            self.body,
            self.review.unwrap_or_default(),
        ]
        .concat()
    }

    // No frontmatter was found, yet the body opens with a fence (a leading BOM or no closing
    // fence). Adding properties would put a second block above it, so they stay read-only.
    pub fn has_unreadable_frontmatter(&self) -> bool {
        let first_line = self.body.trim_start_matches('\u{feff}').lines().next();
        let fenced = first_line.is_some_and(|line| line.trim_end() == FENCE);
        self.frontmatter.is_none_or(str::is_empty) && fenced
    }
}

pub(crate) fn frontmatter_str<'m>(map: &'m Mapping, key: &str) -> Option<&'m str> {
    map.get(key).and_then(Value::as_str)
}

// Sets (`Some`) or removes (`None`) top-level keys of a frontmatter block, fences included:
// - Only the edited keys' lines change, so comments and other keys keep their layout.
// - An empty block gains fences; removing every key leaves an empty block.
// - The result is re-parsed, and anything but the requested change is refused.
pub fn edit_frontmatter(block: &str, edits: &[(&str, Option<Value>)]) -> Result<String> {
    let invalid = || VaultError::FrontmatterInvalid;
    // An edit keeps the block's line ending, so a CRLF note stays CRLF.
    let eol = if block
        .split('\n')
        .next()
        .is_some_and(|line| line.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    };
    let (mut lines, mut expected): (Vec<String>, Mapping) = if block.is_empty() {
        (Vec::new(), Mapping::new())
    } else {
        let envelope = Envelope::split(block);
        if envelope.frontmatter != Some(block) {
            return Err(invalid());
        }
        let yaml = envelope.frontmatter_yaml().ok_or_else(invalid)?;
        let map = match read_yaml::<Option<Mapping>>(yaml) {
            Ok(map) => map.unwrap_or_default(),
            Err(_) => return Err(invalid()),
        };
        (yaml.lines().map(str::to_owned).collect(), map)
    };
    for (key, value) in edits {
        let rendered = match value {
            Some(value) => {
                expected.insert(Value::from(*key), value.clone());
                let mut entry = Mapping::new();
                entry.insert(Value::from(*key), value.clone());
                let rendered = serde_norway::to_string(&entry).map_err(|_| invalid())?;
                let quoted = value
                    .as_str()
                    .filter(|text| is_base_sixty(text))
                    .and_then(|text| {
                        let name = rendered.strip_suffix(&format!(" {text}\n"))?;
                        Some(format!("{name} '{text}'\n"))
                    });
                quoted.unwrap_or(rendered)
            }
            None => {
                expected.remove(*key);
                String::new()
            }
        };
        let rendered = rendered.lines().map(str::to_owned);
        match lines.iter().position(|line| is_key_line(line, key)) {
            Some(start) => {
                let end = (start + 1..lines.len())
                    .find(|&index| !continues_value(&lines[index]))
                    .unwrap_or(lines.len());
                lines.splice(start..end, rendered);
            }
            None => lines.extend(rendered),
        }
    }
    if lines.is_empty() {
        return Ok(String::new());
    }
    let edited = format!("{FENCE}{eol}{}{eol}{FENCE}{eol}", lines.join(eol));
    let parsed = Envelope::split(&edited).frontmatter_map();
    match parsed {
        Some(map) if map == expected => Ok(edited),
        _ => Err(invalid()),
    }
}

// The page id in a note's frontmatter (docs/01 §2, Page Id).
pub fn page_id(text: &str) -> Option<String> {
    let envelope = Envelope::split(text);
    envelope.page_id(envelope.frontmatter_map().as_ref())
}

// `text`, written from `served`, with the `---` of frontmatter `served` left open where the
// editor wrote that line as `***`, a rule. Not when that would close the frontmatter or change
// the keys only members set.
pub fn reopen_frontmatter(text: String, served: &str) -> String {
    let mut lines = text.splitn(2, '\n');
    if lines.next().map(str::trim_end) != Some(RULE) {
        return text;
    }
    let served = without_bom(served);
    let open = served.split_inclusive('\n').next().unwrap_or_default();
    let reopened = [open, lines.next().unwrap_or_default()].concat();
    let given = GivenKeys::of(&reopened);
    match given.left_open && given == GivenKeys::of(served) {
        true => reopened,
        false => text,
    }
}

// `text`, a guest's save of the page `stored`, with the keys only members set as `stored` has
// them; `text` itself when that is so already. In frontmatter `stored` left open they have no
// force, so where `text` closes it or changes them, its first `---` becomes a rule instead.
pub fn keep_member_keys(text: &str, stored: &str) -> String {
    let text = without_bom(text);
    let old = GivenKeys::of(stored);
    if old.left_open {
        let new = GivenKeys::of(text);
        return match new == old || new.values == [None, None] {
            true => text.to_owned(),
            false => text.replacen(FENCE, RULE, 1),
        };
    }
    let stored = Envelope::split(without_bom(stored));
    if Envelope::split(text).frontmatter == stored.frontmatter {
        return text.to_owned();
    }
    let map = stored.frontmatter_map();
    keep_keys(
        text,
        &MEMBER_KEYS.map(|key| (key, stored.value(map.as_ref(), key))),
    )
}

// Refuses `text`, a guest's version of the page `stored` at `path` as it would be stored, when
// it gives the keys only members set other values, or puts them in or out of force.
pub fn check_member_keys(path: &VaultPath, text: &str, stored: &str) -> Result<()> {
    let block = stored_frontmatter(text);
    let same = block.is_some() && block == stored_frontmatter(stored);
    if same || GivenKeys::of(text).may_replace(&GivenKeys::of(stored)) {
        return Ok(());
    }
    Err(VaultError::PathInvalid {
        path: path.as_str().to_owned(),
        reason: "only its owner can change a page's id or write policy",
    })
}

// The keys only members set, as a page gives them. A key left blank gives no value.
#[derive(PartialEq)]
struct GivenKeys {
    values: [Option<Value>; 2],
    // Then no key has force, and `values` are those a rule typed at the end would give it.
    left_open: bool,
}

impl GivenKeys {
    fn of(text: &str) -> Self {
        let mut text = Cow::Borrowed(without_bom(text));
        let left_open = Envelope::split(&text).has_unreadable_frontmatter();
        if left_open {
            text.to_mut().push_str(&format!("\n{FENCE}\n"));
        }
        let envelope = Envelope::split(&text);
        let map = envelope.frontmatter_map();
        let values = MEMBER_KEYS.map(|key| {
            envelope
                .value(map.as_ref(), key)
                .filter(|value| !value.is_null())
        });
        Self { values, left_open }
    }

    // Whether a guest may make a page with the keys `old` one with these.
    fn may_replace(&self, old: &Self) -> bool {
        self.values
            .iter()
            .zip(&old.values)
            .all(|(new, had)| match new {
                Some(_) => new == had && self.left_open == old.left_open,
                None => had.is_none() || old.left_open,
            })
    }
}

// The frontmatter block `text` has once stored.
pub(crate) fn stored_frontmatter(text: &str) -> Option<&str> {
    Envelope::split(without_bom(text)).frontmatter
}

// `text` as the writer keeps it: without a byte order mark, which hides the frontmatter.
fn without_bom(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

// `text` with each key of `kept` at its value, or without it, whatever the frontmatter gives
// and however it is written; `text` itself when that is so already.
// - The other keys keep their values. Where the lines can't be told apart, as in `{…}`, the
//   frontmatter is written anew.
// - Frontmatter that isn't YAML stays as it is but for the kept keys' own lines.
// - Without frontmatter, a block holding only the kept keys goes on top.
fn keep_keys(text: &str, kept: &[(&str, Option<Value>)]) -> String {
    let text = without_bom(text);
    let envelope = Envelope::split(text);
    let Some((block, yaml)) = envelope.frontmatter.zip(envelope.frontmatter_yaml()) else {
        return edit_frontmatter("", kept).unwrap_or_default() + text;
    };
    let mut map = envelope.frontmatter_map();
    let same = kept
        .iter()
        .all(|(key, value)| envelope.value(map.as_ref(), key) == *value);
    if same && map.is_some() {
        return text.to_owned();
    }
    let (others, given) = without_entries(yaml, kept);
    if same && given.iter().all(|count| *count <= 1) {
        return text.to_owned();
    }
    if let Some(map) = &mut map {
        for (key, value) in kept {
            match value {
                Some(value) => map.insert((*key).into(), value.clone()),
                None => map.remove(*key),
            };
        }
    }
    let open = block.split_inclusive('\n').next().unwrap_or_default();
    let close = &block[open.len() + yaml.len()..];
    let fits = |edited: &String| {
        let read = Envelope::split(edited).frontmatter_map();
        map.as_ref()
            .is_none_or(|map| read.unwrap_or_default() == *map)
    };
    let edited = map
        .as_ref()
        .and_then(|_| edit_frontmatter(block, kept).ok())
        .or_else(|| edit_frontmatter(&format!("{open}{others}{close}"), kept).ok())
        .filter(fits)
        .or_else(|| {
            let yaml = serde_norway::to_string(map.as_ref()?).ok()?;
            Some(format!("{open}{yaml}{close}"))
        });
    let rest = &text[block.len()..];
    if let Some(edited) = edited {
        return with_frontmatter(&edited, rest);
    }
    // Written as JSON, each value stays on its key's line.
    let lines: String = kept
        .iter()
        .filter_map(|(key, value)| {
            let value = serde_json::to_string(value.as_ref()?).ok()?;
            Some(format!("{key}: {value}\n"))
        })
        .collect();
    let edited = format!("{open}{lines}{others}{close}{rest}");
    match Envelope::split(&edited).frontmatter_map() {
        // Without the entries it repeated, the frontmatter reads, and may give other values.
        Some(_) => keep_keys(&edited, kept),
        None => edited,
    }
}

// `rest` of a note below its edited frontmatter `block`. With no block left, an empty one keeps
// a second one below from becoming the frontmatter.
pub fn with_frontmatter(block: &str, rest: &str) -> String {
    let below = without_bom(rest).split_inclusive('\n').next();
    match block.is_empty() && below.is_some_and(is_fence) {
        true => format!("{FENCE}\n{FENCE}\n{rest}"),
        false => [block, rest].concat(),
    }
}

// `yaml` without the top-level entries that only give a key of `kept`, quoted keys included,
// and how many each key had.
fn without_entries(yaml: &str, kept: &[(&str, Option<Value>)]) -> (String, Vec<usize>) {
    let mut others = String::with_capacity(yaml.len());
    let mut given = vec![0; kept.len()];
    let mut readers: Vec<_> = kept.iter().map(|(key, _)| EntryReader::new(key)).collect();
    for entry in entries(yaml) {
        match readers.iter_mut().position(|key| key.gives_only(entry)) {
            Some(index) => given[index] += 1,
            None => others.push_str(entry),
        }
    }
    (others, given)
}

// The top-level entries of `yaml`, each with the lines its value goes on over.
fn entries(yaml: &str) -> impl Iterator<Item = &str> {
    let mut lines = yaml.split_inclusive('\n').peekable();
    let mut end = 0;
    std::iter::from_fn(move || {
        let start = end;
        end += lines.next()?.len();
        while let Some(more) = lines.next_if(|line| continues_value(line.trim_end())) {
            end += more.len();
        }
        Some(&yaml[start..end])
    })
}

// Reads the entries of one frontmatter that may give `key`. Each is parsed on its own, so past
// `MAX_ENTRY_READS` of them, or `MAX_BYTES` in all, the rest count as giving no value.
struct EntryReader<'k> {
    key: &'k str,
    reads: usize,
    bytes: usize,
}

impl<'k> EntryReader<'k> {
    fn new(key: &'k str) -> Self {
        Self {
            key,
            reads: MAX_ENTRY_READS,
            bytes: MAX_BYTES,
        }
    }

    // Whether `entry` gives the key and no other, readable or not.
    fn gives_only(&mut self, entry: &str) -> bool {
        let first = entry.lines().next().unwrap_or_default();
        is_key_line(first, self.key) || self.value(entry).is_some()
    }

    // The value `entry` gives the key, when it gives no other. A plain key's first line is enough.
    fn value(&mut self, entry: &str) -> Option<Value> {
        // Written out or, between double quotes, with escapes.
        if !entry.contains(self.key) && !entry.contains('\\') {
            return None;
        }
        // A plain key is the first thing in its entry, comments and document marks aside.
        let start = entry.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        let marks = ['?', '{', '"', '\'', '!', '&', '#', '-'];
        if !start.starts_with(self.key) && !start.starts_with(marks) {
            return None;
        }
        let key = self.key;
        let first = entry.lines().next().filter(|line| is_key_line(line, key));
        self.read(entry).or_else(|| self.read(first?))
    }

    fn read(&mut self, yaml: &str) -> Option<Value> {
        self.reads = self.reads.checked_sub(1)?;
        self.bytes = self.bytes.checked_sub(yaml.len())?;
        let mut map: Mapping = read_yaml(yaml).ok()?;
        map.remove(self.key).filter(|_| map.is_empty())
    }
}

// `text` with its page id set to `id`.
pub(crate) fn with_page_id(text: &str, id: &str) -> Result<String> {
    let envelope = Envelope::split(text);
    let block = envelope.frontmatter.unwrap_or_default();
    let edited = edit_frontmatter(block, &[(PAGE_ID_KEY, Some(Value::from(id)))])?;
    Ok(format!(
        "{edited}{}{}",
        envelope.body,
        envelope.review.unwrap_or_default()
    ))
}

// `text` with page id `id`, or none, whatever id its frontmatter gives.
pub(crate) fn keep_page_id(text: &str, id: Option<&str>) -> String {
    keep_keys(text, &[(PAGE_ID_KEY, id.map(Value::from))])
}

// `text` without a page id, for a copy.
pub(crate) fn without_page_id(text: &str) -> String {
    match page_id(text) {
        Some(_) => keep_page_id(text, None),
        None => text.to_owned(),
    }
}

// Digits joined by colons (`17:00`), which YAML 1.1 readers such as PyYAML take, unquoted,
// as a base-60 number.
fn is_base_sixty(text: &str) -> bool {
    text.contains(':')
        && text
            .split(':')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

// `key:` at the start of a line, followed by a space, a tab, or nothing.
fn is_key_line(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .and_then(|rest| rest.strip_prefix(':'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

// Indented lines, block-sequence items and the value of a `? key` belong to the key above them.
fn continues_value(line: &str) -> bool {
    line.starts_with([' ', '\t'])
        || ["-", ":"].contains(&line)
        || line.starts_with("- ")
        || line.starts_with(": ")
}

// Length of the leading `---` block, including the closing fence's line break.
fn frontmatter_len(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    if !is_fence(lines.next()?) {
        return None;
    }
    let mut offset = text.find('\n')? + 1;
    for line in lines {
        offset += line.len();
        if is_fence(line) {
            return Some(offset);
        }
    }
    None
}

// `---` alone on a line; trailing spaces and tabs are allowed, as YAML tools allow them.
fn is_fence(line: &str) -> bool {
    line.trim_end_matches([' ', '\t', '\r', '\n']) == FENCE
}

// Start of a review block that begins a line and runs to the end of the file.
fn review_start(text: &str) -> Option<usize> {
    let start = text.rfind(REVIEW_START)?;
    let at_line_start = start == 0 || text[..start].ends_with('\n');
    let end = text[start..].find(REVIEW_END)? + start + REVIEW_END.len();
    let closes_file = text[end..].trim().is_empty();
    (at_line_start && closes_file).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntitle: Draft\nwrite_policy: review_only\n---\n# Draft\n\nBody text.\n\n<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n";

    #[test]
    fn splits_all_three_parts() {
        let envelope = Envelope::split(NOTE);
        assert_eq!(
            envelope.frontmatter,
            Some("---\ntitle: Draft\nwrite_policy: review_only\n---\n"),
        );
        assert_eq!(envelope.body, "# Draft\n\nBody text.\n\n");
        assert_eq!(
            envelope.review,
            Some("<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n"),
        );
        assert_eq!(
            envelope.frontmatter_yaml(),
            Some("title: Draft\nwrite_policy: review_only\n"),
        );
    }

    #[test]
    fn reassembles_byte_for_byte() {
        for text in [
            NOTE,
            "",
            "Just a body.\n",
            "---\nunclosed: frontmatter\n",
            "---\n---\nEmpty frontmatter.\n",
            "---\r\ntitle: CRLF\r\n---\r\nBody\r\n",
            "Body mentions <!-- cortex-review:start --> mid-line.\n<!-- cortex-review:end -->\n",
        ] {
            assert_eq!(Envelope::split(text).assemble(), text);
        }
    }

    #[test]
    fn a_fence_outside_frontmatter_is_unreadable_frontmatter() {
        let cases = [
            ("---\ntitle: T\n---\nBody\n", false),
            ("Body\n---\n", false),
            ("", false),
            ("\u{feff}---\ntitle: T\n---\nBody\n", true),
            ("---\ntitle: never closed\n", true),
        ];
        for (text, unreadable) in cases {
            let envelope = Envelope::split(text);
            assert_eq!(
                envelope.has_unreadable_frontmatter(),
                unreadable,
                "{text:?}"
            );
        }
    }

    #[test]
    fn plain_body_has_no_frontmatter_or_review() {
        let envelope = Envelope::split("No frontmatter here.\n---\nnot: yaml\n---\n");
        assert_eq!(envelope.frontmatter, None);
        assert_eq!(envelope.review, None);
    }

    fn set(key: &'static str, value: &str) -> (&'static str, Option<Value>) {
        (key, Some(Value::from(value)))
    }

    #[test]
    fn edit_replaces_one_key_and_keeps_every_other_line() {
        let block = "---\n# Keep me\ntitle: Draft   # old\nstatus: active\n---\n";
        let edited = edit_frontmatter(block, &[set("title", "Final")]).unwrap();
        assert_eq!(
            edited,
            "---\n# Keep me\ntitle: Final\nstatus: active\n---\n"
        );
    }

    #[test]
    fn edit_appends_a_missing_key() {
        let edited = edit_frontmatter("---\ntitle: T\n---\n", &[set("status", "done")]).unwrap();
        assert_eq!(edited, "---\ntitle: T\nstatus: done\n---\n");
    }

    #[test]
    fn edit_replaces_a_multi_line_value_whole() {
        let block = "---\ntags:\n- a\n- b\ntitle: T\n---\n";
        let tags = Value::Sequence(vec![Value::from("c")]);
        let edited = edit_frontmatter(block, &[("tags", Some(tags))]).unwrap();
        assert_eq!(edited, "---\ntags:\n- c\ntitle: T\n---\n");

        let removed = edit_frontmatter(block, &[("tags", None)]).unwrap();
        assert_eq!(removed, "---\ntitle: T\n---\n");
    }

    #[test]
    fn edit_creates_and_empties_the_block() {
        let created = edit_frontmatter("", &[set("title", "New")]).unwrap();
        assert_eq!(created, "---\ntitle: New\n---\n");
        assert_eq!(edit_frontmatter(&created, &[("title", None)]).unwrap(), "");
    }

    #[test]
    fn edit_quotes_values_that_would_read_as_other_types() {
        for value in ["yes", "1.5", "a: b", "#hash", ""] {
            let edited = edit_frontmatter("---\ntitle: T\n---\n", &[set("title", value)]).unwrap();
            let map = Envelope::split(&edited).frontmatter_map().unwrap();
            assert_eq!(frontmatter_str(&map, "title"), Some(value), "{edited}");
        }
    }

    #[test]
    fn edit_quotes_times_older_yaml_reads_as_numbers() {
        let edited = edit_frontmatter("", &[set("end_time", "17:00"), set("ratio", "1:2:30")]);
        assert_eq!(
            edited.unwrap(),
            "---\nend_time: '17:00'\nratio: '1:2:30'\n---\n"
        );
        for plain in ["9:3a", "1:2 x", "2026-12-14"] {
            let edited = edit_frontmatter("", &[set("time", plain)]).unwrap();
            assert!(!edited.contains('\''), "{edited}");
        }
    }

    #[test]
    fn edit_refuses_what_it_cannot_change_safely() {
        for block in [
            "---\ntitle: [unclosed\n---\n",
            "---\n- a list\n---\n",
            "title: T\n",
            // A quoted key is not matched by line, so editing it would duplicate it.
            "---\n\"title\": T\n---\n",
        ] {
            let result = edit_frontmatter(block, &[set("title", "X")]);
            assert!(
                matches!(result, Err(VaultError::FrontmatterInvalid)),
                "{block}"
            );
        }
    }

    #[test]
    fn fences_with_trailing_spaces_or_tabs_open_and_close_frontmatter() {
        for (text, block, yaml) in [
            (
                "---\ntitle: x\n--- \nbody",
                "---\ntitle: x\n--- \n",
                "title: x\n",
            ),
            (
                "---\t\ntitle: x\n---\t \nbody",
                "---\t\ntitle: x\n---\t \n",
                "title: x\n",
            ),
            (
                "--- \r\ntitle: x\r\n---  \r\nbody",
                "--- \r\ntitle: x\r\n---  \r\n",
                "title: x\r\n",
            ),
        ] {
            let envelope = Envelope::split(text);
            assert_eq!(envelope.frontmatter, Some(block), "{text:?}");
            assert_eq!(envelope.body, "body", "{text:?}");
            assert_eq!(envelope.frontmatter_yaml(), Some(yaml), "{text:?}");
            assert!(!envelope.has_unreadable_frontmatter(), "{text:?}");
            assert_eq!(envelope.assemble(), text);
        }
    }

    #[test]
    fn a_fence_with_other_text_after_it_is_not_a_fence() {
        for text in ["---x\ntitle: x\n---\nbody", "---\ntitle: x\n--- x\nbody\n"] {
            assert_eq!(Envelope::split(text).frontmatter, None, "{text:?}");
        }
    }

    #[test]
    fn crlf_frontmatter_is_read_and_edited_with_crlf() {
        let block = "---\r\ntags: [a]\r\n---\r\n";
        let envelope = Envelope::split("---\r\ntags: [a]\r\n---\r\nbody\r\n");
        assert_eq!(envelope.frontmatter, Some(block));
        let map = envelope.frontmatter_map().unwrap();
        assert_eq!(
            map.get("tags"),
            Some(&Value::Sequence(vec![Value::from("a")]))
        );

        let edited = edit_frontmatter(block, &[set("title", "X")]).unwrap();
        assert_eq!(edited, "---\r\ntags: [a]\r\ntitle: X\r\n---\r\n");
        let removed = edit_frontmatter(block, &[("tags", None), set("title", "X")]).unwrap();
        assert_eq!(removed, "---\r\ntitle: X\r\n---\r\n");
    }

    #[test]
    fn edit_rewrites_a_fence_with_trailing_spaces_plainly() {
        let edited = edit_frontmatter("--- \ntitle: T\n---\t\n", &[set("status", "done")]);
        assert_eq!(edited.unwrap(), "---\ntitle: T\nstatus: done\n---\n");
    }

    #[test]
    fn review_block_must_end_the_file() {
        let text = "<!-- cortex-review:start -->\n<!-- cortex-review:end -->\nMore body.\n";
        assert_eq!(Envelope::split(text).review, None);
    }

    #[test]
    fn a_kept_id_leaves_other_lines_as_they_are() {
        for (text, kept) in [
            // One already there stays where it is, whatever else can't be read.
            (
                "---\ntitle: [x\nid: abc\n---\nBody\n",
                "---\ntitle: [x\nid: abc\n---\nBody\n",
            ),
            (
                "---\n# Note\nid: z\ntags:\n- a\n---\nBody\n",
                "---\n# Note\nid: abc\ntags:\n- a\n---\nBody\n",
            ),
            (
                "---\r\nid: z\r\ntitle: x\r\n---\r\nBody\r\n",
                "---\r\nid: abc\r\ntitle: x\r\n---\r\nBody\r\n",
            ),
            (
                "---\nID: z\n'id': z\n\"id\": z\n---\n",
                "---\nID: z\nid: abc\n---\n",
            ),
            (
                "---\ntitle: \"x\nid: z\n---\n",
                "---\nid: \"abc\"\ntitle: \"x\n---\n",
            ),
            ("Body\n", "---\nid: abc\n---\nBody\n"),
        ] {
            let edited = keep_page_id(text, Some("abc"));
            assert_eq!(edited, kept);
            assert_eq!(page_id(&edited).as_deref(), Some("abc"), "{text}");
        }
    }

    #[test]
    fn a_copy_takes_no_id_from_unreadable_frontmatter() {
        for (text, copy) in [
            (
                "---\nid: abc\ntitle: [x\n---\nBody\n",
                "---\ntitle: [x\n---\nBody\n",
            ),
            ("---\nid: abc\n---\nBody\n", "Body\n"),
            ("---\n{id: abc}\n---\nBody\n", "Body\n"),
            (
                "---\nid: abc\n{id: z, title: x}\n---\n",
                "---\ntitle: x\n---\n",
            ),
            ("---\ntitle: x\n---\n", "---\ntitle: x\n---\n"),
            (
                "---\nid: abc\n---\n---\nid: z\n---\nBody\n",
                "---\n---\n---\nid: z\n---\nBody\n",
            ),
        ] {
            assert_eq!(without_page_id(text), copy);
        }
    }

    #[test]
    fn a_guests_text_that_changes_a_member_key_is_refused() {
        let path = VaultPath::parse("a.md").unwrap();
        let keys = "id: aaaaaaaaaaaa\nwrite_policy: hybrid\n";
        let own = format!("---\n{keys}---\nText.\n");
        let closed = LEFT_OPEN.replace("Text", "---\nText");
        let deep = "x: [[[\n".repeat(5_000);
        for (text, stored, allowed) in [
            (own.clone(), own.as_str(), true),
            (format!("---\ntitle: T\n{keys}---\nOther.\n"), &own, true),
            (own.replace("hybrid", "agent_managed"), &own, false),
            (own.replace("aaaaaaaaaaaa", "bbbbbbbbbbbb"), &own, false),
            ("Text.\n".to_owned(), &own, false),
            (own.clone(), "Text.\n", false),
            // The writer drops the byte order mark.
            (format!("\u{feff}{own}"), "Text.\n", false),
            // A rule typed below would close it.
            (format!("---\n{keys}Text.\n"), "Text.\n", false),
            (own.clone(), LEFT_OPEN, false),
            (LEFT_OPEN.to_owned(), &closed, false),
            (closed.clone(), LEFT_OPEN, false),
            // Keys in the page's words are only words.
            (format!("Text.\n---\n{keys}---\n"), "Text.\n", true),
            // Too large or nested to read.
            (format!("---\n{keys}{deep}---\nText.\n"), &own, true),
            (format!("---\n{deep}{keys}---\nText.\n"), "Text.\n", false),
            (format!("---\n{deep}---\nText.\n"), &own, false),
            (format!("---\nid:\n{deep}---\nText.\n"), "Text.\n", true),
        ] {
            let result = check_member_keys(&path, &text, stored);
            let start: String = text.chars().take(80).collect();
            assert_eq!(result.is_ok(), allowed, "{start:?}");
        }
    }

    const LEFT_OPEN: &str = "---\nwrite_policy: hybrid\n\nText.\n";

    #[test]
    fn frontmatter_left_open_is_reopened_when_that_changes_no_key() {
        // The editor puts each line in a paragraph of its own.
        for (text, reopened) in [
            (
                "***\n\nwrite_policy: hybrid\n\nMore text.\n",
                Some("---\n\nwrite_policy: hybrid\n\nMore text.\n"),
            ),
            ("***\n\nText.\n", None),
            ("***\n\nwrite_policy: agent_managed\n", None),
            ("***\n\nwrite_policy: hybrid\nid: aaaaaaaaaaaa\n", None),
            ("***\n\nwrite_policy: hybrid\n\n---\n\nText.\n", None),
            ("Text.\n", None),
        ] {
            let read = reopen_frontmatter(text.to_owned(), LEFT_OPEN);
            assert_eq!(read, reopened.unwrap_or(text));
        }
        let rule = "***\n\nText.\n";
        for served in ["", "***\n\nText.\n", "---\ntitle: T\n---\nText.\n"] {
            assert_eq!(reopen_frontmatter(rule.to_owned(), served), rule);
        }
    }

    #[test]
    fn a_guest_never_puts_a_key_of_frontmatter_left_open_in_force() {
        for (text, kept) in [
            (LEFT_OPEN, LEFT_OPEN),
            (
                "---\nwrite_policy: hybrid\n---\nText.\n",
                "***\nwrite_policy: hybrid\n---\nText.\n",
            ),
            (
                "---\nwrite_policy: agent_managed\n\nText.\n",
                "***\nwrite_policy: agent_managed\n\nText.\n",
            ),
            ("write_policy: hybrid\n", "write_policy: hybrid\n"),
            ("---\ntitle: T\n---\nText.\n", "---\ntitle: T\n---\nText.\n"),
        ] {
            assert_eq!(keep_member_keys(text, LEFT_OPEN), kept);
            let path = VaultPath::parse("a.md").unwrap();
            assert!(check_member_keys(&path, kept, LEFT_OPEN).is_ok(), "{kept}");
        }
    }

    #[test]
    fn checking_a_long_page_left_open_stays_quick() {
        let path = VaultPath::parse("a.md").unwrap();
        let text = format!("---\n{}", "id: 'a\n".repeat(150_000));
        let started = std::time::Instant::now();
        let _ = check_member_keys(&path, &text, "Text.\n");
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn removing_the_last_property_never_opens_a_block_below() {
        assert_eq!(
            with_frontmatter("", "---\nid: b\n---\n"),
            "---\n---\n---\nid: b\n---\n"
        );
        assert_eq!(with_frontmatter("", "Text.\n---\n"), "Text.\n---\n");
    }

    #[test]
    fn a_key_written_with_a_question_mark_goes_whole() {
        let text = "---\n? id\n: bbbbbbbbbbbb\ntitle: [T\n---\n";
        assert_eq!(keep_member_keys(text, "Text.\n"), "---\ntitle: [T\n---\n");
    }

    #[test]
    fn keeping_the_id_of_long_frontmatter_stays_quick() {
        let started = std::time::Instant::now();
        for line in [
            "id: z\n",
            "\"id\": z\n",
            "a: b: c\n",
            "- x\n",
            "x: [[[\n",
            "? id: [[[\n",
        ] {
            let text = format!("---\n{}---\nBody\n", line.repeat(50_000));
            let kept = keep_page_id(&text, Some("abc"));
            assert_eq!(page_id(&kept).as_deref(), Some("abc"));
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }
}
