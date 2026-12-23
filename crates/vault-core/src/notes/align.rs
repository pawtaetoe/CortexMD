// Which parts of a text are still there once it was edited, as every link to one hidden page
// looks the same to a guest.
use std::collections::{HashMap, VecDeque};
use std::ops::Range;

// How often what is between two matches is matched again.
const MAX_DEPTH: usize = 32;

// The lines of `old` still in `new`, as where each is in both: those in place, then those that
// moved or were copied.
pub(crate) fn kept_lines(old: &str, new: &str) -> Vec<(Range<usize>, usize)> {
    let (old_lines, new_lines) = (lines(old), lines(new));
    let old_texts: Vec<&str> = old_lines.iter().map(|line| &old[line.clone()]).collect();
    let new_texts: Vec<&str> = new_lines.iter().map(|line| &new[line.clone()]).collect();
    let mut pairs = in_place(&old_texts, &new_texts);
    let mut old_left = vec![true; old_texts.len()];
    let mut new_left = vec![true; new_texts.len()];
    for (from, to) in &pairs {
        old_left[*from] = false;
        new_left[*to] = false;
    }
    let mut moved: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (from, text) in old_texts.iter().enumerate() {
        let places = moved.entry(text).or_default();
        if old_left[from] {
            places.push_back(from);
        } else if places.is_empty() {
            places.push_front(from);
        }
    }
    for to in (0..new_texts.len()).filter(|at| new_left[*at]) {
        let Some(places) = moved.get_mut(new_texts[to]) else {
            continue;
        };
        // The last one stays for the copies after it.
        let from = match places.len() {
            1 => places.front().copied(),
            _ => places.pop_front(),
        };
        pairs.extend(from.map(|from| (from, to)));
    }
    pairs
        .into_iter()
        .map(|(from, to)| (old_lines[from].clone(), new_lines[to].start))
        .collect()
}

// The `old_spans` still among `new_spans`, as an index in each, by the words around them on
// their lines. Both are in order.
pub(crate) fn kept_spans(
    old: &str,
    old_spans: &[Range<usize>],
    new: &str,
    new_spans: &[Range<usize>],
) -> Vec<(usize, usize)> {
    let old = Words::around(old, old_spans);
    let new = Words::around(new, new_spans);
    in_place(&old.texts, &new.texts)
        .into_iter()
        .filter_map(|(from, to)| Some((old.spans[from]?, new.spans[to]?)))
        .collect()
}

fn lines(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split('\n')
        .map(|line| {
            let range = start..start + line.len();
            start = range.end + 1;
            range
        })
        .collect()
}

// The words and other characters of some lines, and which span each is.
#[derive(Default)]
struct Words<'a> {
    texts: Vec<&'a str>,
    spans: Vec<Option<usize>>,
}

impl<'a> Words<'a> {
    // Those of the lines `spans` are on, each span whole.
    fn around(text: &'a str, spans: &[Range<usize>]) -> Self {
        let mut words = Self::default();
        // What is left of the line of the last span.
        let mut rest = 0..0;
        for (index, span) in spans.iter().enumerate() {
            if index == 0 || span.start >= rest.end {
                words.push(&text[rest]);
                let start = text[..span.start].rfind('\n').map_or(0, |at| at + 1);
                let end = text[span.end..]
                    .find('\n')
                    .map_or(text.len(), |at| span.end + at + 1);
                rest = start..end;
            }
            words.push(&text[rest.start..span.start]);
            words.texts.push(&text[span.clone()]);
            words.spans.push(Some(index));
            rest.start = span.end;
        }
        words.push(&text[rest]);
        words
    }

    fn push(&mut self, text: &'a str) {
        for part in text.split_inclusive(|c: char| !c.is_alphanumeric()) {
            let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
            let (word, mark) = part.split_at(word.len());
            for piece in [word, mark].into_iter().filter(|piece| !piece.is_empty()) {
                self.texts.push(piece);
                self.spans.push(None);
            }
        }
    }
}

