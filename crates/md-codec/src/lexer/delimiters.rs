// Which later delimiter run closes an emphasis or strike opener (marked's `emStrong`, `del`).
// marked walks the rest of the line for every opener, which takes minutes on a line of them.
// - The runs of a line are found once.
// - How far down each run's walk can go is known up front, so openers that stay open cost
//   nothing and the walks that remain end inside the text they close.

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::escape::PUNCTUATION;
use crate::js::{self, test};
use crate::meter;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Delimiter {
    Star,
    Underscore,
    Tilde,
    TildePair,
}

impl Delimiter {
    pub(super) fn of(mark: char, length: usize) -> Option<Self> {
        match (mark, length) {
            ('*', _) => Some(Delimiter::Star),
            ('_', _) => Some(Delimiter::Underscore),
            ('~', 1) => Some(Delimiter::Tilde),
            ('~', 2) => Some(Delimiter::TildePair),
            _ => None,
        }
    }

    fn mark(self) -> char {
        match self {
            Delimiter::Star => '*',
            Delimiter::Underscore => '_',
            Delimiter::Tilde | Delimiter::TildePair => '~',
        }
    }

    fn is_strike(self) -> bool {
        self.mark() == '~'
    }

    fn takes(self, length: usize) -> bool {
        match self {
            Delimiter::Star | Delimiter::Underscore => true,
            Delimiter::Tilde => length == 1,
            Delimiter::TildePair => length == 2,
        }
    }

