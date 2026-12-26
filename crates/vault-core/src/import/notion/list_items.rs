// The list items around a line of an exported Notion page, so an embed can stay in one.

// Far past real nesting; each embed of a line repeats its indent.
const MAX_EMBED_INDENT: usize = 256;

// Where the text of each list item around a line starts, so an embed can stay in it.
#[derive(Default)]
pub(super) struct ListItems {
    columns: Vec<usize>,
    // The indent of each open `<details>` or `<aside>`'s content, once a line shows it.
    blocks: Vec<Option<usize>>,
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
        let indent = line.len() - line.trim_start().len();
        if let Some(base @ None) = self.blocks.last_mut()
            && !trimmed.starts_with("<summary")
        {
            *base = Some(indent);
        }
        while self.columns.last().is_some_and(|&column| column > indent) {
            self.columns.pop();
        }
        if let Some(marker) = list_marker(line.trim_start()) {
            self.columns.push(indent + marker);
        }
        // Outside list items, only a block's own indent is taken off later.
        let base = self.blocks.last().copied().flatten();
        let embed = self.columns.last().copied().or(base).unwrap_or(0);
        if trimmed.starts_with("<details") || trimmed.starts_with("<aside") {
            self.columns.clear();
            self.blocks.push(None);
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
