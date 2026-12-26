// One exported Notion page's Markdown as a CortexMD page body (docs/03 §6): links to pages
// become `[[path|Text]]`, files and images embeds, callouts `> [!INFO]`, toggles the editor's
// `<details>`, and the title and repeated property lines go, as frontmatter holds them.

use super::plan::{Plan, parent_dir};
use super::rows::Values;
use crate::attachments::attachment::{MAX_ATTACHMENT_BYTES, embed_line};
use crate::notes::projection::Tables;

const CALLOUT_HEADER: &str = "> [!INFO]";
// Tags the converter turns into blocks of the editor's own.
const HANDLED_TAGS: &[&str] = &["aside", "details", "summary"];

// Why a file stayed a plain link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftOut {
    TooLarge,
    Missing,
}

// How the converter reaches the export's files.
pub(crate) trait Files {
    // The size of the file named `entry`, or None if the export has none.
    fn size(&self, entry: &str) -> Option<u64>;
    // The `<id>.<ext>` the file named `entry`, shown as `name`, is stored as; None if it
    // couldn't be read.
    fn store(&mut self, entry: &str, name: &str) -> Option<String>;
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Converted {
    pub(crate) body: String,
    pub(crate) icon: Option<String>,
    // Each as written in the export.
    pub(crate) unresolved: Vec<String>,
    pub(crate) unsupported: Vec<String>,
    pub(crate) left_out: Vec<(String, LeftOut)>,
    pub(crate) files: usize,
}

// What the page being converted is: its file in the export, title and, for a database row,
// its row's values.
pub(crate) struct Page<'a> {
    pub(crate) entry: &'a str,
    pub(crate) title: &'a str,
    pub(crate) cells: &'a Values,
}

pub(crate) fn convert(text: &str, page: &Page, plan: &Plan, files: &mut dyn Files) -> Converted {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\0', "");
    let mut converted = Converted::default();
    let lines: Vec<&str> = text.lines().collect();
    let rest = without_title(&lines, page.title, &mut converted.icon);
    let rest = without_properties(rest, page.cells);
    let mut linked = Vec::new();
    let mut fence = None;
    let joined = rest.join("\n");
    let tables = Tables::of(&joined);
    let mut items = ListItems::default();
    let mut at = 0;
    for line in rest {
        let start = at;
        at += line.len() + 1;
        // A fenced block's own lines don't end a list item.
        let indent = match fence {
            Some(_) => 0,
            None => items.embed_indent(line),
        };
        let in_code = fence.is_some() || fence_marker(line).is_some();
        fence = after_fence(fence, line);
        if in_code {
            linked.push(line.to_string());
            continue;
        }
        let mut links = Links {
            page,
            plan,
            files: &mut *files,
            converted: &mut converted,
            tables: &tables,
            start,
        };
        linked.extend(links.line(line, indent));
    }
    let mut body = Vec::new();
    blocks(&linked, &mut body, &mut converted.unsupported);
    converted.body = trim_blank(&body).join("\n");
    converted
}

// The page's title as its `# Title` heading has it, as file names cut long titles short and
// drop some characters; `file_title` when it has none, or the heading adds only an icon.
pub(crate) fn full_title(text: &str, file_title: &str) -> String {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let heading = match heading(&lines) {
        (_, Some(heading)) if !heading.is_empty() && !heading.ends_with(file_title) => heading,
        _ => return file_title.to_owned(),
    };
    match heading.split_once(' ') {
        Some((icon, rest)) if is_emoji(icon) && !file_title.starts_with(icon) => rest.trim(),
        _ => heading,
    }
    .to_owned()
}

// The index of the first line that isn't blank, and its text if it is a `# Title`.
fn heading<'a>(lines: &[&'a str]) -> (usize, Option<&'a str>) {
    let start = blank_count(lines);
    let heading = lines
        .get(start)
        .and_then(|line| line.strip_prefix("# "))
        .map(str::trim);
    (start, heading)
}

// The lines after the leading `# Title`, when there is one. An emoji before the title is the
// page's icon.
fn without_title<'a, 'b>(
    lines: &'b [&'a str],
    title: &str,
    icon: &mut Option<String>,
) -> &'b [&'a str] {
    let (start, heading) = heading(lines);
    let Some(heading) = heading else {
        return &lines[start..];
    };
    if let Some(before) = heading.strip_suffix(title).map(str::trim)
        && is_emoji(before)
    {
        *icon = Some(before.to_owned());
    }
    &lines[start + 1..]
}