    // What a run between `before` and `after` can do.
    fn side(self, before: char, after: Option<char>) -> Option<Side> {
        let class = |c| match CharClass::of(c) {
            CharClass::Punctuation if c == '~' && self == Delimiter::Star => CharClass::Letter,
            class => class,
        };
        let after = after.map_or(CharClass::Space, class);
        Some(match (class(before), after) {
            (CharClass::Space, CharClass::Space) => return None,
            (_, CharClass::Space) => Side::Closes,
            (CharClass::Letter, CharClass::Punctuation) => Side::Closes,
            (CharClass::Punctuation, CharClass::Punctuation) => Side::Both,
            // Inside a word, `_` is a letter.
            (CharClass::Letter, CharClass::Letter) if self == Delimiter::Underscore => return None,
            (CharClass::Letter, CharClass::Letter) => Side::Both,
            _ => Side::Opens,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CharClass {
    Space,
    Punctuation,
    Letter,
}

impl CharClass {
    pub(super) fn of(c: char) -> Self {
        if js::is_ws(c) {
            CharClass::Space
        } else if c.is_ascii() && !c.is_ascii_punctuation() {
            CharClass::Letter
        } else if c.is_ascii() || test(&PUNCTUATION, c.encode_utf8(&mut [0; 4])) {
            CharClass::Punctuation
        } else {
            CharClass::Letter
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Opens,
    Closes,
    Both,
}

struct Run {
    // In UTF-16 units, as every position here.
    start: usize,
    length: usize,
    side: Side,
}

impl Run {
    // marked's multiple-of-3 rule: such a run closes only what was opened after the opener.
    fn is_middle(&self, opener: usize) -> bool {
        self.side == Side::Both
            && !opener.is_multiple_of(3)
            && (opener + self.length).is_multiple_of(3)
    }
}

#[derive(Default)]
struct Runs {
    runs: Vec<Run>,
    // By opener length modulo 3, then by run.
    depths: [OnceCell<Vec<i64>>; 3],
}

impl Runs {
    fn new(masked: &str, delimiter: Delimiter) -> Self {
        let mark = delimiter.mark();
        let mut runs = Vec::new();
        let mut before = None;
        let mut start = 0;
        let mut chars = masked.chars().peekable();
        while let Some(c) = chars.next() {
            if c != mark {
                before = Some(c);
                start += c.len_utf16();
                continue;
            }
            let mut length = 1;
            while chars.next_if_eq(&mark).is_some() {
                length += 1;
            }
            if delimiter.takes(length)
                && let Some(before) = before
                && let Some(side) = delimiter.side(before, chars.peek().copied())
            {
                runs.push(Run {
                    start,
                    length,
                    side,
                });
            }
            start += length;
        }
        meter::charge_brief(2 * runs.len() * size_of::<Run>());
        Self {
            runs,
            ..Self::default()
        }
    }

    // How many open delimiters a walk from each run closes at its lowest, past its own.
    // An opener longer than that stays open. Walks from the end, so each run is seen once.
    fn depths(&self, opener: usize) -> &[i64] {
        let opener = opener % 3;
        self.depths[opener].get_or_init(|| {
            // As all kept here is by the run.
            meter::charge_brief(8 * self.runs.len() * size_of::<usize>());
            // Open delimiters before each run, middle runs left out.
            let mut heights = vec![0];
            let mut height = 0;
            for run in &self.runs {
                height += match run.side {
                    Side::Opens => run.length as i64,
                    _ if run.is_middle(opener) => 0,
                    _ => -(run.length as i64),
                };
                heights.push(height);
            }
            let end = self.runs.len();
            let mut depths = vec![0; end + 1];
            // Ever lower heights to the right, the lowest at the bottom.
            let mut lowest = vec![end];
            // The nearest middle run that closes all a walk opened, by the walk's height.
            let mut returns = HashMap::new();
            for (at, run) in self.runs.iter().enumerate().rev() {
                let height = heights[at];
                if run.is_middle(opener) {
                    returns.insert(height - run.length as i64, at);
                }
                while lowest.last().is_some_and(|last| heights[*last] >= height) {
                    lowest.pop();
                }
                lowest.push(at);
                // From there the walk goes on as one that starts after that run.
                let back = returns.get(&height).copied();
                let until = back.unwrap_or(end);
                let low = lowest[lowest.partition_point(|other| *other > until)];
                let rest = back.map_or(0, |back| depths[back + 1]);
                depths[at] = rest.max(height - heights[low]);
            }
            depths
        })
    }
}

// Closing runs of one inline source, on its masked copy. Both have the same UTF-16 layout.
pub(super) struct Delimiters<'s> {
    src: &'s str,
    masked: String,
    runs: [OnceCell<Runs>; 4],
    // Unit and char of each `*` and `_`.
    marks: OnceCell<Vec<(usize, char)>>,
    // Byte offset of each unit of `src`, or none when they are the same.
    offsets: Option<Vec<usize>>,
}

impl<'s> Delimiters<'s> {
    pub(super) fn new(src: &'s str, masked: String) -> Self {
        let offsets = (!src.is_ascii()).then(|| {
            meter::charge_brief(src.len() * size_of::<usize>());
            let mut offsets = Vec::with_capacity(src.len() + 1);
            for (at, c) in src.char_indices() {
                offsets.push(at);
                if c.len_utf16() == 2 {
                    offsets.push(at + c.len_utf8());
                }
            }
            offsets.push(src.len());
            offsets
        });
        Self {
            src,
            masked,
            runs: Default::default(),
            marks: OnceCell::new(),
            offsets,
        }
    }

    fn unit_at(&self, byte: usize) -> usize {
        self.offsets
            .as_ref()
            .map_or(byte, |offsets| offsets.partition_point(|at| *at < byte))
    }

    fn byte_at(&self, unit: usize) -> usize {
        let offset = |offsets: &Vec<usize>| offsets.get(unit).copied();
        self.offsets
            .as_ref()
            .map_or(Some(unit), offset)
            .map_or(self.src.len(), |at| at.min(self.src.len()))
    }

    // What an opener of `length` right before byte `after` closes at: the end of the closing
    // delimiter and how much of it this opener takes.
    pub(super) fn closing(
        &self,
        delimiter: Delimiter,
        length: usize,
        after: usize,
    ) -> Option<(usize, usize)> {
        let runs = self.runs[delimiter as usize].get_or_init(|| Runs::new(&self.masked, delimiter));
        let after = self.walk_start(delimiter, self.unit_at(after));
        // A run needs a character before it.
        let first = runs.runs.partition_point(|run| run.start <= after);
        // Strikes know no middle runs, as for a length that is a multiple of 3.
        let opener = if delimiter.is_strike() { 0 } else { length };
        let own = length as i64;
        if own > runs.depths(opener)[first] {
            return None;
        }
        let mut open = own;
        let mut middle = 0;
        for run in &runs.runs[first..] {
            let run_length = run.length as i64;
            if run.side == Side::Opens {
                open += run_length;
                continue;
            }
            // Not where it closes emphasis inside this one, which marked gets wrong.
            if run.is_middle(opener) && open != own + run_length {
                middle += run_length;
                continue;
            }
            open -= run_length;
            if open <= 0 {
                let taken = run_length.min(run_length + open + middle).max(0) as usize;
                return Some((self.byte_at(run.start + taken), taken));
            }
        }
        None
    }

    // marked's rule reads the text from an opener to `__`, a lone `*` and up to the next `__`
    // at once, so that `*` closes nothing. The same goes for `**`, `_` and `**`.
    fn walk_start(&self, delimiter: Delimiter, after: usize) -> usize {
        let (own, other) = match delimiter {
            Delimiter::Star => ('*', '_'),
            Delimiter::Underscore => ('_', '*'),
            _ => return after,
        };
        let marks = self.marks.get_or_init(|| {
            let mut unit = 0;
            let mut marks = Vec::new();
            for c in self.masked.chars() {
                if matches!(c, '*' | '_') {
                    marks.push((unit, c));
                }
                unit += c.len_utf16();
            }
            meter::charge_brief(2 * marks.len() * size_of::<(usize, char)>());
            marks
        });
        let from = marks.partition_point(|(unit, _)| *unit < after);
        match marks[from..] {
            [
                (a, first),
                (b, second),
                (_, alone),
                (c, third),
                (d, fourth),
                ..,
            ] if [first, second, alone, third, fourth] == [other, other, own, other, other]
                && b == a + 1
                && d == c + 1 =>
            {
                c
            }
            _ => after,
        }
    }
}
