// How many cells a table's header row holds, for the row and for each part a paragraph's cut
// leaves of it. A long line has many such parts, so its pipes are counted once, from the end.

use std::ops::Range;

use super::ahead::{CodeRuns, backticks};
use crate::js;

// The pipes that end a cell in some text.
#[derive(Clone, Copy, Default)]
struct Pipes {
    count: usize,
    first: usize,
    last: usize,
}

impl Pipes {
    fn then(self, after: Self) -> Self {
        match (self.count, after.count) {
            (0, _) => after,
            (_, 0) => self,
            (own, others) => Self {
                count: own + others,
                first: self.first,
                last: after.last,
            },
        }
    }

    fn one(at: usize) -> Self {
        Self {
            count: 1,
            first: at,
            last: at,
        }
    }

    fn of(places: &[usize]) -> Self {
        match places {
            [] => Self::default(),
            [first, .., last] => Self {
                count: places.len(),
                first: *first,
                last: *last,
            },
            [only] => Self::one(*only),
        }
    }
}

// Those from `at` to the line's end.
struct PipesFrom {
    at: usize,
    all: Pipes,
    // Less those code spans hide.
    outside_code: Pipes,
}

pub(super) struct HeaderCells<'s> {
    line: &'s str,
    // Where the line's last word ends.
    text_end: usize,
    // At each pipe and backtick run no backslash escapes, from the last one.
    stops: Vec<PipesFrom>,
}

impl<'s> HeaderCells<'s> {
    pub(super) fn new(line: &'s str) -> Self {
        let mut marks = Vec::new();
        // Pipes after a pair of backslashes, which end a cell in code too.
        let mut in_code = Vec::new();
        let mut backslashes = 0;
        let mut in_run = false;
        for (at, c) in line.char_indices() {
            let is_escaped = backslashes % 2 == 1;
            let is_backtick = c == '`' && !is_escaped;
            if (c == '|' && !is_escaped) || (is_backtick && !in_run) {
                marks.push(at);
            }
            if c == '|' && !is_escaped && backslashes > 0 {
                in_code.push(at);
            }
            backslashes = if c == '\\' { backslashes + 1 } else { 0 };
            in_run = is_backtick;
        }
        let code_runs = CodeRuns::new(line);
        let hidden_in = |code: &Range<usize>| {
            let from = in_code.partition_point(|at| *at < code.start);
            let to = in_code.partition_point(|at| *at < code.end);
            Pipes::of(&in_code[from..to])
        };
        let mut cells = Self {
            line,
            text_end: js::trim_end(line).len(),
            stops: Vec::with_capacity(marks.len()),
        };
        for at in marks.into_iter().rev() {
            let (all, outside_code) = if line[at..].starts_with('|') {
                let (all, outside_code) = cells.pipes_from(at + 1);
                (Pipes::one(at).then(all), Pipes::one(at).then(outside_code))
            } else {
                let length = backticks(&line[at..]);
                let (all, after_run) = cells.pipes_from(at + length);
                let outside_code = code_runs.content(line, at).map_or(after_run, |code| {
                    hidden_in(&code).then(cells.pipes_from(code.end + length).1)
                });
                (all, outside_code)
            };
            cells.stops.push(PipesFrom {
                at,
                all,
                outside_code,
            });
        }
        cells
    }

    fn pipes_from(&self, at: usize) -> (Pipes, Pipes) {
        let next = self.stops.partition_point(|stop| stop.at >= at);
        next.checked_sub(1).map_or_else(Default::default, |stop| {
            let stop = &self.stops[stop];
            (stop.all, stop.outside_code)
        })
    }

    // Whether the text from `at` on holds `columns` cells, read with or without code spans.
    pub(super) fn has(&self, at: usize, columns: usize) -> bool {
        let (all, outside_code) = self.pipes_from(at);
        at < self.text_end
            && [all, outside_code]
                .iter()
                .any(|pipes| self.cells(at, pipes) == columns)
    }

    // As `split_cells`, which drops a blank first and last one.
    fn cells(&self, at: usize, pipes: &Pipes) -> usize {
        if pipes.count == 0 {
            return 1;
        }
        let is_first_blank = self.line[at..pipes.first].chars().all(js::is_ws);
        let is_last_blank = pipes.last + 1 >= self.text_end;
        pipes.count + 1 - usize::from(is_first_blank) - usize::from(is_last_blank)
    }
}
