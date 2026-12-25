// Searches remembered over one inline source, so a long line stays linear: rules that look
// for something far ahead would otherwise read the rest of the line at every delimiter.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::link::{Links, backtick_runs};
use super::rules::MAIL_ADDRESS_END;
use crate::js;

// The next match of a search at or after a position in one inline source.
// Positions only grow while a line is lexed, so a remembered match at or past the
// position, or a remembered miss, still holds and each line is scanned about once.
#[derive(Default)]
pub(crate) struct NextMatch {
    from: usize,
    found: Option<Option<usize>>,
}

impl NextMatch {
    pub(super) fn next_by(
        &mut self,
        src: &str,
        from: usize,
        search: impl Fn(&str, usize) -> Option<usize>,
    ) -> Option<usize> {
        if let Some(found) = self.found
            && self.from <= from
            && found.is_none_or(|index| index >= from)
        {
            return found;
        }
        let found = search(src, from);
        self.from = from;
        self.found = Some(found);
        found
    }

    pub(crate) fn next(&mut self, src: &str, from: usize, chars: &[char]) -> Option<usize> {
        self.next_by(src, from, |src, from| {
            src.get(from..)?.find(chars).map(|index| from + index)
        })
    }

    fn next_str(&mut self, src: &str, from: usize, needle: &str) -> Option<usize> {
        self.next_by(src, from, |src, from| {
            src.get(from..)?.find(needle).map(|index| from + index)
        })
    }

    // Where the characters `takes` accepts end.
    pub(super) fn end_of(&mut self, src: &str, from: usize, takes: impl Fn(char) -> bool) -> usize {
        self.next_by(src, from, |src, from| {
            let rest = &src[from..];
            Some(from + rest.find(|c| !takes(c)).unwrap_or(rest.len()))
        })
        .unwrap_or(src.len())
    }
}

// The last `)` before an end, remembered while the end stays the same.
#[derive(Default)]
pub(super) struct LastClose(Option<(Range<usize>, Option<usize>)>);

impl LastClose {
    pub(super) fn between(&mut self, src: &str, start: usize, end: usize) -> Option<usize> {
        let known = self.0.take();
        let (range, last) = known
            .filter(|(range, _)| range.end == end && range.start <= start)
            .unwrap_or_else(|| {
                let last = src[start..end].rfind(')').map(|index| start + index);
                (start..end, last)
            });
        self.0 = Some((range, last));
        last.filter(|last| *last >= start)
    }
}

// Backtick runs of one source: where each starts, by length.
pub(super) struct CodeRuns(HashMap<usize, Vec<usize>>);

impl CodeRuns {
    pub(super) fn new(src: &str) -> Self {
        let mut starts: HashMap<usize, Vec<usize>> = HashMap::new();
        for run in backtick_runs(src) {
            starts.entry(run.len()).or_default().push(run.start);
        }
        Self(starts)
    }

    // The content of the code span that opens at `at`: up to the next run as long as its own.
    pub(super) fn content(&self, src: &str, at: usize) -> Option<Range<usize>> {
        let length = backticks(&src[at..]);
        let start = at + length;
        let closers = self.0.get(&length)?;
        let next = closers.partition_point(|closer| *closer <= start);
        closers.get(next).map(|end| start..*end)
    }
}

pub(super) fn backticks(src: &str) -> usize {
    src.len() - src.trim_start_matches('`').len()
}

#[derive(Default)]
struct UrlSearches {
    end: NextMatch,
    open: NextMatch,
    name_end: NextMatch,
    // Where a name before an `@` last ended, and whether an address went on there.
    name_ends_address: Option<(usize, bool)>,
    last_close: LastClose,
}

#[derive(Default)]
struct TextSearches {
    at_sign: NextMatch,
    email_end: NextMatch,
    space_end: NextMatch,
}

// Remembered searches over one `inline_tokens` source.
pub(super) struct Ahead<'s> {
    pub src: &'s str,
    pub extension_starts: [NextMatch; 4],
    pub target_stop: NextMatch,
    pub alias_stop: NextMatch,
    mark_close: NextMatch,
    // Where a search for `</u>` that found none looked.
    pub no_underline_end: HashSet<usize>,
    code_runs: Option<CodeRuns>,
    delimiter_ends: [NextMatch; 3],
    tag_ends: [NextMatch; 4],
    trimmed_end: Option<usize>,
    links: Option<Links<'s>>,
    url: UrlSearches,
    text: TextSearches,
}

impl<'s> Ahead<'s> {
    // Boxed, so that nested text takes little stack.
    #[inline(never)]
    pub(super) fn boxed(src: &'s str) -> Box<Self> {
        Box::new(Self {
            src,
            extension_starts: Default::default(),
            target_stop: NextMatch::default(),
            alias_stop: NextMatch::default(),
            mark_close: NextMatch::default(),
            no_underline_end: HashSet::new(),
            code_runs: None,
            delimiter_ends: Default::default(),
            tag_ends: Default::default(),
            trimmed_end: None,
            links: None,
            url: UrlSearches::default(),
            text: TextSearches::default(),
        })
    }

    // Byte offset of `rest`, a suffix of the source.
    pub(super) fn offset_of(&self, rest: &str) -> usize {
        self.src.len() - rest.len()
    }

    // Whether a comment's highlight that opens at `at` can end.
    pub(super) fn has_mark_close(&mut self, at: usize) -> bool {
        self.mark_close.next_str(self.src, at, "</mark>").is_some()
    }

