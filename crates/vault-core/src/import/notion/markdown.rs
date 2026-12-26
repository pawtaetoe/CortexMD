// One exported Notion page's Markdown as a CortexMD page body (docs/03 §6): links to pages
// become `[[path|Text]]`, files and images embeds, callouts `> [!INFO]`, toggles the editor's
// `<details>`, and the title and repeated property lines go, as frontmatter holds them.

use std::borrow::Cow;

use super::links::Links;
use super::list_items::ListItems;
use super::plan::Plan;
use super::rows::Values;
use crate::index::code::{closes_fence, opened_fence};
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
    let text = spaced_indents(&text);
    let mut converted = Converted::default();
    let lines: Vec<&str> = text.lines().collect();
    let rest = without_title(&lines, page.title, &mut converted.icon);
    let rest = without_properties(rest, page.cells);
    let mut linked = Vec::new();
    let mut fences = Fences::default();
    let joined = rest.join("\n");
    let tables = Tables::of(&joined);
    let mut items = ListItems::default();
    let mut at = 0;
    for line in rest {
        let start = at;
        at += line.len() + 1;
        // A fenced block's own lines don't end a list item.
        let indent = match fences.are_open() {
            true => 0,
            false => items.embed_indent(line),
        };
        if fences.next_is_code(line) {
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
// Read to the first blank line, past the further lines of a long value.
pub(crate) fn property_values(text: &str, columns: &[String]) -> Values {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let (start, heading) = heading(&lines);
    let rest = &lines[start + usize::from(heading.is_some())..];
    let columns = columns.get(1..).unwrap_or_default();
    let known = |line| property_line(line).filter(|(key, _)| columns.iter().any(|c| c == key));
    let block = &rest[blank_count(rest)..];
    // A block starting with anything else is the page's own text.
    if block.first().copied().and_then(known).is_none() {
        return Values::new();
    }
    block
        .iter()
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| known(line))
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

// The mark and length of the code fence `line` opens, however far it is set in.
fn fence_marker(line: &str) -> Option<(char, usize)> {
    opened_fence(line.trim_start())
}

// The code fence open after `line`, given the one open before it.
fn after_fence(open: Option<(char, usize)>, line: &str) -> Option<(char, usize)> {
    match open {
        Some(fence) => (!closes_fence(line.trim_start(), fence)).then_some(fence),
        None => fence_marker(line),
    }
}

// The code fence open so far, read two ways: code showing a code block may end at either.
#[derive(Default)]
struct Fences {
    // Ended by a proper closing fence.
    proper: Option<(char, usize)>,
    // Ended by the next line starting with the same mark.
    paired: Option<&'static str>,
}

impl Fences {
    fn are_open(&self) -> bool {
        self.proper.is_some() && self.paired.is_some()
    }

    // Whether `line`, the next one, is code or a fence both ways. In doubt it is text, as a
    // picture taken for code is lost.
    fn next_is_code(&mut self, line: &str) -> bool {
        let text = line.trim_start();
        let marker = ["```", "~~~"]
            .into_iter()
            .find(|marker| text.starts_with(marker));
        let proper = self.proper.is_some() || fence_marker(line).is_some();
        let paired = self.paired.is_some() || marker.is_some();
        self.proper = after_fence(self.proper, line);
        self.paired = match (self.paired, marker) {
            (Some(open), Some(marker)) if marker == open => None,
            (open, marker) => open.or(marker),
        };
        proper && paired
    }
}

// Leading tabs as spaces, as md-codec's numbered items would count a tab as one column.
// Fenced code keeps the tabs past its fence's own indent.
fn spaced_indents(text: &str) -> String {
    let mut fence = None;
    let mut fence_columns = 0;
    let lines: Vec<Cow<str>> = text
        .split('\n')
        .map(|line| {
            let limit = match fence {
                Some(_) => fence_columns,
                None => usize::MAX,
            };
            let (columns, rest) = split_indent(line, limit);
            if fence.is_none() {
                fence_columns = columns;
            }
            fence = after_fence(fence, line);
            match line[..line.len() - rest.len()].contains('\t') {
                true => Cow::Owned(" ".repeat(columns) + rest),
                false => Cow::Borrowed(line),
            }
        })
        .collect();
    lines.join("\n")
}

// The width of `line`'s indent, up to `limit` columns, and what follows it. A tab reaches the
// next multiple of 4.
fn split_indent(line: &str, limit: usize) -> (usize, &str) {
    let mut columns = 0;
    for (at, c) in line.char_indices() {
        let next = match c {
            '\t' => columns / 4 * 4 + 4,
            ' ' => columns + 1,
            _ => return (columns, &line[at..]),
        };
        if next > limit {
            return (columns, &line[at..]);
        }
        columns = next;
    }
    (columns, "")
}

// Turns callouts and toggles into the editor's blocks, recursively, and lists the HTML
// blocks nothing turns into one.
fn blocks(lines: &[String], out: &mut Vec<String>, unsupported: &mut Vec<String>) {
    let mut index = 0;
    let mut fences = Fences::default();
    while index < lines.len() {
        let line = &lines[index];
        let trimmed = line.trim();
        if !fences.next_is_code(line) {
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
    let mut fences = Fences::default();
    for (index, line) in lines.iter().enumerate().skip(start) {
        if fences.next_is_code(line) {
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
