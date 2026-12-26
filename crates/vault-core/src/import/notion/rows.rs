// Which exported page each row of a database's CSV belongs to (docs/03 §6, Databases): one of
// its title, whose property lines fit the row's columns and values best.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};

// Values by column name, without the empty ones.
pub(crate) type Values = BTreeMap<String, String>;
// A row or a page, as its title and values.
pub(crate) type Entry<'a> = (&'a str, &'a Values);

// Each row's page, as an index into `pages`; None for a row without one. Ties keep the order
// of rows and pages.
pub(crate) fn match_rows(rows: &[Entry], pages: &[Entry]) -> Vec<Option<usize>> {
    let mut titled: HashMap<&str, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (index, &(title, _)) in rows.iter().enumerate() {
        titled.entry(title).or_default().0.push(index);
    }
    for (index, &(title, _)) in pages.iter().enumerate() {
        if let Some((_, same_title)) = titled.get_mut(title) {
            same_title.push(index);
        }
    }
    let mut matched = vec![None; rows.len()];
    for (mut open_rows, mut open_pages) in titled.into_values() {
        // Identical values first, by lookup, as thousands of rows may share a title.
        let mut alike: HashMap<&Values, VecDeque<usize>> = HashMap::new();
        for &page in &open_pages {
            alike.entry(pages[page].1).or_default().push_back(page);
        }
        let mut taken = HashSet::new();
        for &row in &open_rows {
            if let Some(page) = alike.get_mut(rows[row].1).and_then(VecDeque::pop_front) {
                matched[row] = Some(page);
                taken.insert(page);
            }
        }
        open_rows.retain(|&row| matched[row].is_none());
        open_pages.retain(|page| !taken.contains(page));
        // Then the rows some page left suits best choose first.
        let best = |row: usize, open_pages: &[usize]| {
            (0..open_pages.len())
                .map(|at| (score(rows[row].1, pages[open_pages[at]].1), Reverse(at)))
                .max()
        };
        let mut waiting: BinaryHeap<_> = open_rows
            .iter()
            .filter_map(|&row| Some((best(row, &open_pages)?.0, Reverse(row))))
            .collect();
        while let Some((expected, Reverse(row))) = waiting.pop() {
            let Some((found, Reverse(at))) = best(row, &open_pages) else {
                break;
            };
            // A row whose best page was taken waits again with its next best.
            if found < expected {
                waiting.push((found, Reverse(row)));
            } else {
                matched[row] = Some(open_pages.remove(at));
            }
        }
    }
    matched
}

// Higher for, in turn:
// - Fewer page lines naming a column the row leaves empty.
// - More equal values.
// - Fewer row values the page has no line for, as some are never written.
fn score(row: &Values, page: &Values) -> (Reverse<usize>, usize, Reverse<usize>) {
    let (mut shared, mut equal) = (0, 0);
    for (column, value) in page {
        if let Some(cell) = row.get(column) {
            shared += 1;
            equal += usize::from(cell == value || link_names(cell) == link_names(value));
        }
    }
    (
        Reverse(page.len() - shared),
        equal,
        Reverse(row.len() - shared),
    )
}

// `value` with each page link cut to its file name, as each file writes the path from its own
// folder.
fn link_names(value: &str) -> String {
    let parts: Vec<&str> = value
        .split('(')
        .map(|part| match part.find(".md)") {
            Some(end) => &part[part[..end].rfind('/').map_or(0, |slash| slash + 1)..],
            None => part,
        })
        .collect();
    parts.join("(")
}
