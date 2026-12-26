// An exported Notion page's Markdown links, rewritten as page links and embeds.

use super::list_items::is_bare_item;
use super::markdown::{Converted, Files, LeftOut, Page};
use super::plan::{Plan, parent_dir};
use crate::attachments::attachment::{MAX_ATTACHMENT_BYTES, embed_line};
use crate::notes::projection::Tables;

// Rewrites the links of one line, outside code spans.
pub(super) struct Links<'a, 'p> {
    pub(super) page: &'a Page<'p>,
    pub(super) plan: &'a Plan,
    pub(super) files: &'a mut dyn Files,
    pub(super) converted: &'a mut Converted,
    pub(super) tables: &'a Tables,
    // Where the line starts in the text of `tables`.
    pub(super) start: usize,
}

// What a link becomes: kept as written, replaced in its line, or an embed on its own line.
enum Rewrite {
    Keep,
    Inline(String),
    Block(String),
}

impl Links<'_, '_> {
    // The line's text, then any embeds it held, each a block of its own at `indent`.
    pub(super) fn line(&mut self, line: &str, indent: usize) -> Vec<String> {
        let mut out = String::new();
        let mut embeds = Vec::new();
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if c == '`' {
                let span = code_span(rest);
                out.push_str(&rest[..span]);
                rest = &rest[span..];
                continue;
            }
            if c == '\\' {
                let escaped: usize = rest.chars().take(2).map(char::len_utf8).sum();
                out.push_str(&rest[..escaped]);
                rest = &rest[escaped..];
                continue;
            }
            if let Some((link, len)) = parse_link(rest) {
                match self.rewrite(&link) {
                    Rewrite::Keep => out.push_str(&rest[..len]),
                    Rewrite::Inline(text) => out.push_str(&text),
                    Rewrite::Block(embed) => embeds.push(embed),
                }
                rest = &rest[len..];
                continue;
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        if embeds.is_empty() {
            return vec![out];
        }
        let mut lines = Vec::new();
        let mut embeds = embeds.into_iter();
        let text = out.trim();
        if matches!(text, "-" | "*" | "+") {
            // A bullet reads an embed as its own first line.
            let first = embeds.next().unwrap_or_default();
            lines.push(format!("{} {first}", out.trim_end()));
        } else if is_bare_item(text) {
            // A numbered or task item doesn't, and a blank line would end an empty one.
            lines.push(out);
        } else if !text.is_empty() {
            lines.push(out.trim_end().to_owned());
            lines.push(String::new());
        }
        for (index, embed) in embeds.enumerate() {
            if index > 0 {
                lines.push(String::new());
            }
            lines.push(format!("{:indent$}{embed}", ""));
        }
        lines
    }

    fn rewrite(&mut self, link: &Link) -> Rewrite {
        let Some(target) = relative_target(link.target) else {
            return Rewrite::Keep;
        };
        let decoded = percent_decode(target);
        let Some(entry) = resolve(parent_dir(self.page.entry), &decoded) else {
            self.converted.unresolved.push(decoded);
            return Rewrite::Keep;
        };
        let lower = entry.to_lowercase();
        if lower.ends_with(".md") || lower.ends_with(".csv") {
            return self.page_link(link, &decoded, &entry);
        }
        let name = entry.rsplit('/').next().unwrap_or(&entry).to_owned();
        let left_out = match self.files.size(&entry) {
            Some(size) if size > MAX_ATTACHMENT_BYTES as u64 => LeftOut::TooLarge,
            Some(_) => match self.files.store(&entry, &name) {
                Some(stored) => {
                    self.converted.files += 1;
                    return Rewrite::Block(embed_line(&stored, Some(&name)));
                }
                None => LeftOut::Missing,
            },
            None => LeftOut::Missing,
        };
        self.converted.left_out.push((name.clone(), left_out));
        match link.image {
            // An image left out becomes a plain link to it.
            true => Rewrite::Inline(format!("[{name}]({})", link.target)),
            false => Rewrite::Keep,
        }
    }

    fn page_link(&mut self, link: &Link, decoded: &str, entry: &str) -> Rewrite {
        let node = self
            .plan
            .linked(decoded, entry)
            .map(|at| &self.plan.nodes[at]);
        let Some((node, slug)) = node.and_then(|node| Some((node, node.slug()?))) else {
            self.converted.unresolved.push(decoded.to_owned());
            return Rewrite::Keep;
        };
        let text = link_text(link.text);
        let text = if text.is_empty() { &node.title } else { &text };
        let link = format!("{slug}|{}", link_text(text));
        let link = self.tables.fitted(&link, self.start);
        Rewrite::Inline(format!("[[{link}]]"))
    }
}

struct Link<'a> {
    image: bool,
    text: &'a str,
    target: &'a str,
}

// `[text](target)` or `![text](target)` at the start of `text`, and its length.
fn parse_link(text: &str) -> Option<(Link<'_>, usize)> {
    let image = text.starts_with("![");
    let open = if image { 2 } else { 1 };
    if !image && !text.starts_with('[') {
        return None;
    }
    let close = matching(text, open, '[', ']')?;
    let after = &text[close + 1..];
    if !after.starts_with('(') {
        return None;
    }
    let target_start = close + 2;
    let target_end = matching(text, target_start, '(', ')')?;
    let raw = text[target_start..target_end].trim();
    let target = match raw
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        Some(inner) => inner,
        None => raw.split_whitespace().next().unwrap_or(""),
    };
    let link = Link {
        image,
        text: &text[open..close],
        target,
    };
    Some((link, target_end + 1))
}

// The byte index of the bracket closing one opened just before `from`, skipping escapes.
fn matching(text: &str, from: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    let mut escaped = false;
    for (offset, c) in text[from..].char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == open => depth += 1,
            c if c == close && depth == 0 => return Some(from + offset),
            c if c == close => depth -= 1,
            _ => {}
        }
    }
    None
}

// The length of the code span at the start of `text`, or of its backticks if never closed.
fn code_span(text: &str) -> usize {
    let ticks = text.bytes().take_while(|&byte| byte == b'`').count();
    let fence = &text[..ticks];
    match text[ticks..].find(fence) {
        Some(end) => ticks + end + ticks,
        None => ticks,
    }
}

// A link target pointing inside the export, without its query or fragment; None for web
// links, anchors and absolute paths.
fn relative_target(target: &str) -> Option<&str> {
    let has_scheme = target
        .split_once(':')
        .is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.chars().all(is_scheme_char));
    if target.is_empty() || has_scheme || target.starts_with(['#', '/']) {
        return None;
    }
    let end = target.find(['?', '#']).unwrap_or(target.len());
    Some(&target[..end]).filter(|target| !target.is_empty())
}

fn is_scheme_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')
}

// `%XX` escapes decoded; an invalid escape stays as written.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes.get(index + 1..index + 3).and_then(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        });
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

// `target` from the folder `dir`, `.` and `..` resolved; None if it climbs out of the export.
fn resolve(dir: &str, target: &str) -> Option<String> {
    let mut segments: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            part => segments.push(part),
        }
    }
    let joined = segments.join("/");
    Some(unicode_normalization::UnicodeNormalization::nfc(joined.as_str()).collect())
}

// Link text that can't close or split a `[[...|...]]` link.
fn link_text(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | '|'))
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}