    // Content of the code span opening at `at`, marked's `codespan` rule.
    pub(super) fn code_span(&mut self, at: usize) -> Option<Range<usize>> {
        if !self.src[at..].starts_with('`') {
            return None;
        }
        self.code_runs
            .get_or_insert_with(|| CodeRuns::new(self.src))
            .content(self.src, at)
    }

    // End of the run of `*`, `_` or `~` at `at`.
    pub(super) fn delimiter_end(&mut self, at: usize, delimiter: char) -> usize {
        let slot = match delimiter {
            '*' => 0,
            '_' => 1,
            _ => 2,
        };
        self.delimiter_ends[slot].end_of(self.src, at, |c| c == delimiter)
    }

    pub(super) fn spaces_end(&mut self, at: usize) -> usize {
        self.text.space_end.end_of(self.src, at, |c| c == ' ')
    }

    // Where the whitespace at the end of the source starts.
    pub(super) fn trimmed_end(&mut self) -> usize {
        *self
            .trimmed_end
            .get_or_insert_with(|| js::trim_end(self.src).len())
    }

    pub(super) fn links(&mut self) -> &mut Links<'s> {
        self.links.get_or_insert_with(|| Links::new(self.src))
    }

    // Whether the tag, comment or declaration that `at` seems to open never ends.
    pub(super) fn is_open_tag(&mut self, at: usize) -> bool {
        let rest = &self.src[at..];
        let (slot, after, end) = if rest.starts_with("<!--") {
            // `<!-->` and `<!--->` are whole.
            (0, 2, "-->")
        } else if rest.starts_with("<![CDATA[") {
            (1, 9, "]]>")
        } else if rest.starts_with("<?") {
            (2, 2, "?>")
        } else {
            (3, 1, ">")
        };
        self.tag_ends[slot]
            .next_str(self.src, at + after, end)
            .is_none()
    }

    // Where marked's `url` rule stops reading at `at`: at a space or `<`, or before that at a
    // `(` that nothing closes, which the rule gives back.
    pub(super) fn url_end(&mut self, at: usize) -> usize {
        let is_url = |c| !js::is_ws(c) && c != '<';
        let end = self.url.end.end_of(self.src, at, is_url);
        let after_close = self.url.last_close.between(self.src, at, end);
        let from = after_close.map_or(at, |close| close + 1);
        let open = self.url.open.next(self.src, from, &['(']);
        open.map_or(end, |open| open.min(end))
    }

    // Whether marked's `url` rule may read a mail address at `at`.
    pub(super) fn starts_address(&mut self, at: usize) -> bool {
        let is_name = |c: char| c.is_ascii_alphanumeric() || "._+-".contains(c);
        let end = self.url.name_end.end_of(self.src, at, is_name);
        if end == at || !self.src[end..].starts_with('@') {
            return false;
        }
        match self.url.name_ends_address {
            Some((known, is_address)) if known == end => is_address,
            _ => {
                let is_address = js::test(&MAIL_ADDRESS_END, &self.src[end..]);
                self.url.name_ends_address = Some((end, is_address));
                is_address
            }
        }
    }

    // Whether the text before an `@` starts at `at`.
    fn starts_email(&mut self, at: usize, limit: usize) -> bool {
        let Some(at_sign) = self.text.at_sign.next(self.src, at, &['@']) else {
            return false;
        };
        at_sign < limit
            && at_sign > at
            && self.text.email_end.end_of(self.src, at, is_email_char) == at_sign
    }

    // End of the plain text at `at`, before the first character that may start something
    // else, or `limit` (marked's `text` rule).
    pub(super) fn text_end(&mut self, at: usize, limit: usize) -> usize {
        let src = self.src;
        let rest = &src[at..limit];
        let marks = rest.len() - rest.trim_start_matches(['`', '~']).len();
        let lead = match marks {
            0 => rest.chars().next().map_or(0, char::len_utf8),
            marks => marks,
        };
        let mut end = at + lead;
        if self.starts_hard_break(end, limit) || self.starts_email(end, limit) {
            return end;
        }
        for c in src[end..limit].chars() {
            if starts_inline(&src.as_bytes()[end..limit]) {
                return end;
            }
            end += c.len_utf8();
            if (c != ' ' && self.starts_hard_break(end, limit))
                || (!is_email_char(c) && self.starts_email(end, limit))
            {
                return end;
            }
        }
        end
    }

    fn starts_hard_break(&mut self, at: usize, limit: usize) -> bool {
        if !self.src[at..limit].starts_with("  ") {
            return false;
        }
        let end = self.spaces_end(at);
        end < limit && self.src[end..].starts_with('\n')
    }
}

fn is_email_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || ".!#$%&'*+/=?_`{|}~-".contains(c)
}

fn starts_inline(rest: &[u8]) -> bool {
    let starts_with =
        |word: &[u8]| rest.len() >= word.len() && rest[..word.len()].eq_ignore_ascii_case(word);
    match rest.first() {
        Some(b'\\' | b'<' | b'!' | b'[' | b'`' | b'*' | b'~' | b'_') => true,
        Some(b'h' | b'H') => starts_with(b"http"),
        Some(b'f' | b'F') => starts_with(b"ftp://"),
        Some(b'w') => rest.starts_with(b"www."),
        _ => false,
    }
}