// Whether `text` is a short run of symbols with no letters or digits, as an emoji is.
fn is_emoji(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= 8
        && text
            .chars()
            .all(|c| !c.is_alphanumeric() && !c.is_ascii() && !c.is_whitespace())
}

// The lines after the `Column: value` lines Notion repeats at the top of a database row. It
// writes none for an empty value, so a line like one is then the page's own.
fn without_properties<'a, 'b>(lines: &'b [&'a str], cells: &Values) -> &'b [&'a str] {
    let blank = blank_count(lines);
    let properties = lines[blank..]
        .iter()
        .take_while(|line| property_line(line).is_some_and(|(key, _)| cells.contains_key(key)))
        .count();
    if properties == 0 {
        return lines;
    }
    &lines[blank + properties..]
}

// The values a page's leading property lines show for `columns`, the first being the title's.
pub(crate) fn property_values(text: &str, columns: &[String]) -> Values {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let (start, heading) = heading(&lines);
    let rest = &lines[start + usize::from(heading.is_some())..];
    let columns = columns.get(1..).unwrap_or_default();
    rest[blank_count(rest)..]
        .iter()
        .map_while(|line| property_line(line))
        .take_while(|(key, _)| columns.iter().any(|column| column == key))
        .map(|(key, value)| (key.to_owned(), value.trim_end().to_owned()))
        .collect()
}

fn property_line(line: &str) -> Option<(&str, &str)> {
    line.split_once(": ")
        .or_else(|| line.trim_end().strip_suffix(':').map(|key| (key, "")))
}

fn blank_count(lines: &[&str]) -> usize {
    lines
        .iter()
        .take_while(|line| line.trim().is_empty())
        .count()
}

fn fence_marker(line: &str) -> Option<&'static str> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") {
        Some("```")
    } else if trimmed.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

