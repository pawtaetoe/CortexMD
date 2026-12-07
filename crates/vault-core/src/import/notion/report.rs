// The import page (docs/03 §6, Import Page and Report): its title, and its body linking each
// top-level imported page, then what the import couldn't bring over and where.

use super::markdown::{Converted, LeftOut};
use super::plan::Plan;
use crate::attachments::attachment::MAX_ATTACHMENT_BYTES;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const BYTES_PER_MB: usize = 1024 * 1024;

// What the import found, page by page (`usize`: the page's index in the plan).
#[derive(Default)]
pub(crate) struct Report {
    pub(crate) pages: usize,
    pub(crate) databases: usize,
    pub(crate) files: usize,
    pub(crate) unresolved: Vec<(usize, String)>,
    pub(crate) unsupported: Vec<(usize, String)>,
    pub(crate) left_out: Vec<(usize, String, LeftOut)>,
    // Pages nested too deeply for a vault path.
    pub(crate) too_deep: Vec<usize>,
}

impl Report {
    pub(crate) fn add(&mut self, page: usize, is_database: bool, converted: Converted) {
        match is_database {
            true => self.databases += 1,
            false => self.pages += 1,
        }
        self.files += converted.files;
        let at = |items: Vec<String>| items.into_iter().map(move |item| (page, item));
        self.unresolved.extend(at(converted.unresolved));
        self.unsupported.extend(at(converted.unsupported));
        self.left_out.extend(
            converted
                .left_out
                .into_iter()
                .map(|(name, why)| (page, name, why)),
        );
    }

    // Files left out of the import, counting pages nested too deeply as left out too.
    pub(crate) fn left_out_count(&self) -> usize {
        self.left_out.len() + self.too_deep.len()
    }
}

// "Notion import, 8 Dec 2026" for `date` (`YYYY-MM-DD`).
pub(crate) fn import_title(date: &str) -> String {
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next(), parts.next(), parts.next());
    let month = month
        .and_then(|month| month.parse::<usize>().ok())
        .and_then(|month| MONTHS.get(month.checked_sub(1)?));
    let day = day.and_then(|day| day.parse::<u32>().ok());
    match (year, month, day) {
        (Some(year), Some(month), Some(day)) => format!("Notion import, {day} {month} {year}"),
        _ => format!("Notion import, {date}"),
    }
}

// The body an unfinished import page shows until the import ends.
pub(crate) const UNFINISHED: &str =
    "This import hasn’t finished. Import the same Notion zip again to finish it.";

pub(crate) fn import_body(plan: &Plan, report: &Report) -> String {
    let mut body = String::new();
    for &root in &plan.roots {
        if let Some(link) = page_link(plan, root) {
            body.push_str(&link);
            body.push_str("\n\n");
        }
    }
    body.push_str("## Report\n\n");
    body.push_str(&format!(
        "{} pages and {} databases imported, with {} files. {} links unresolved, {} blocks unsupported, {} left out.\n",
        report.pages,
        report.databases,
        report.files,
        report.unresolved.len(),
        report.unsupported.len(),
        report.left_out_count(),
    ));
    section(
        &mut body,
        "Unresolved links",
        plan,
        &report.unresolved,
        code,
    );
    section(
        &mut body,
        "Unsupported blocks",
        plan,
        &report.unsupported,
        code,
    );
    let left_out: Vec<(usize, String)> = report
        .left_out
        .iter()
        .map(|(page, name, why)| (*page, left_out_text(name, *why)))
        .chain(report.too_deep.iter().map(|&page| {
            let title = &plan.nodes[page].title;
            let inside = plan.nodes[page].parent.unwrap_or(page);
            (
                inside,
                format!("the page “{title}”, nested too deeply to fit a path"),
            )
        }))
        .collect();
    section(&mut body, "Left out", plan, &left_out, str::to_owned);
    body
}

fn section(
    body: &mut String,
    heading: &str,
    plan: &Plan,
    items: &[(usize, String)],
    shown: impl Fn(&str) -> String,
) {
    body.push_str(&format!("\n### {heading}\n\n"));
    if items.is_empty() {
        body.push_str("None.\n");
        return;
    }
    for (page, item) in items {
        let on = page_link(plan, *page).unwrap_or_else(|| plan.nodes[*page].title.clone());
        body.push_str(&format!("- {on}: {}\n", shown(item)));
    }
}

fn left_out_text(name: &str, why: LeftOut) -> String {
    match why {
        LeftOut::TooLarge => format!(
            "{name}, over the {} MB limit",
            MAX_ATTACHMENT_BYTES / BYTES_PER_MB
        ),
        LeftOut::Missing => format!("{name}, missing from the zip"),
    }
}

// `[[path|Title]]` for an imported page; None if it has no path.
pub(crate) fn page_link(plan: &Plan, page: usize) -> Option<String> {
    let node = &plan.nodes[page];
    let title: String = node
        .title
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | '|'))
        .collect();
    node.slug().map(|slug| format!("[[{slug}|{title}]]"))
}

fn code(text: &str) -> String {
    match text.contains('`') {
        true => text.to_owned(),
        false => format!("`{text}`"),
    }
}
