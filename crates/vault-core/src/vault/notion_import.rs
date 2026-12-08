// The vault's side of a Notion import (docs/03 §6): the import page and its resume record,
// and each imported page written with its files in one commit.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Vault, attachment_name, numbered_paths, taken};
use crate::error::{Result, VaultError};
use crate::import::{NotionPage, import_page_markdown};
use crate::notes::actor::Actor;
use crate::notes::calendar::is_date;
use crate::notes::envelope::Envelope;
use crate::notes::folder::CORTEX_DIR;
use crate::notes::path::VaultPath;
use crate::notes::policy::AgentOp;
use crate::notes::schema::check_frontmatter;
use crate::store::atomic_fs::write_atomic;
use crate::store::writer::{is_free, read_file};

// `.cortex/imports/<zip sha-256>.json`, naming the import page of each zip imported.
const IMPORTS_DIR: &str = "imports";

#[derive(Serialize, Deserialize)]
struct ImportRecord {
    page: String,
}

impl Vault {
    // The import page for the zip hashed `key` (64 hex digits): the one an earlier import of
    // it made, while still there, else a new top-level page titled for `date`.
    pub(crate) fn notion_import_page(
        &mut self,
        key: &str,
        date: &str,
        actor: &Actor,
    ) -> Result<VaultPath> {
        self.writer()?;
        let valid_key = key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !valid_key || !is_date(date) {
            return Err(VaultError::PathInvalid {
                path: key.to_owned(),
                reason: "an import needs the zip's hash and a YYYY-MM-DD date",
            });
        }
        let record = self.import_record(key);
        if let Some(page) = recorded_page(&record)
            && read_file(&self.root, &page).is_ok()
        {
            return Ok(page);
        }
        let markdown = import_page_markdown(date)?;
        let base = format!("notion-import-{date}");
        for path in numbered_paths("", base.clone()) {
            let path = path?;
            match self.save(&path, markdown.as_bytes(), None, actor) {
                Err(VaultError::AlreadyExists(_)) => continue,
                Err(error) => return Err(error),
                Ok(_) => {
                    let saved = ImportRecord {
                        page: path.as_str().to_owned(),
                    };
                    let json = serde_json::to_vec(&saved).map_err(std::io::Error::other)?;
                    write_atomic(&record, &json)?;
                    return Ok(path);
                }
            }
        }
        Err(taken("", &base))
    }

    // Whether each planned page is still to write: its path is free. None (no path) is not.
    pub(crate) fn missing_notion_pages(&self, paths: &[Option<VaultPath>]) -> Result<Vec<bool>> {
        paths
            .iter()
            .map(|path| match path {
                Some(path) => is_free(&self.root, path),
                None => Ok(false),
            })
            .collect()
    }

    // Writes a planned page with the files it embeds in one commit; false if a page is
    // already at its path, which is left as it is.
    pub(crate) fn write_notion_page(&mut self, page: NotionPage, actor: &Actor) -> Result<bool> {
        let mut markdown = page.markdown;
        let mut written = HashSet::new();
        let mut files = Vec::new();
        for file in &page.files {
            let (path, is_new) =
                self.hashed_attachment_slot(&file.hash, &file.bytes, Some(&file.name))?;
            let name = attachment_name(&path);
            if name != file.stored {
                for end in ["|", "]]"] {
                    let (from, to) = (
                        format!("![[{}{end}", file.stored),
                        format!("![[{name}{end}"),
                    );
                    markdown = markdown.replace(&from, &to);
                }
            }
            if is_new && written.insert(path.clone()) {
                files.push((path, file.bytes.as_slice()));
            }
        }
        check_frontmatter(&page.path, &markdown, None)?;
        match self.store_with_note(&page.path, None, files, markdown, actor) {
            Err(VaultError::AlreadyExists(_)) => Ok(false),
            result => result.map(|_| true),
        }
    }

    // Puts `body` in the import page, keeping its frontmatter.
    pub(crate) fn finish_notion_import(
        &mut self,
        page: &VaultPath,
        body: &str,
        actor: &Actor,
    ) -> Result<()> {
        let edit = |text: &str| {
            let envelope = Envelope::split(text);
            Ok(Some(Envelope { body, ..envelope }.assemble()))
        };
        self.edit_retrying(page, AgentOp::PatchReplace, actor, edit)?;
        Ok(())
    }

    fn import_record(&self, key: &str) -> PathBuf {
        self.root
            .join(CORTEX_DIR)
            .join(IMPORTS_DIR)
            .join(format!("{key}.json"))
    }
}

// The page an import record names, if it reads as one.
fn recorded_page(record: &std::path::Path) -> Option<VaultPath> {
    let bytes = fs::read(record).ok()?;
    let saved: ImportRecord = serde_json::from_slice(&bytes).ok()?;
    VaultPath::parse(&saved.page).ok()
}