// The code fence open after `line`, given the one open before it.
fn after_fence(open: Option<&'static str>, line: &str) -> Option<&'static str> {
    match (open, fence_marker(line)) {
        (Some(open), Some(marker)) if marker == open => None,
        (None, Some(marker)) => Some(marker),
        (open, _) => open,
    }
}

// Where the text of each list item around a line starts, so an embed can stay in it.
#[derive(Default)]
struct ListItems {
    columns: Vec<usize>,
    // The items around each open `<details>` or `<aside>`, whose lines don't share theirs.
    outer: Vec<Vec<usize>>,
}

impl ListItems {
    // The indent of an embed from `line`, the lines being given in order.
    fn embed_indent(&mut self, line: &str) -> usize {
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
fn is_bare_item(line: &str) -> bool {
    let line = line.trim();
    list_marker(line).is_some_and(|marker| {
        let text = line.get(marker..).unwrap_or_default().trim();
        matches!(text, "" | "[ ]" | "[x]")
    })
}

// Rewrites the links of one line, outside code spans.
struct Links<'a, 'p> {
    page: &'a Page<'p>,
    plan: &'a Plan,
    files: &'a mut dyn Files,
    converted: &'a mut Converted,
    tables: &'a Tables,
    // Where the line starts in the text of `tables`.
    start: usize,
}

// What a link becomes: kept as written, replaced in its line, or an embed on its own line.
enum Rewrite {
    Keep,
    Inline(String),
    Block(String),
}

impl Links<'_, '_> {
    // The line's text, then any embeds it held, each a block of its own at `indent`.
    fn line(&mut self, line: &str, indent: usize) -> Vec<String> {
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

// Turns callouts and toggles into the editor's blocks, recursively, and lists the HTML
// blocks nothing turns into one.
fn blocks(lines: &[String], out: &mut Vec<String>, unsupported: &mut Vec<String>) {
    let mut index = 0;
    let mut fence = None;
    while index < lines.len() {
        let line = &lines[index];
        let trimmed = line.trim();
        let in_code = fence.is_some() || fence_marker(line).is_some();
        fence = after_fence(fence, line);
        if !in_code {
            if trimmed.starts_with("<aside")
                && let Some(end) = closing(lines, index, "aside")
            {
                callout(&lines[index..=end], out, unsupported);
                index = end + 1;
                continue;
            }
            if trimmed.starts_with("<details")
                && let Some(end) = closing(lines, index, "details")
                && let Some(()) = toggle(&lines[index..=end], out, unsupported)
            {
                index = end + 1;
                continue;
            }
            if let Some(tag) = html_tag(trimmed)
                && !HANDLED_TAGS.contains(&tag.as_str())
            {
                let shown = format!("<{tag}>");
                if !unsupported.contains(&shown) {
                    unsupported.push(shown);
                }
            }
        }
        out.push(line.clone());
        index += 1;
    }
}

// The line closing the `<tag>` block opened on line `start`, counting nested ones and
// skipping code.
fn closing(lines: &[String], start: usize, tag: &str) -> Option<usize> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut depth = 0;
    let mut fence = None;
    for (index, line) in lines.iter().enumerate().skip(start) {
        let in_code = fence.is_some() || fence_marker(line).is_some();
        fence = after_fence(fence, line);
        if in_code {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with(&open) {
            depth += 1;
        }
        if trimmed.ends_with(&close) {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

// `<aside>`…`</aside>` as `> [!INFO]`, its icon (an emoji or an `<img>`) dropped.
fn callout(lines: &[String], out: &mut Vec<String>, unsupported: &mut Vec<String>) {
    let inner = inner_lines(lines, "aside");
    let mut inner: Vec<String> = dedent(trim_blank(&inner));
    if inner
        .first()
        .is_some_and(|line| line.trim_start().starts_with("<img"))
    {
        inner.remove(0);
        inner = trim_blank(&inner).to_vec();
    }
    if let Some(first) = inner.first_mut() {
        let trimmed = first.trim_start();
        if let Some((icon, rest)) = trimmed.split_once(char::is_whitespace)
            && is_emoji(icon)
        {
            *first = rest.trim_start().to_owned();
        } else if is_emoji(trimmed) {
            first.clear();
        }
    }
    let mut body = Vec::new();
    blocks(trim_blank(&inner), &mut body, unsupported);
    out.push(CALLOUT_HEADER.to_owned());
    for line in body {
        out.push(match line.is_empty() {
            true => ">".to_owned(),
            false => format!("> {line}"),
        });
    }
}

// `<details>` with its `<summary>` as the editor writes a toggle; None when it has no summary.
fn toggle(lines: &[String], out: &mut Vec<String>, unsupported: &mut Vec<String>) -> Option<()> {
    let inner = inner_lines(lines, "details");
    let start = inner.iter().position(|line| !line.trim().is_empty())?;
    let first = inner[start].trim();
    let rest = first.strip_prefix("<summary>")?;
    let (summary, after) = rest.split_once("</summary>")?;
    let mut body = Vec::new();
    if !after.trim().is_empty() {
        body.push(after.trim().to_owned());
    }
    body.extend(inner[start + 1..].iter().cloned());
    let body = dedent(trim_blank(&body));
    let mut converted = Vec::new();
    blocks(&body, &mut converted, unsupported);
    out.push("<details>".to_owned());
    out.push(format!("<summary>{}</summary>", summary.trim()));
    out.push(String::new());
    if !converted.is_empty() {
        out.extend(converted);
        out.push(String::new());
    }
    out.push("</details>".to_owned());
    Some(())
}

// The lines between `<tag …>` and `</tag>`, keeping text on the same lines as either.
fn inner_lines(lines: &[String], tag: &str) -> Vec<String> {
    let mut inner: Vec<String> = lines.to_vec();
    let close = format!("</{tag}>");
    if let Some(first) = inner.first_mut() {
        let trimmed = first.trim_start();
        let after = trimmed.find('>').map_or("", |end| &trimmed[end + 1..]);
        *first = after.to_owned();
    }
    if let Some(last) = inner.last_mut() {
        let trimmed = last.trim_end();
        *last = trimmed.strip_suffix(&close).unwrap_or(trimmed).to_owned();
    }
    inner
}

// The lowercase tag name of an HTML block starting `line`, if it is one.
fn html_tag(line: &str) -> Option<String> {
    let rest = line.strip_prefix('<')?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let after = rest[name.len()..].chars().next();
    let ends_tag =
        matches!(after, None | Some('>' | '/')) || after.is_some_and(char::is_whitespace);
    let starts_alpha = name.starts_with(|c: char| c.is_ascii_alphabetic());
    (starts_alpha && ends_tag).then(|| name.to_lowercase())
}

// Lines without the leading and trailing blank ones.
fn trim_blank(lines: &[String]) -> &[String] {
    let start = lines
        .iter()
        .position(|line| !line.trim().is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map_or(start, |end| end + 1);
    &lines[start..end]
}

// Lines with the indent they all share taken off.
fn dedent(lines: &[String]) -> Vec<String> {
    let indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|line| line.get(indent..).unwrap_or(line.trim_start()).to_owned())
        .collect()
}
