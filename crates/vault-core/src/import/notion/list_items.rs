// The list items around a line of an exported Notion page, so an embed can stay in one.

// Where the text of each list item around a line starts, so an embed can stay in it.
#[derive(Default)]
pub(super) struct ListItems {
    columns: Vec<usize>,
    // The items around each open `<details>` or `<aside>`, whose lines don't share theirs.
    outer: Vec<Vec<usize>>,
}

impl ListItems {
    // The indent of an embed from `line`, the lines being given in order.
    pub(super) fn embed_indent(&mut self, line: &str) -> usize {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return 0;
        }
        if trimmed.starts_with("</details") || trimmed.starts_with("</aside") {
            self.columns = self.outer.pop().unwrap_or_default();
            return 0;
        }
        let indent = line.len() - line.trim_start().len();
        while self.columns.last().is_some_and(|&column| column > indent) {
            self.columns.pop();
        }
        if let Some(marker) = list_marker(line.trim_start()) {
            self.columns.push(indent + marker);
        }
        let embed = self.columns.last().copied().unwrap_or(indent);
        if trimmed.starts_with("<details") || trimmed.starts_with("<aside") {
            self.outer.push(std::mem::take(&mut self.columns));
        }
        if trimmed.ends_with("</details>") || trimmed.ends_with("</aside>") {
            self.columns = self.outer.pop().unwrap_or_default();
        }
        embed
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
