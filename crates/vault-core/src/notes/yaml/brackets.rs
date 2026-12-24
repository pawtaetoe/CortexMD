// Follows libyaml's scanner (`scanner.rs` in `unsafe-libyaml-norway`) token by token, far enough
// to know which brackets it holds open:
// - Text it gives up on, as at a key over 1,024 bytes long, is read on here, so such text may
//   count more, never less.
// - Its line breaks include U+0085, U+2028 and U+2029.

// How many open brackets and `%` lines the parser looks at over the whole of `text`, at most:
// for each token, all that are open and above it then.
pub(super) fn parser_looks(text: &str) -> usize {
    let mut scanner = Scanner::new(text);
    let mut looks = 0_usize;
    while scanner.next_token() {
        looks = looks.saturating_add(scanner.depth + scanner.directives);
    }
    looks
}

#[derive(Clone, Copy)]
struct Mark {
    line: usize,
    column: usize,
}

struct Scanner<'a> {
    rest: &'a str,
    mark: Mark,
    depth: usize,
    directives: usize,
    // The columns of the block collections open, outermost first.
    indents: Vec<usize>,
    // What a `:` outside brackets would make a key, and whether such a key may start.
    key: Option<Mark>,
    key_allowed: bool,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            mark: Mark { line: 0, column: 0 },
            depth: 0,
            directives: 0,
            indents: Vec::new(),
            key: None,
            key_allowed: true,
        }
    }

    // Passes over the next token; false at the end.
    fn next_token(&mut self) -> bool {
        self.skip_to_token();
        let Some(first) = self.peek() else {
            return false;
        };
        self.close_blocks(self.mark.column);
        let in_flow = self.depth > 0;
        if self.mark.column == 0 && (first == '%' || self.at_document_mark()) {
            if !in_flow {
                self.indents.clear();
            }
            self.key = None;
            self.key_allowed = false;
            match first {
                '%' => {
                    self.directives += 1;
                    self.skip_while(|c| !is_break(c));
                }
                _ => (0..3).for_each(|_| self.skip()),
            }
            return true;
        }
        match first {
            '[' | '{' => {
                self.save_key();
                self.depth += 1;
                self.skip();
            }
            ']' | '}' => {
                self.depth = self.depth.saturating_sub(1);
                self.key_allowed = false;
                self.skip();
            }
            ',' => {
                if !in_flow {
                    self.key = None;
                }
                self.key_allowed = true;
                self.skip();
            }
            '-' if self.blank_after() => self.block_mark(),
            '?' if in_flow || self.blank_after() => self.block_mark(),
            ':' if in_flow || self.blank_after() => match self.live_key() {
                Some(key) if !in_flow => {
                    self.open_block(key.column);
                    self.key = None;
                    self.key_allowed = false;
                    self.skip();
                }
                _ => self.block_mark(),
            },
            '*' | '&' => {
                self.save_key();
                self.skip();
                self.skip_while(is_word);
            }
            '!' => {
                self.save_key();
                self.tag();
            }
            '|' | '>' if !in_flow => self.block_scalar(),
            '\'' | '"' => {
                self.save_key();
                self.quoted(first);
            }
            _ => {
                self.save_key();
                self.plain();
            }
        }
        true
    }

    // Blanks, comments and line breaks before a token.
    fn skip_to_token(&mut self) {
        loop {
            if self.mark.column == 0 && self.peek() == Some('\u{feff}') {
                self.skip();
            }
            self.skip_while(is_blank);
            if self.peek() == Some('#') {
                self.skip_while(|c| !is_break(c));
            }
            if !self.peek().is_some_and(is_break) {
                return;
            }
            self.skip();
            self.key_allowed |= self.depth == 0;
        }
    }

    // `-`, `?`, or a `:` with no key before it.
    fn block_mark(&mut self) {
        if self.depth == 0 {
            self.open_block(self.mark.column);
            self.key = None;
        }
        self.key_allowed = self.depth == 0;
        self.skip();
    }

    fn tag(&mut self) {
        self.skip();
        let verbatim = self.peek() == Some('<');
        if verbatim {
            self.skip();
        }
        self.skip_while(|c| {
            is_word(c) || ";/?:@&=+$.%!~*'()".contains(c) || (verbatim && ",[]".contains(c))
        });
        if verbatim && self.peek() == Some('>') {
            self.skip();
        }
    }

    fn quoted(&mut self, quote: char) {
        self.skip();
        while let Some(c) = self.peek() {
            self.skip();
            if c == quote {
                // Doubled, a single quote stands for itself.
                if quote == '"' || self.peek() != Some(quote) {
                    return;
                }
                self.skip();
            } else if c == '\\' && quote == '"' {
                self.skip();
            }
        }
    }

    fn plain(&mut self) {
        let least = self.least_column();
        let mut broken = false;
        while !self.at_document_mark() && self.peek() != Some('#') {
            while let Some(c) = self.peek().filter(|c| !is_blank(*c) && !is_break(*c)) {
                let ends = match c {
                    ':' => self.blank_after(),
                    _ => self.depth > 0 && is_flow_mark(c),
                };
                if ends {
                    break;
                }
                broken = false;
                self.skip();
            }
            if !self.peek().is_some_and(|c| is_blank(c) || is_break(c)) {
                break;
            }
            while let Some(c) = self.peek().filter(|c| is_blank(*c) || is_break(*c)) {
                broken |= is_break(c);
                self.skip();
            }
            if self.depth == 0 && self.mark.column < least {
                break;
            }
        }
        self.key_allowed |= broken;
    }

    // `|` or `>` text: the lines below it that are indented enough.
    fn block_scalar(&mut self) {
        self.key = None;
        self.key_allowed = true;
        self.skip();
        let mut indent = None;
        while let Some(c) = self.peek().filter(|c| "+-123456789".contains(*c)) {
            if let Some(more) = c.to_digit(10) {
                indent = Some(self.indents.last().unwrap_or(&0) + more as usize);
            }
            self.skip();
        }
        self.skip_while(|c| !is_break(c));
        self.skip();
        let mut deepest = 0;
        self.empty_lines(indent, &mut deepest);
        let indent = indent.unwrap_or_else(|| deepest.max(self.least_column()).max(1));
        while self.mark.column == indent && self.peek().is_some() {
            self.skip_while(|c| !is_break(c));
            self.skip();
            self.empty_lines(Some(indent), &mut deepest);
        }
    }

    // Empty lines and the spaces up to column `indent`, or all of them, noting the deepest column.
    fn empty_lines(&mut self, indent: Option<usize>, deepest: &mut usize) {
        loop {
            while self.peek() == Some(' ') && indent.is_none_or(|indent| self.mark.column < indent)
            {
                self.skip();
            }
            *deepest = self.mark.column.max(*deepest);
            if !self.peek().is_some_and(is_break) {
                return;
            }
            self.skip();
        }
    }

    // Outside brackets, a token starting here may turn out to be a key.
    fn save_key(&mut self) {
        if self.depth == 0 && self.key_allowed {
            self.key = Some(self.mark);
        }
        self.key_allowed = false;
    }

    fn live_key(&self) -> Option<Mark> {
        self.key.filter(|key| key.line == self.mark.line)
    }

    fn open_block(&mut self, column: usize) {
        if self.least_column() <= column {
            self.indents.push(column);
        }
    }

    fn close_blocks(&mut self, column: usize) {
        while self.depth == 0 && self.indents.last().is_some_and(|open| *open > column) {
            self.indents.pop();
        }
    }

    // The first column inside the innermost block collection.
    fn least_column(&self) -> usize {
        self.indents.last().map_or(0, |open| open + 1)
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn blank_after(&self) -> bool {
        let after = self.rest.chars().nth(1);
        after.is_none_or(|c| is_blank(c) || is_break(c))
    }

    fn at_document_mark(&self) -> bool {
        self.mark.column == 0
            && (self.rest.starts_with("---") || self.rest.starts_with("..."))
            && self.rest[3..]
                .chars()
                .next()
                .is_none_or(|c| is_blank(c) || is_break(c))
    }

    fn skip_while(&mut self, matches: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&matches) {
            self.skip();
        }
    }

    // Passes over one character, or a whole line break; nothing at the end.
    fn skip(&mut self) {
        let Some(c) = self.peek() else {
            return;
        };
        let len = match self.rest.starts_with("\r\n") {
            true => 2,
            false => c.len_utf8(),
        };
        self.rest = &self.rest[len..];
        self.mark.column += 1;
        if is_break(c) {
            self.mark.line += 1;
            self.mark.column = 0;
        }
    }
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn is_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

