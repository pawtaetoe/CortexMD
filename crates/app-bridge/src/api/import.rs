// Import from Notion (docs/03 §6): the window picks the export zip and hands its path here;
// app-core imports it into the side New page uses and emits `notion-import-progress` with
// `{ done, total }` after each page. Running it again on the same zip resumes.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{on_runtime, typed};

// What an import did: its import page, the pages brought in, and how many links, blocks and
// files its report lists as not carried over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotionImportDone {
    pub page: String,
    pub pages: u32,
    pub unresolved: u32,
    pub unsupported: u32,
    pub left_out: u32,
}

impl CortexApp {
    // Imports the export at `zip`; refused as busy while another import runs.
    pub async fn import_notion(&self, zip: String) -> Result<NotionImportDone, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let path = PathBuf::from(zip);
            let done = app.import_notion(async move { Some(path) }).await?;
            match done {
                Some(done) => typed(done),
                None => Err(BridgeError::internal("the import was given no zip")),
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    #[test]
    fn a_file_that_isnt_a_notion_export_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let zip = dir.path().join("export.zip");
        std::fs::write(&zip, b"not a zip").unwrap();
        let refused = runtime()
            .block_on(app.import_notion(zip.display().to_string()))
            .err()
            .unwrap();
        assert_ne!(refused.code, "INTERNAL");
        assert!(!refused.message.is_empty());
    }
}
