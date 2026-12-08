// The app as Flutter holds it: app-core's `App` started on the bridge's runtime, its
// commands as async methods, and its events as a stream.

use std::path::PathBuf;
use std::sync::Arc;

use app_core::sides::Side;
use app_core::{App, AppPaths};
use flutter_rust_bridge::frb;

use crate::api::page::PageDoc;
use crate::api::tree::{SideKind, SideTree};
use crate::blocks::blocks_of;
use crate::core_calls::{
    Binned, Created, Found, ListedNote, NoteBody, ServerActive, on_runtime, stores, typed,
};
use crate::events::DartEvents;
use crate::frb_generated::StreamSink;
use crate::page_tree::{Listed, side_tree};
use crate::runtime::runtime;

// Where the app keeps things on this device, from the platform's folders (path_provider).
// - `default_vault`: `<home>/CortexMD` on desktop, inside `data_dir` on mobile.
pub struct StartPaths {
    pub data_dir: String,
    pub cache_dir: String,
    pub home: Option<String>,
    pub default_vault: String,
}

// An app-core event: its name and its JSON payload.
pub struct AppEvent {
    pub name: String,
    pub payload: String,
}

// A failed command, in words for the user; `code` is vault-core's error code.
#[derive(Debug)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
}

pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

// A page in the Bin; `binned_at` in unix seconds.
pub struct BinEntry {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub sub_pages: u32,
    pub binned_at: i64,
}

#[frb(opaque)]
pub struct CortexApp {
    app: Arc<App>,
    events: Arc<DartEvents>,
}

impl CortexApp {
    // Opens the vaults and starts the app's background work; slow on a vault's first open,
    // as its index is built.
    pub fn start(paths: StartPaths) -> Result<CortexApp, BridgeError> {
        let paths = AppPaths {
            data_dir: PathBuf::from(paths.data_dir),
            cache_dir: PathBuf::from(paths.cache_dir),
            home: paths.home.map(PathBuf::from),
            default_vault: PathBuf::from(paths.default_vault),
        };
        let (platform, stores) = stores(&paths.data_dir);
        let events = Arc::new(DartEvents::default());
        let runtime = runtime();
        let _inside = runtime.enter();
        let sink: Arc<dyn app_core::EventSink> = events.clone();
        let app = App::start(paths, platform, stores, sink, runtime.handle().clone())
            .map_err(BridgeError::internal)?;
        Ok(CortexApp {
            app: Arc::new(app),
            events,
        })
    }

    // The app's events from now on, after those sent before anyone listened.
    pub fn events(&self, sink: StreamSink<AppEvent>) {
        self.events.listen(sink);
    }

    // Coming back to the window catches up with the server and GitHub.
    pub fn foreground(&self) {
        self.app.foreground();
    }

    // The Server side's tree first when it is open, then the Local side's (docs/03 §4).
    pub async fn page_trees(&self) -> Result<Vec<SideTree>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let server_open = typed::<ServerActive>(app.server_info().await?)?.active;
            let notes: Vec<ListedNote> = typed(app.list_notes().await?)?;
            let (mut local, mut server) = (Vec::new(), Vec::new());
            for note in notes {
                let listed = Listed {
                    path: note.path,
                    title: note.title,
                    icon: note.icon,
                };
                match Side::of(&listed.path).0 {
                    Side::Local => local.push(listed),
                    Side::Server => server.push(listed),
                    // Spaces and shared pages get their sections in a later slice.
                    Side::Space(_) | Side::Shared(_) => {}
                }
            }
            let mut trees = Vec::new();
            if server_open {
                let prefix = Side::Server.qualify("");
                trees.push(side_tree(SideKind::Server, &prefix, server));
            }
            trees.push(side_tree(SideKind::Local, "", local));
            Ok(trees)
        })
        .await
    }

    // The page at `path`, its body as blocks.
    pub async fn read_page(&self, path: String) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.read_note(path.clone()).await?)?;
            let title = note
                .properties
                .as_ref()
                .and_then(|properties| properties.get("title"))
                .and_then(|title| title.as_str())
                .map(str::to_owned);
            Ok(PageDoc {
                path,
                title,
                blocks: blocks_of(&note.body),
            })
        })
        .await
    }

    // Pages matching `query` on every open side, best first (titles, then bodies).
    pub async fn search(&self, query: String) -> Result<Vec<SearchHit>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let found: Vec<Found> = typed(app.search_notes(query).await?)?;
            Ok(found
                .into_iter()
                .map(|hit| SearchHit {
                    path: hit.path,
                    title: hit.title,
                    snippet: hit.snippet,
                })
                .collect())
        })
        .await
    }

    // A new Untitled page at the top of `side`; its path.
    pub async fn create_page(&self, side: SideKind) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = match side {
            SideKind::Local => Side::Local,
            SideKind::Server => Side::Server,
        };
        on_runtime(async move {
            let created: Created = typed(app.create_note(None, None, Some(side)).await?)?;
            Ok(created.path)
        })
        .await
    }

    // The Local side's Bin, newest first.
    pub async fn bin(&self) -> Result<Vec<BinEntry>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let binned: Vec<Binned> = typed(app.list_bin(None).await?)?;
            Ok(binned
                .into_iter()
                .map(|item| BinEntry {
                    id: item.id,
                    path: item.path,
                    title: item.title,
                    sub_pages: item.sub_pages,
                    binned_at: item.binned_at,
                })
                .collect())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(dir: &std::path::Path) -> CortexApp {
        let paths = StartPaths {
            data_dir: dir.join("data").display().to_string(),
            cache_dir: dir.join("cache").display().to_string(),
            home: Some(dir.display().to_string()),
            default_vault: dir.join("CortexMD").display().to_string(),
        };
        CortexApp::start(paths).unwrap()
    }

    #[test]
    fn a_new_page_shows_in_the_local_tree_and_reads_back_as_blocks() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("CortexMD/plans")).unwrap();
        std::fs::write(
            dir.path().join("CortexMD/plans/q3.md"),
            "---\ntitle: Q3 plan\n---\n# Goals\n\n- ship\n",
        )
        .unwrap();
        let app = started(dir.path());
        let (created, trees, page) = runtime().block_on(async {
            let created = app.create_page(SideKind::Local).await.unwrap();
            let trees = app.page_trees().await.unwrap();
            let page = app.read_page("plans/q3.md".to_owned()).await.unwrap();
            (created, trees, page)
        });
        assert_eq!(trees.len(), 1);
        assert_eq!(trees[0].side, SideKind::Local);
        let titles: Vec<_> = trees[0].rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["plans", "Q3 plan", "Untitled"]);
        let paths: Vec<_> = trees[0].rows.iter().map(|row| row.path.clone()).collect();
        assert!(paths.contains(&Some(created)));
        assert_eq!(page.title.as_deref(), Some("Q3 plan"));
        assert_eq!(page.blocks.len(), 2);
    }

    #[test]
    fn a_missing_page_fails_in_words_for_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let error = runtime()
            .block_on(app.read_page("gone.md".to_owned()))
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "That page isn’t there any more.");
    }
}