// Pairs of equal items of `old` and `new`, in the same order in both: what they start and end
// with, then what is in each once, and the same again between those.
fn in_place(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut parts = vec![(0..old.len(), 0..new.len(), 0)];
    while let Some((mut from, mut to, depth)) = parts.pop() {
        while !from.is_empty() && !to.is_empty() && old[from.start] == new[to.start] {
            pairs.push((from.start, to.start));
            from.start += 1;
            to.start += 1;
        }
        while !from.is_empty() && !to.is_empty() && old[from.end - 1] == new[to.end - 1] {
            from.end -= 1;
            to.end -= 1;
            pairs.push((from.end, to.end));
        }
        if from.is_empty() || to.is_empty() || depth == MAX_DEPTH {
            continue;
        }
        let anchors = anchors(old, from.clone(), new, to.clone());
        if anchors.is_empty() {
            continue;
        }
        for (at_old, at_new) in anchors {
            parts.push((from.start..at_old, to.start..at_new, depth + 1));
            // The anchor starts the next part, whose first items match.
            from.start = at_old;
            to.start = at_new;
        }
        parts.push((from, to, depth + 1));
    }
    pairs
}

// The items `old[from]` and `new[to]` have once each, the most that are in order in both.
fn anchors(
    old: &[&str],
    from: Range<usize>,
    new: &[&str],
    to: Range<usize>,
) -> Vec<(usize, usize)> {
    // How often each is in both, and where last.
    let mut seen: HashMap<&str, [(usize, usize); 2]> = HashMap::new();
    for (side, items, range) in [(0, old, from), (1, new, to.clone())] {
        for at in range {
            let (count, last) = &mut seen.entry(items[at]).or_default()[side];
            *count += 1;
            *last = at;
        }
    }
    // The longest run of rising places in `old`: the end of the best run of each length, and
    // what comes before each item in its run.
    let mut ends: Vec<usize> = Vec::new();
    let mut once: Vec<(usize, usize, Option<usize>)> = Vec::new();
    for at_new in to {
        let [(1, at_old), (1, _)] = seen[new[at_new]] else {
            continue;
        };
        let len = ends.partition_point(|end| once[*end].0 < at_old);
        once.push((
            at_old,
            at_new,
            len.checked_sub(1).map(|before| ends[before]),
        ));
        match ends.get_mut(len) {
            Some(end) => *end = once.len() - 1,
            None => ends.push(once.len() - 1),
        }
    }
    let mut run = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();
    while let Some(at) = next {
        let (at_old, at_new, before) = once[at];
        run.push((at_old, at_new));
        next = before;
    }
    run.reverse();
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    // `kept_lines` as the text of each line and where it starts in both.
    fn kept<'a>(old: &'a str, new: &str) -> Vec<(&'a str, usize, usize)> {
        let mut kept: Vec<_> = kept_lines(old, new)
            .into_iter()
            .map(|(line, to)| (&old[line.clone()], line.start, to))
            .collect();
        kept.sort_by_key(|(_, _, to)| *to);
        kept
    }

    #[test]
    fn lines_are_found_where_they_went() {
        assert_eq!(kept("a\nb\nc", "a\nc"), [("a", 0, 0), ("c", 4, 2)]);
        let swapped = kept("a\nx\ny\nb", "a\ny\nx\nb");
        assert_eq!(
            swapped,
            [("a", 0, 0), ("y", 4, 2), ("x", 2, 4), ("b", 6, 6)]
        );
        let copied = kept("a\nb", "a\nb\nnew\na");
        assert_eq!(copied, [("a", 0, 0), ("b", 2, 2), ("a", 0, 8)]);
        assert_eq!(kept("a", "b"), []);
    }

    #[test]
    fn spans_are_told_apart_by_the_words_around_them() {
        let old = "First [L] then [L] or [L].\n";
        let new = "Then [L] or maybe [L].\n";
        let spans = |text: &str| -> Vec<Range<usize>> {
            text.match_indices("[L]")
                .map(|(at, _)| at..at + 3)
                .collect()
        };
        let kept = kept_spans(old, &spans(old), new, &spans(new));
        let mut kept: Vec<_> = kept.into_iter().collect();
        kept.sort_unstable();
        assert_eq!(kept, [(1, 0), (2, 1)]);
    }
}
