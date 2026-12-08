// Notion import (docs/03 §6): a "Markdown & CSV" export zip written under one new import
// page. Every page's path is planned first; then each page, with its files, is its own commit,
// so an app can run each write on its vault thread in turn and nothing waits long behind it.

mod archive;
mod csv;
mod markdown;
mod plan;
mod report;
#[cfg(test)]
mod tests;

use std::path::Path;

use serde_norway::Value;

use self::archive::Archive;
use self::markdown::{Files, LeftOut, Page};
use self::plan::Plan;
use self::report::Report;
use crate::attachments::attachment::MAX_ATTACHMENT_BYTES;
use crate::error::{Result, VaultError};
use crate::notes::actor::Actor;
use crate::notes::envelope::edit_frontmatter;
use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;
use crate::vault::{Vault, attachment_id};

// Where an import's writes run: on the vault itself, or queued to the app's vault thread.
pub trait ImportTarget {
    type Error: From<VaultError>;

    fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> Result<T> + Send + 'static,
    ) -> std::result::Result<T, Self::Error>;
}

impl ImportTarget for Vault {
    type Error = VaultError;

    fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        work(self)
    }
}

// What an import did: its import page, the pages imported, and how many links, blocks and
// files (or pages too deeply nested) its report lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotionImported {
    pub page: VaultPath,
    pub pages: usize,
    pub unresolved: usize,
    pub unsupported: usize,
    pub left_out: usize,
}

// A page ready to write, with the files it embeds.
pub(crate) struct NotionPage {
    pub(crate) path: VaultPath,
    pub(crate) markdown: String,
    pub(crate) files: Vec<StoredFile>,
}

pub(crate) struct StoredFile {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) hash: RevHash,
    // The `<id>.<ext>` the page's embed names, which the vault may number if taken.
    pub(crate) stored: String,
}

// Imports the export at `zip` under a new import page titled for `date` (`YYYY-MM-DD`), or
// finishes the import of the same zip an earlier run left. `progress(done, total)` hears
// after each page.
pub fn import_notion<T: ImportTarget>(
    target: &mut T,
    zip: &Path,
    date: &str,
    actor: &Actor,
    mut progress: impl FnMut(usize, usize),
) -> std::result::Result<NotionImported, T::Error> {
    let mut archive = Archive::open(zip)?;
    let mut plan = Plan::build(&mut archive)?;
    let (key, day, who) = (archive.hash().to_owned(), date.to_owned(), actor.clone());
    let page = target.run(move |vault| vault.notion_import_page(&key, &day, &who))?;
    plan.place(page.as_str().trim_end_matches(".md"));
    let paths: Vec<Option<VaultPath>> = plan.nodes.iter().map(|node| node.path.clone()).collect();
    let missing = target.run(move |vault| vault.missing_notion_pages(&paths))?;
    let total = plan.nodes.len();
    progress(0, total);
    let mut report = Report::default();
    for (index, write) in missing.into_iter().enumerate() {
        if let Some(prepared) = prepare(&mut archive, &plan, index, write, &mut report)? {
            let who = actor.clone();
            target.run(move |vault| vault.write_notion_page(prepared, &who))?;
        }
        progress(index + 1, total);
    }
    let body = report::import_body(&plan, &report);
    let (done, who) = (page.clone(), actor.clone());
    target.run(move |vault| vault.finish_notion_import(&done, &body, &who))?;
    Ok(NotionImported {
        page,
        pages: report.pages + report.databases,
        unresolved: report.unresolved.len(),
        unsupported: report.unsupported.len(),
        left_out: report.left_out_count(),
    })
}

// Converts page `index`, adding what it couldn't bring over to `report`; with `write`, returns
// it ready to write, its files read from the export.
fn prepare(
    archive: &mut Archive,
    plan: &Plan,
    index: usize,
    write: bool,
    report: &mut Report,
) -> Result<Option<NotionPage>> {
    let node = &plan.nodes[index];
    let Some(path) = node.path.clone() else {
        report.too_deep.push(index);
        return Ok(None);
    };
    let text = match &node.md {
        Some(md) if archive.size(md) > Some(MAX_ATTACHMENT_BYTES as u64) => {
            let name = md.rsplit('/').next().unwrap_or(md).to_owned();
            report.left_out.push((index, name, LeftOut::TooLarge));
            String::new()
        }
        Some(md) => String::from_utf8_lossy(&archive.read(md)?).into_owned(),
        None => String::new(),
    };
    let columns = node
        .parent
        .map(|parent| &plan.nodes[parent])
        .filter(|parent| parent.is_database)
        .map_or(&[][..], |parent| &parent.columns[..]);
    let page = Page {
        entry: node.md.as_deref().unwrap_or_default(),
        title: &node.title,
        columns,
    };
    let mut reader = Reader {
        archive,
        write,
        files: Vec::new(),
    };
    let converted = markdown::convert(&text, &page, plan, &mut reader);
    let files = reader.files;
    let icon = converted.icon.clone();
    let body = converted.body.clone();
    report.add(index, node.is_database, converted);
    if !write {
        return Ok(None);
    }
    let mut edits: Vec<(&str, Option<Value>)> = vec![
        ("title", Some(Value::from(node.title.as_str()))),
        ("type", Some(Value::from("entity"))),
        ("author", Some(Value::from("human"))),
        ("write_policy", Some(Value::from("hybrid"))),
    ];
    if let Some(icon) = icon {
        edits.push(("icon", Some(Value::String(icon))));
    }
    for (key, value) in &node.properties {
        if let Some(key) = key.as_str() {
            edits.push((key, Some(value.clone())));
        }
    }
    Ok(Some(NotionPage {
        path,
        markdown: with_frontmatter(&edits, &body)?,
        files,
    }))
}

// The import page as first written, titled for `date`, until the import ends.
pub(crate) fn import_page_markdown(date: &str) -> Result<String> {
    let title = report::import_title(date);
    let edits = [
        ("title", Some(Value::String(title))),
        ("author", Some(Value::from("human"))),
        ("write_policy", Some(Value::from("hybrid"))),
    ];
    with_frontmatter(&edits, report::UNFINISHED)
}

fn with_frontmatter(edits: &[(&str, Option<Value>)], body: &str) -> Result<String> {
    let block = edit_frontmatter("", edits)?;
    Ok(match body.trim_end_matches('\n') {
        "" => block,
        body => format!("{block}{body}\n"),
    })
}

// Reads the files a page embeds out of the export; for a page not being written, only
// checks they are there.
struct Reader<'a> {
    archive: &'a mut Archive,
    write: bool,
    files: Vec<StoredFile>,
}

impl Files for Reader<'_> {
    fn size(&self, entry: &str) -> Option<u64> {
        self.archive.size(entry)
    }

    fn store(&mut self, entry: &str, name: &str) -> Option<String> {
        if !self.write {
            return Some(String::new());
        }
        let bytes = self.archive.read(entry).ok()?;
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return None;
        }
        let hash = RevHash::of(&bytes);
        let (id, ext) = attachment_id(&hash, &bytes, Some(name));
        let stored = format!("{id}.{ext}");
        self.files.push(StoredFile {
            name: name.to_owned(),
            bytes,
            hash,
            stored: stored.clone(),
        });
        Some(stored)
    }
}
