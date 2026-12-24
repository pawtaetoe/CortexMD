// Where the toggles of one source end, so that many that never close are read once.

use std::ops::Range;

#[derive(Clone, Copy)]
enum Mark {
    Open,
    Close,
    Fence {
        mark: char,
        length: usize,
        bare: bool,
    },
}

pub(super) struct DetailsEnds {
    // The lines that open or close something, and what each does.
    marks: Vec<(Range<usize>, Mark)>,
    // For each, and for what follows the last, the mark that closes a toggle its text is in.
    closes: Vec<Option<usize>>,
}

impl DetailsEnds {
    pub(super) fn new(src: &str) -> Self {
        let marks = marks_of(src);
        let mut closes = vec![None; marks.len() + 1];
        // Later bare fences by what they are made of, each longer than those after it in the list.
        let mut fences: [Vec<(usize, usize)>; 2] = [Vec::new(), Vec::new()];
        for (index, (_, line)) in marks.iter().enumerate().rev() {
            closes[index] = match *line {
                Mark::Close => Some(index),
                Mark::Open => closes[index + 1].and_then(|inner| closes[inner + 1]),
                Mark::Fence { mark, length, bare } => {
                    let later = &mut fences[usize::from(mark == '~')];
                    let long_enough = later.partition_point(|(_, run)| *run >= length);
                    let end = long_enough.checked_sub(1).map(|nearest| later[nearest].0);
                    if bare {
                        while later.last().is_some_and(|(_, run)| *run <= length) {
                            later.pop();
                        }
                        later.push((index, length));
                    }
                    end.and_then(|end| closes[end + 1])
                }
            };
        }
        Self { marks, closes }
    }

    // The line that closes the toggle whose text starts at `at`, where a line starts.
    pub(super) fn close(&self, at: usize) -> Option<Range<usize>> {
        let next = self.marks.partition_point(|(line, _)| line.start < at);
        Some(self.marks[self.closes[next]?].0.clone())
    }
}

fn marks_of(src: &str) -> Vec<(Range<usize>, Mark)> {
    let mut marks = Vec::new();
    let mut start = 0;
    for line in src.split('\n') {
        let mark = match line.trim_end_matches([' ', '\t']) {
            "<details>" => Some(Mark::Open),
            "</details>" => Some(Mark::Close),
            text => fence_run(line).map(|(mark, length)| Mark::Fence {
                mark,
                length,
                bare: text.len() == length,
            }),
        };
        marks.extend(mark.map(|mark| (start..start + line.len(), mark)));
        start += line.len() + 1;
    }
    marks
}

// The backticks or tildes `line` starts with, when they are enough for a fence.
pub(super) fn fence_run(line: &str) -> Option<(char, usize)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.len() - line.trim_start_matches(mark).len();
    (length >= 3).then_some((mark, length))
}
