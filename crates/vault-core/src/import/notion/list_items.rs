// The list items around a line of an exported Notion page, so an embed can stay in one.

// Far past real nesting; each embed of a line repeats its indent.
const MAX_EMBED_INDENT: usize = 256;

// Where the content of an open `<details>` or `<aside>` sits.
#[derive(Clone, Copy)]
enum Content {
    // A toggle whose first line is still to come.
    Title,
    // Shown by the next line.
    Unknown,
    // The indent taken off it later.
    At(Indent),
}

// A line's leading whitespace, which tabs make wider than it is long.
#[derive(Clone, Copy, Default)]
struct Indent {
    columns: usize,
    bytes: usize,
}

impl Indent {
    fn of(line: &str) -> Self {
        line.chars()
            .take_while(|c| c.is_whitespace())
            .fold(Self::default(), |indent, c| Self {
                columns: match c {
                    // To the next multiple of 4, as CommonMark has it.
                    '\t' => indent.columns / 4 * 4 + 4,
                    _ => indent.columns + c.len_utf8(),
                },
                bytes: indent.bytes + c.len_utf8(),
            })
    }
}

// What follows a toggle's first line; only one with a one-line title loses its indent.
fn after_title(line: &str) -> Content {
    let title = line.strip_prefix("<summary>");
    match title.and_then(|rest| rest.split_once("</summary>")) {
        Some((_, after)) if after.trim().is_empty() => Content::Unknown,
        _ => Content::At(Indent::default()),
    }
}

// Where the text of each list item around a line starts, so an embed can stay in it.
#[derive(Default)]
pub(super) struct ListItems {
    columns: Vec<usize>,
    blocks: Vec<Content>,
}

impl ListItems {
    // The indent of an embed from `line`, the lines being given in order.
    pub(super) fn embed_indent(&mut self, line: &str) -> usize {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return 0;
        }
        if trimmed.starts_with("</details") || trimmed.starts_with("</aside") {
            self.close_block();
            return 0;
        }
        let indent = Indent::of(line);
        if let Some(content) = self.blocks.last_mut() {
            *content = match *content {
                Content::Title => after_title(trimmed),
                Content::Unknown => Content::At(indent),
                at => at,
            };
        }
        while self
            .columns
            .last()
            .is_some_and(|&column| column > indent.columns)
        {
            self.columns.pop();
        }
        // Outside list items, only a block's own indent is taken off later.
        let base = match self.blocks.last() {
            Some(&Content::At(base)) => base,
            _ => Indent::default(),
        };
        // A marker 4 past the item or block around it is code, not an item.
        if let Some(marker) = list_marker(line.trim_start())
            && indent.columns < self.columns.last().copied().unwrap_or(base.columns) + 4
        {
            self.columns.push(indent.columns + marker);
        }
        // The block's tabs are taken off later as one character each.
        let embed = self.columns.last().copied().unwrap_or(base.columns);
        let embed = embed.saturating_sub(base.columns - base.bytes);
        let toggle = trimmed.strip_prefix("<details");
        if let Some(tag) = toggle.or_else(|| trimmed.strip_prefix("<aside")) {
            let after = tag.split_once('>').map_or("", |(_, after)| after.trim());
            self.columns.clear();
            // Text beside the tag keeps a callout's other lines indented.
            self.blocks
                .push(match (toggle.is_some(), after.is_empty()) {
                    (true, true) => Content::Title,
                    (true, false) => after_title(after),
                    (false, true) => Content::Unknown,
                    (false, false) => Content::At(Indent::default()),
                });
        }
        if trimmed.ends_with("</details>") || trimmed.ends_with("</aside>") {
            self.close_block();
        }
        embed.min(MAX_EMBED_INDENT)
    }

    // A toggle or callout moves to the left edge, which ends the items around it.
    fn close_block(&mut self) {
        self.columns.clear();
        self.blocks.pop();
    }
}

// The length of the list marker starting `text`, with the spaces after it.
fn list_marker(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match text[digits..].chars().next()? {
        '.' | ')' if digits > 0 => digits + 1,
        '-' | '*' | '+' if digits == 0 => 1,
        _ => return None,
    };
    let after = &text[marker..];
    let spaces = after.len() - after.trim_start_matches(' ').len();
    (spaces > 0 || after.is_empty()).then(|| marker + spaces.max(1))
}

// Whether `line` is a list marker, or a task's, with no text yet.
pub(super) fn is_bare_item(line: &str) -> bool {
    let line = line.trim();
    list_marker(line).is_some_and(|marker| {
        let text = line.get(marker..).unwrap_or_default().trim();
        matches!(text, "" | "[ ]" | "[x]")
    })
}
