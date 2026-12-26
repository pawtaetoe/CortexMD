// Which exported page each row of a database's CSV belongs to (docs/03 §6, Databases): one of
// its title, whose property lines agree best with the row's values.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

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
        // Then the rows some page suits best choose first.
        open_rows.sort_by_cached_key(|&row| {
            Reverse(
                open_pages
                    .iter()
                    .map(|&page| score(rows[row].1, pages[page].1))
                    .max(),
            )
        });
        for row in open_rows {
            let best = (0..open_pages.len())
                .max_by_key(|&at| (score(rows[row].1, pages[open_pages[at]].1), Reverse(at)));
            let Some(at) = best else {
                break;
            };
            matched[row] = Some(open_pages.remove(at));
        }
    }
    matched
}

// The page's lines that agree with the row, less those that contradict it.
fn score(row: &Values, page: &Values) -> isize {
    page.iter()
        .map(|(column, value)| match row.get(column) == Some(value) {
            true => 1,
            false => -1,
        })
        .sum()
}
