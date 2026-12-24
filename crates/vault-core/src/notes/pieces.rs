// A note's body cut into parts that the editor reads and writes each on its own, so that a
// check of the whole needs the memory of one part and skips those it has nothing to find in.

// What runs past a blank line unless its end is found, in lower case.
const OPENERS: [&str; 6] = ["<pre", "<script", "<style", "<textarea", "<!", "<?"];

// What starts a block of its own at any line, which has the editor join the paragraphs above it
// that have no blank line between them.
const BREAKS: [&str; 6] = [
    "\n![[",
    "\n<details>",
    "\n>[!",
    "\n> [!",
    "\n$$",
    "\n<!-- column-widths:",
];
// Such a block, for the parts above one.
pub(crate) const BREAK: &str = "\n\n> [!note]\n";

// The parts of `body`, whole when what one line says may reach any other.
pub(crate) fn pieces(body: &str) -> Vec<&str> {
    if reaches_all(body) {
        return vec![body];
    }
    let mut scan = Scan::default();
    let (mut parts, mut from, mut at) = (Vec::new(), 0, 0);
    for line in body.split('\n') {
        if at > from && scan.parts_before(line) {
            parts.push(&body[from..at]);
            from = at;
        }
        scan.read(line);
        if scan.lost {
            break;
        }
        at += line.len() + 1;
    }
    parts.push(&body[from..]);
    parts
}

pub(crate) fn has_break(text: &str) -> bool {
    BREAKS.iter().any(|start| text.contains(start))
}

// Whether a part written as `text` may reach into what follows it, or be read as frontmatter.
pub(crate) fn reaches_on(text: &str) -> bool {
    let mut scan = Scan::default();
    text.split('\n').for_each(|line| scan.read(line));
    reaches_all(text) || text.starts_with("---") || !scan.is_closed()
}

// Whether `byte` is one that text written at length with nothing but formatting is made of.
pub(crate) fn is_mark(byte: &u8) -> bool {
    byte.is_ascii() && !byte.is_ascii_alphanumeric() && *byte != b' '
}

// Whether `line` starts a paragraph or heading, whatever comes before the blank line above it.
fn starts_apart(line: &str) -> bool {
    let word = line.trim_start_matches('#');
    match line.len() - word.len() {
        0 => {
            let text = ["**", "[["].iter().find_map(|mark| line.strip_prefix(mark));
            text.unwrap_or(line).starts_with(char::is_alphabetic) || line.starts_with("[[?")
        }
        level => level <= 6 && word.starts_with(' '),
    }
}

// Whether `text` may define a link or footnote used elsewhere, or has line ends the editor
// reads in its own way.
fn reaches_all(text: &str) -> bool {
    text.contains("]:") || text.contains(['\r', '\u{2028}', '\u{2029}'])
}

// What is open after the lines read so far, as far as that can be told for certain.
#[derive(Default)]
struct Scan {
    fence: Option<(char, usize)>,
    math: bool,
    toggles: usize,
    // Since the last blank line, a line started with a tag.
    html: bool,
    after_blank: bool,
    // Something may be open that no later line is sure to end.
    lost: bool,
}

impl Scan {
    fn is_closed(&self) -> bool {
        !self.lost && !self.math && self.fence.is_none() && self.toggles == 0
    }

    fn parts_before(&self, line: &str) -> bool {
        self.after_blank && self.is_closed() && starts_apart(line)
    }

    fn read(&mut self, line: &str) {
        let text = line.trim_end_matches([' ', '\t']);
        // One of spaces goes on a table.
        self.after_blank = line.is_empty();
        let has_fence = text.contains("```") || text.contains("~~~");
        if let Some((mark, length)) = self.fence {
            let run = text.len() - text.trim_start_matches(mark).len();
            if run >= length && run == text.len() {
                self.fence = None;
            } else {
                self.lost |= has_fence;
            }
            return;
        }
        if self.math {
            self.math = text != "$$";
            self.lost |= self.math && (has_fence || text.contains(['$', '<']));
            return;
        }
        if line.is_empty() {
            self.html = false;
            return;
        }
        self.read_tags(text);
        if has_fence {
            self.open_fence(text);
        }
        if text == "$$" && !self.html {
            self.math = true;
        } else if text.contains("$$") {
            let inner = text.strip_prefix("$$").and_then(|t| t.strip_suffix("$$"));
            self.lost |= inner.is_none_or(|inner| inner.is_empty() || inner.contains('$'));
        }
    }

    fn read_tags(&mut self, text: &str) {
        if !text.contains('<') {
            return;
        }
        self.html |= text.trim_start().starts_with('<');
        let lower = text.to_ascii_lowercase();
        let whole_comment = text.starts_with("<!--")
            && text.ends_with("-->")
            && text.matches('<').count() == 1
            && text.matches("-->").count() == 1;
        self.lost |= !whole_comment && OPENERS.iter().any(|open| lower.contains(open));
        match text {
            "<details>" => self.toggles += 1,
            "</details>" => self.toggles = self.toggles.saturating_sub(1),
            _ => self.lost |= lower.contains("<details") || lower.contains("</details"),
        }
    }

    fn open_fence(&mut self, text: &str) {
        let mark = if text.starts_with('~') { '~' } else { '`' };
        let info = text.trim_start_matches(mark);
        let length = text.len() - info.len();
        if length >= 3 && !self.html && !info.contains(['`', '~']) {
            self.fence = Some((mark, length));
        } else {
            self.lost = true;
        }
    }
}