fn is_flow_mark(c: char) -> bool {
    matches!(c, ',' | '[' | ']' | '{' | '}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_token_counts_what_the_parser_looks_at() {
        for (text, looks) in [
            ("a: b\n- c\n", 0),
            // [ a , b ]
            ("[a, b]", 4),
            // [ { a : 1 } ]
            ("x: [{a: 1}]", 10),
            // [ [ a#b ] ] and what follows on its own.
            ("- [[a#b]]\n- c\n", 6),
            ("[[", 3),
            // Each `%` line counts from its own on, brackets in it never.
            ("%TAG ! [[\n%b\n---\na", 1 + 2 + 2 + 2),
        ] {
            assert_eq!(parser_looks(text), looks, "{text:?}");
        }
    }

    #[test]
    fn brackets_inside_text_do_not_count() {
        for text in [
            "\"[[\\\"[[\"",
            "'[[''[['",
            "a [[b\n  [[c",
            "a # [[",
            "!<[[>",
            "|\n [[\n\n  [[\n",
            "a:\n  - >2-\n      [[\n",
            "\"a\u{2028}[[\"",
            // A byte-order mark is one column wide.
            "\u{feff}--- '[['",
        ] {
            assert_eq!(parser_looks(text), 0, "{text:?}");
        }
    }

    #[test]
    fn brackets_after_text_ends_count() {
        for text in [
            "'a' [",
            "\"\\\\\" [",
            "# a\n[",
            "a:\n  b\n[",
            "|\n  a\n [",
            "- |\n[",
            "a: |2\n [",
            "a\n---\n[",
            "!<a> [",
            "&a [",
            "a: [",
            // One mark is skipped, and what follows it is not at the line's start.
            "\u{feff}--- '\nb: [",
            "a: b\n\u{feff}--- '\n[",
            "\u{feff}\u{feff}|: [",
        ] {
            assert_eq!(parser_looks(text), 1, "{text:?}");
        }
    }
}
