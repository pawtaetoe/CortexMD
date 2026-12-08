// Import from Notion (docs/03 §6), desktop only. The zip is picked here, never named by the
// webview, and imported on a blocking thread into the side New page uses (Server while it is
// open, else Local). Each page is its own turn on the vault thread, so other work waits at
// most one page behind it.

use std::path::PathBuf;

use cortex_mcp::{Clock, SystemClock};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use vault_core::{ErrorCode, ImportTarget, Vault, VaultQueue};

use crate::AppState;
use crate::commands::{CommandError, CommandResult, human};
use crate::sides::Sides;

// The event the webview hears after each page: `{ done, total }`.
const PROGRESS: &str = "notion-import-progress";

// What an import did: its import page as the webview names it, the pages imported, and how
// many links, blocks and files its report lists.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotionImport {
    page: String,
    pages: usize,
    unresolved: usize,
    unsupported: usize,
    left_out: usize,
}

#[derive(Clone, Debug, Serialize)]
struct Progress {
    done: usize,
    total: usize,
}

// Runs each of an import's writes on the vault thread, waiting for it.
struct VaultThread(VaultQueue);

impl ImportTarget for VaultThread {
    type Error = CommandError;

    fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Vault) -> vault_core::Result<T> + Send + 'static,
    ) -> CommandResult<T> {
        Ok(tauri::async_runtime::block_on(self.0.run(work))??)
    }
}

// Asks for a Notion export zip; None if the user cancels.
async fn pick_zip(app: &AppHandle) -> Option<PathBuf> {
    let (picked, choice) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Choose a Notion export")
        .add_filter("Notion export", &["zip"]);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.pick_file(move |file| {
        let _ = picked.send(file);
    });
    choice.await.ok().flatten()?.into_path().ok()
}

// Picks a zip and imports it, telling the webview of each page done. Resolves to null when
// the picker is cancelled.
#[tauri::command]
pub async fn import_notion(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<NotionImport>> {
    let Ok(_importing) = state.importing.try_lock() else {
        return Err(CommandError::new(
            ErrorCode::Busy,
            "An import from Notion is already running. Wait for it to finish, then try again.",
        ));
    };
    let Some(zip) = pick_zip(&app).await else {
        return Ok(None);
    };
    let progress = move |done, total| {
        let _ = app.emit(PROGRESS, Progress { done, total });
    };
    import_on_device(&state.sides, zip, progress)
        .await
        .map(Some)
}

// Imports `zip` into the side New page uses, off the async workers.
async fn import_on_device(
    sides: &Sides,
    zip: PathBuf,
    progress: impl FnMut(usize, usize) + Send + 'static,
) -> CommandResult<NotionImport> {
    let side = sides.creating_side().await;
    let mut target = VaultThread(sides.get(&side).queue());
    let date = SystemClock.now().date;
    let imported = tauri::async_runtime::spawn_blocking(move || {
        vault_core::import_notion(&mut target, &zip, &date, &human(), progress)
    })
    .await
    .map_err(CommandError::internal)??;
    Ok(NotionImport {
        page: side.qualify(imported.page.as_str()),
        pages: imported.pages,
        unresolved: imported.unresolved,
        unsupported: imported.unsupported,
        left_out: imported.left_out,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::sync::{Arc, Mutex};

    use vault_core::{VaultPath, VaultService};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::sides::Side;

    fn opened(dir: &tempfile::TempDir, name: &str) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    fn export(dir: &tempfile::TempDir) -> PathBuf {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let pages = [
            (
                "Home 1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d.md",
                "# Home\n\nHi.\n",
            ),
            ("Trip 0f1e2d3c4b5a69788796a5b4c3d2e1f0.md", "# Trip\n"),
        ];
        for (name, text) in pages {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        let path = dir.path().join("export.zip");
        std::fs::write(&path, writer.finish().unwrap().into_inner()).unwrap();
        path
    }

    async fn listed(service: &VaultService) -> Vec<String> {
        let notes = service.run(|vault| vault.notes()).await.unwrap().unwrap();
        let mut paths: Vec<String> = notes.into_iter().map(|note| note.path).collect();
        paths.sort();
        paths
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_server_it_imports_into_local_telling_each_page() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hearing = Arc::clone(&heard);
        let imported = import_on_device(&sides, export(&dir), move |done, total| {
            hearing.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();
        let date = SystemClock.now().date;
        assert_eq!(imported.page, format!("notion-import-{date}.md"));
        assert_eq!((imported.pages, imported.left_out), (2, 0));
        assert_eq!(*heard.lock().unwrap(), [(0, 2), (1, 2), (2, 2)]);
        assert_eq!(listed(&sides.local).await.len(), 3);
        let home = VaultPath::parse(&format!("notion-import-{date}/home.md")).unwrap();
        let text = sides.local.run(move |vault| vault.read(&home)).await;
        assert!(
            String::from_utf8(text.unwrap().unwrap().0)
                .unwrap()
                .ends_with("Hi.\n")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_a_server_it_imports_into_the_server_side() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        let imported = import_on_device(&sides, export(&dir), |_, _| {})
            .await
            .unwrap();
        let (side, _) = Side::of(&imported.page);
        assert_eq!(side, Side::Server);
        assert_eq!(listed(&sides.server).await.len(), 3);
        assert!(listed(&sides.local).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_isnt_an_export_is_refused_in_plain_words() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "hello").unwrap();
        let refused = import_on_device(&sides, text, |_, _| {}).await.unwrap_err();
        assert_eq!(refused.code(), ErrorCode::PathInvalid);
        assert!(
            refused
                .message()
                .unwrap()
                .starts_with("That file isn’t a zip")
        );
        assert!(listed(&sides.local).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_vault_open_nothing_is_imported() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(
            VaultService::start(None).unwrap(),
            VaultService::start(None).unwrap(),
        )
        .unwrap();
        let refused = import_on_device(&sides, export(&dir), |_, _| {}).await;
        assert_eq!(refused.unwrap_err().code(), ErrorCode::NoVault);
    }
}
