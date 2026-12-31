// The app as Flutter holds it: app-core's `App` started on the bridge's runtime, its
// commands as async methods, and its events as a stream.

use std::path::PathBuf;
use std::sync::Arc;

use app_core::share_inbox::SHARED_FOLDER;
use app_core::sides::Side;
use app_core::{App, AppPaths, StartOptions};
use flutter_rust_bridge::frb;

use crate::api::page::{NoteBase, PageDoc, SaveOutcome, SaveStatus, page_doc};
use crate::api::spaces::DiffLine;
use crate::api::tree::{ConflictCopy, SideTree};
use crate::core_calls::{
    AttachmentInfo, Binned, Created, Found, History, ListedNote, Moves, NoteBody, NoteSaved,
    PageInfo, ServerActive, VaultOpen, base_of, diff_lines, on_runtime, side_named, stores, typed,
};
use crate::events::DartEvents;
use crate::frb_generated::StreamSink;
use crate::page_tree::Listed;
use crate::runtime::runtime;
use crate::side_trees::{Roots, side_trees};
use app_core::commands::NoteParts;

// Where the app keeps things on this device, from the platform's folders (path_provider).
// - `default_vault`: `<home>/CortexMD` on desktop, inside `data_dir` on Android, and in the
//   app's Documents on iOS.
// - `isolated`: for tests and benches: secrets in files under `data_dir`, never the OS
//   keyring, and no agent endpoint, so no port is taken.
pub struct StartPaths {
    pub data_dir: String,
    pub cache_dir: String,
    pub home: Option<String>,
    pub default_vault: String,
    pub isolated: bool,
}

// A page that moved, from and to its paths as the app names them.
pub struct MovedPage {
    pub from: String,
    pub to: String,
}

// What a move did; `notice` says why a move across sides hasn't reached the server yet.
pub struct PageMoves {
    pub moves: Vec<MovedPage>,
    pub notice: Option<String>,
}

// One past version of a page, newest first; `replaced_at` in unix seconds, `actor` human,
// agent or sync.
pub struct PageVersion {
    pub hash: String,
    pub replaced_at: i64,
    pub actor: String,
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

// An embedded file on disk: `size` in bytes; an image's size, when known, to keep its shape
// before it loads.
pub struct Attachment {
    pub path: String,
    pub size: u64,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

// When a page last changed, in unix seconds, and its body's word count.
pub struct PageFacts {
    pub modified: i64,
    pub words: u32,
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
    pub(crate) app: Arc<App>,
    events: Arc<DartEvents>,
}

impl CortexApp {
    // Opens the vaults and starts the app's background work; slow on a vault's first open,
    // as its index is built.
    pub fn start(paths: StartPaths) -> Result<CortexApp, BridgeError> {
        let isolated = paths.isolated;
        let paths = AppPaths {
            data_dir: PathBuf::from(paths.data_dir),
            cache_dir: PathBuf::from(paths.cache_dir),
            home: paths.home.map(PathBuf::from),
            default_vault: PathBuf::from(paths.default_vault),
        };
        let shares = paths.data_dir.join(SHARED_FOLDER);
        let platform_stores = stores(&paths.data_dir, isolated);
        let options = StartOptions {
            agent_endpoint: !isolated,
        };
        let events = Arc::new(DartEvents::default());
        let runtime = runtime();
        let sink: Arc<dyn app_core::EventSink> = events.clone();
        let handle = runtime.handle().clone();
        let app = {
            let _inside = runtime.enter();
            App::start_with(paths, platform_stores, sink, handle, options)
                .map_err(BridgeError::internal)?
        };
        capture_left_shares(&app, shares);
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

    // The open vault's folder, which keys what the window keeps per vault; None with none.
    pub async fn vault_root(&self) -> Result<Option<String>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            Ok(match typed(app.vault_info().await?)? {
                VaultOpen::Open { root, .. } => Some(root),
                VaultOpen::Failed {} => None,
            })
        })
        .await
    }

    // Whether the open vault is read-only, as one made by a newer CortexMD is (docs/05 §3).
    pub async fn vault_read_only(&self) -> Result<bool, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            Ok(match typed(app.vault_info().await?)? {
                VaultOpen::Open { read_only, .. } => read_only,
                VaultOpen::Failed {} => false,
            })
        })
        .await
    }

    // When the page at `path` last changed and how many words its body holds, for its menu.
    pub async fn page_info(&self, path: String) -> Result<PageFacts, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let info: PageInfo = typed(app.page_info(path).await?)?;
            Ok(PageFacts {
                modified: info.modified,
                words: info.words,
            })
        })
        .await
    }

    // Makes a top-level page titled `title` from the template at `template` (either side),
    // its `{{title}}`, `{{date}}` and `{{time}}` filled; returns its path.
    pub async fn new_from_template(
        &self,
        template: String,
        title: String,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let made: Created = typed(app.new_from_template(template, title).await?)?;
            Ok(made.path)
        })
        .await
    }

    // Server, Shared with me and the spaces while the Server side is open, then Local
    // (docs/03 §4).
    pub async fn page_trees(&self) -> Result<Vec<SideTree>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let server_open = typed::<ServerActive>(app.server_info().await?)?.active;
            let notes: Vec<ListedNote> = typed(app.list_notes().await?)?;
            let pages = notes
                .into_iter()
                .map(|note| Listed {
                    path: note.path,
                    title: note.title,
                    icon: note.icon,
                    agent_threads: note.agent_threads,
                    conflict: note.conflict.map(|conflict| ConflictCopy {
                        original: conflict.original,
                    }),
                })
                .collect();
            let roots = Roots {
                server_open,
                spaces: app.list_spaces(),
                shared: app.shared_roots(),
            };
            Ok(side_trees(roots, pages))
        })
        .await
    }

    // The page at `path`, its body as md-codec's document.
    pub async fn read_page(&self, path: String) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let note: NoteBody = typed(app.read_note(path.clone()).await?)?;
            Ok(page_doc(path, note))
        })
        .await
    }

    // Saves `frontmatter` and `body` over `base`, merging writes made since it loaded
    // (docs/03 §2, Editor Saves).
    pub async fn save_page(
        &self,
        path: String,
        base: NoteBase,
        frontmatter: String,
        body: String,
    ) -> Result<SaveOutcome, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let parts: NoteParts = typed(serde_json::json!({
                "frontmatter": base.frontmatter,
                "body": base.body,
                "review": base.review,
            }))?;
            let saved: NoteSaved = typed(app.save_note(path, parts, frontmatter, body).await?)?;
            Ok(match saved {
                NoteSaved::Saved { note, merged } => SaveOutcome {
                    status: if merged {
                        SaveStatus::Merged
                    } else {
                        SaveStatus::Saved
                    },
                    doc_json: merged.then(|| md_codec::parse_to_json(&note.body)),
                    note: Some(base_of(note)),
                    copy: None,
                },
                NoteSaved::Conflict { note, copy } => SaveOutcome {
                    status: SaveStatus::Conflict,
                    doc_json: Some(md_codec::parse_to_json(&note.body)),
                    note: Some(base_of(note)),
                    copy: Some(copy),
                },
                NoteSaved::Deleted { copy } => SaveOutcome {
                    status: SaveStatus::Deleted,
                    note: None,
                    doc_json: None,
                    copy: Some(copy),
                },
            })
        })
        .await
    }

    // The file `src` names (an `![[…]]` embed's target) for the page at `page`, on that
    // page's side.
    pub async fn attachment(&self, page: String, src: String) -> Result<Attachment, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let (side, _) = Side::of(&page);
            let info: AttachmentInfo = typed(app.attachment_info(side.qualify(&src)).await?)?;
            let size = |key: &str| {
                info.media
                    .as_ref()
                    .and_then(|media| media.get(key))
                    .and_then(serde_json::Value::as_f64)
            };
            Ok(Attachment {
                width: size("width"),
                height: size("height"),
                path: info.path,
                size: info.size,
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

    // A new Untitled page at the top of the side `side` names; its path.
    pub async fn create_page(&self, side: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move {
            let created: Created = typed(app.create_note(None, None, Some(side)).await?)?;
            Ok(created.path)
        })
        .await
    }

    // A new Untitled page inside the page at `parent`, on its side; its path.
    pub async fn create_sub_page(&self, parent: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let created: Created = typed(app.create_sub_page(parent, String::new(), None).await?)?;
            Ok(created.path)
        })
        .await
    }

    // Copies the page at `path` and its sub-pages beside it, titled "<title> (copy)"; the
    // copy's path.
    pub async fn duplicate_page(&self, path: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let copy: Created = typed(app.duplicate_page(path).await?)?;
            Ok(copy.path)
        })
        .await
    }

    // Today's inbox page, made from templates/daily.md when new (docs/03 §4 item 7).
    pub async fn open_today(&self) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.open_today().await?) }).await
    }

    // Quick capture (docs/03 §5): appends `text` as a line to today's inbox page, on the
    // Server side while it is open, else Local; the inbox page's path.
    pub async fn capture(&self, text: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.capture(text).await?) }).await
    }

    // Moves the page at `path`, with its sub-pages, inside `parent`, or to the top level of
    // `side` (its own when None) when `parent` is None. Across sides the source goes to its
    // own side's Bin, which undoes it (docs/03 §4, Moving Across).
    pub async fn move_page(
        &self,
        path: String,
        parent: Option<String>,
        side: Option<String>,
    ) -> Result<PageMoves, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side.as_deref().map(side_named).transpose()?;
        on_runtime(async move {
            let base = app.read_note(path.clone()).await?;
            let moved: Moves = typed(app.move_page(path, base, parent, side).await?)?;
            Ok(PageMoves {
                moves: moved
                    .moves
                    .into_iter()
                    .map(|page| MovedPage {
                        from: page.from,
                        to: page.to,
                    })
                    .collect(),
                notice: moved.notice,
            })
        })
        .await
    }

    // Moves the page at `path`, with its sub-pages, to its side's Bin.
    pub async fn bin_page(&self, path: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let base = app.read_note(path.clone()).await?;
            Ok(app.bin_page(path, base).await?)
        })
        .await
    }

    // The Bin of the side `side` names, newest first.
    pub async fn bin(&self, side: String) -> Result<Vec<BinEntry>, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move {
            let binned: Vec<Binned> = typed(app.list_bin(Some(side)).await?)?;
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

    // Puts Bin item `id` of `side` back; the page's path, `-2`, … if its name was taken.
    pub async fn restore_binned(&self, side: String, id: i64) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move { Ok(app.restore_binned(id, Some(side)).await?) }).await
    }

    // Deletes Bin item `id` of `side` for good.
    pub async fn forget_binned(&self, side: String, id: i64) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        let side = side_named(&side)?;
        on_runtime(async move { Ok(app.forget_binned(id, Some(side)).await?) }).await
    }

    // The page's past versions, newest first (docs/03 §4 item 5).
    pub async fn history(&self, path: String) -> Result<Vec<PageVersion>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let history: History = typed(app.note_history(path).await?)?;
            Ok(history
                .entries
                .into_iter()
                .map(|version| PageVersion {
                    hash: version.hash,
                    replaced_at: version.replaced_at,
                    actor: version.actor,
                })
                .collect())
        })
        .await
    }

    // The changes restoring version `hash` would make: `removed` lines are only on the page as
    // saved now, `added` lines only in the version. Empty when they match; writes nothing.
    pub async fn compare_version(
        &self,
        path: String,
        hash: String,
    ) -> Result<Vec<Vec<DiffLine>>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(diff_lines(typed(app.compare_version(path, hash).await?)?)) })
            .await
    }

    // Writes version `hash` back over the page as it is now, as a new version, so nothing is
    // lost.
    pub async fn restore_version(&self, path: String, hash: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let base = app.read_note(path.clone()).await?;
            app.restore_version(path, base, hash).await?;
            Ok(())
        })
        .await
    }
}

// The Tauri app's Android shell left shares in `shares` for its webview to capture; any it
// never got to go into the inbox now, as nothing else reads that folder any more.
fn capture_left_shares(app: &App, shares: PathBuf) {
    if !shares.is_dir() {
        return;
    }
    if let Err(error) = runtime().block_on(app.capture_shared(shares)) {
        eprintln!("Couldn't capture the shares left from before: {error:?}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::page::{doc_of, markdown_of, set_properties};
    use crate::api::views::PropertyEdit;

    // An app over `dir` with no OS keyring and no agent endpoint.
    pub(crate) fn started(dir: &std::path::Path) -> CortexApp {
        let paths = StartPaths {
            data_dir: dir.join("data").display().to_string(),
            cache_dir: dir.join("cache").display().to_string(),
            home: Some(dir.display().to_string()),
            default_vault: dir.join("CortexMD").display().to_string(),
            isolated: true,
        };
        CortexApp::start(paths).unwrap()
    }

    // The data folder as the Tauri app left it (docs/agent/phase8-native-ui-plan.md, 8h): its
    // vault choice, the vaults opened, its device id, a token in the phone's file store and a
    // share its webview never captured.
    #[test]
    fn a_data_folder_the_tauri_app_left_opens_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let notes = dir.path().join("Notes");
        std::fs::create_dir_all(data.join("shared-inbox")).unwrap();
        std::fs::create_dir_all(notes.join(".cortex")).unwrap();
        std::fs::write(notes.join("plan.md"), "---\ntitle: Plan\n---\nKept.\n").unwrap();
        let notes_text = notes.display().to_string();
        std::fs::write(data.join("vault-root"), format!("{notes_text}\n")).unwrap();
        std::fs::write(data.join("vaults"), format!("{notes_text}\n")).unwrap();
        std::fs::write(data.join("device-id"), "a1b2c3d4").unwrap();
        std::fs::write(data.join("github-work-token"), "ghp_kept\n").unwrap();
        std::fs::write(
            data.join("shared-inbox/1700000000000.json"),
            r#"{"text":"https://example.com/read-later","subject":"Read later"}"#,
        )
        .unwrap();

        let app = started(dir.path());
        let (root, vaults, github) = runtime().block_on(async {
            (
                app.vault_root().await.unwrap(),
                app.list_vaults().await.unwrap(),
                app.github_settings().await.unwrap(),
            )
        });

        assert_eq!(root.as_deref(), Some(notes_text.as_str()));
        let listed: Vec<_> = vaults.iter().map(|vault| vault.root.as_str()).collect();
        assert_eq!(listed, [notes_text.as_str()]);
        assert_eq!(github.token, "saved");
        assert_eq!(
            std::fs::read_to_string(data.join("device-id")).unwrap(),
            "a1b2c3d4"
        );
        let inbox = std::fs::read_dir(notes.join("inbox")).unwrap().count();
        assert_eq!(inbox, 1);
        assert_eq!(
            std::fs::read_dir(data.join("shared-inbox"))
                .unwrap()
                .count(),
            0
        );
    }

    fn write(dir: &std::path::Path, path: &str, title: &str) {
        let file = dir.join("CortexMD").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            file,
            format!("---\ntitle: {title}\n---\nText of {title}.\n"),
        )
        .unwrap();
    }

    #[test]
    fn a_moved_page_lands_inside_its_new_parent_and_moves_back() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        write(dir.path(), "b.md", "B");
        let app = started(dir.path());
        let (inside, back) = runtime().block_on(async {
            let inside = app
                .move_page("b.md".to_owned(), Some("a.md".to_owned()), None)
                .await
                .unwrap();
            let back = app
                .move_page("a/b.md".to_owned(), None, None)
                .await
                .unwrap();
            (inside, back)
        });
        assert_eq!(inside.moves.len(), 1);
        assert_eq!(inside.moves[0].from, "b.md");
        assert_eq!(inside.moves[0].to, "a/b.md");
        assert!(inside.notice.is_none());
        assert_eq!(back.moves[0].to, "b.md");
    }

    #[test]
    fn a_sub_page_is_made_inside_its_parent_on_its_side() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        let app = started(dir.path());
        let (made, trees) = runtime().block_on(async {
            let made = app.create_sub_page("a.md".to_owned()).await.unwrap();
            (made, app.page_trees().await.unwrap())
        });
        assert_eq!(made, "a/untitled.md");
        let rows: Vec<_> = trees[0]
            .rows
            .iter()
            .map(|row| (row.title.as_str(), row.depth))
            .collect();
        assert_eq!(rows, vec![("A", 0), ("Untitled", 1)]);
    }

    #[test]
    fn page_info_counts_the_body_words_and_a_vault_of_this_version_is_writable() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        let app = started(dir.path());
        let (info, read_only) = runtime().block_on(async {
            let info = app.page_info("a.md".to_owned()).await.unwrap();
            (info, app.vault_read_only().await.unwrap())
        });
        assert_eq!(info.words, 3);
        assert!(info.modified > 0);
        assert!(!read_only);
    }

    #[test]
    fn a_page_from_a_template_fills_its_title() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/templates/meeting.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "---\ntitle: Meeting\n---\n# {{title}}\n").unwrap();
        let app = started(dir.path());
        let made = runtime()
            .block_on(app.new_from_template("templates/meeting.md".to_owned(), "Sync".to_owned()))
            .unwrap();
        assert_eq!(made, "sync.md");
        let text = std::fs::read_to_string(dir.path().join("CortexMD/sync.md")).unwrap();
        assert!(text.ends_with("# Sync\n"), "{text}");
    }

    #[test]
    fn a_capture_goes_to_todays_inbox_and_an_empty_one_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let (inbox, today, empty) = runtime().block_on(async {
            let inbox = app.capture("Call the plumber".to_owned()).await.unwrap();
            let today = app.open_today().await.unwrap();
            (
                inbox,
                today,
                app.capture("  ".to_owned()).await.unwrap_err(),
            )
        });
        assert_eq!(inbox, today);
        assert!(inbox.starts_with("inbox/"), "{inbox}");
        let text = std::fs::read_to_string(dir.path().join("CortexMD").join(&inbox)).unwrap();
        assert!(text.contains("Call the plumber"), "{text}");
        assert_eq!(empty.code, "PATH_INVALID");
        assert_eq!(empty.message, "Type something to capture first.");
    }

    #[test]
    fn a_sub_page_outside_the_vault_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let error = runtime()
            .block_on(app.create_sub_page("../a.md".to_owned()))
            .unwrap_err();
        assert_eq!(error.code, "PATH_INVALID");
    }

    #[test]
    fn a_duplicate_copies_the_page_and_its_sub_pages_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        write(dir.path(), "a/b.md", "B");
        let app = started(dir.path());
        let copy = runtime()
            .block_on(app.duplicate_page("a.md".to_owned()))
            .unwrap();
        assert_eq!(copy, "a-copy.md");
        let copied = std::fs::read_to_string(dir.path().join("CortexMD/a-copy.md")).unwrap();
        assert!(copied.contains("title: A (copy)"), "{copied}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("CortexMD/a-copy/b.md")).unwrap(),
            "---\ntitle: B\n---\nText of B.\n"
        );
    }

    #[test]
    fn a_duplicate_of_a_missing_page_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let error = runtime()
            .block_on(app.duplicate_page("gone.md".to_owned()))
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn a_binned_page_lists_in_the_bin_and_restores() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        let app = started(dir.path());
        let (listed, restored, after) = runtime().block_on(async {
            app.bin_page("a.md".to_owned()).await.unwrap();
            let listed = app.bin("local".to_owned()).await.unwrap();
            let restored = app
                .restore_binned("local".to_owned(), listed[0].id)
                .await
                .unwrap();
            let after = app.bin("local".to_owned()).await.unwrap();
            (listed, restored, after)
        });
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "A");
        assert_eq!(restored, "a.md");
        assert!(after.is_empty());
    }

    #[test]
    fn a_bin_item_deleted_forever_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        let app = started(dir.path());
        let after = runtime().block_on(async {
            app.bin_page("a.md".to_owned()).await.unwrap();
            let id = app.bin("local".to_owned()).await.unwrap()[0].id;
            app.forget_binned("local".to_owned(), id).await.unwrap();
            app.bin("local".to_owned()).await.unwrap()
        });
        assert!(after.is_empty());
        assert!(!dir.path().join("CortexMD/a.md").exists());
    }

    #[test]
    fn an_unknown_side_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let app = started(dir.path());
        let error = runtime()
            .block_on(app.bin("space:".to_owned()))
            .err()
            .unwrap();
        assert_eq!(error.code, "PATH_INVALID");
    }

    #[test]
    fn a_new_page_shows_in_the_local_tree_and_reads_back_as_a_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("CortexMD/plans")).unwrap();
        std::fs::write(
            dir.path().join("CortexMD/plans/q3.md"),
            "---\ntitle: Q3 plan\n---\n# Goals\n\n- ship\n",
        )
        .unwrap();
        let app = started(dir.path());
        let (created, trees, page) = runtime().block_on(async {
            let created = app.create_page("local".to_owned()).await.unwrap();
            let trees = app.page_trees().await.unwrap();
            let page = app.read_page("plans/q3.md".to_owned()).await.unwrap();
            (created, trees, page)
        });
        assert_eq!(trees.len(), 1);
        assert_eq!(trees[0].id, "local");
        assert_eq!(trees[0].kind, crate::api::tree::SideKind::Local);
        let titles: Vec<_> = trees[0].rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["plans", "Q3 plan", "Untitled"]);
        let paths: Vec<_> = trees[0].rows.iter().map(|row| row.path.clone()).collect();
        assert!(paths.contains(&Some(created)));
        assert_eq!(page.title.as_deref(), Some("Q3 plan"));
        assert_eq!(page.note.frontmatter, "---\ntitle: Q3 plan\n---\n");
        assert_eq!(page.note.body, "# Goals\n\n- ship\n");
        let doc: serde_json::Value = serde_json::from_str(&page.doc_json).unwrap();
        let kinds: Vec<_> = doc["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, vec!["heading", "bulletList"]);
    }

    #[test]
    fn a_save_over_the_loaded_note_writes_the_body_and_keeps_the_frontmatter() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "---\ntitle: Plan\n---\nOld text\n").unwrap();
        let app = started(dir.path());
        let outcome = runtime().block_on(async {
            let page = app.read_page("plan.md".to_owned()).await.unwrap();
            let frontmatter = page.note.frontmatter.clone();
            app.save_page(
                "plan.md".to_owned(),
                page.note,
                frontmatter,
                "New text\n".to_owned(),
            )
            .await
            .unwrap()
        });
        assert_eq!(outcome.status, SaveStatus::Saved);
        assert_eq!(outcome.doc_json, None);
        let note = outcome.note.unwrap();
        assert_eq!(note.body, "New text\n");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "---\ntitle: Plan\n---\nNew text\n"
        );
    }

    #[test]
    fn a_version_compares_with_the_page_as_saved_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "---\ntitle: Plan\nstatus: todo\n---\nText\n").unwrap();
        let app = started(dir.path());
        let compared = |hash: &str| {
            let hunks = runtime()
                .block_on(app.compare_version("plan.md".to_owned(), hash.to_owned()))
                .unwrap();
            let lines = hunks.into_iter().flatten();
            lines
                .filter(|line| line.kind != "same")
                .map(|line| (line.kind, line.text))
                .collect::<Vec<_>>()
        };
        let versions = runtime().block_on(async {
            let page = app.read_page("plan.md".to_owned()).await.unwrap();
            let done = "---\ntitle: Plan\nstatus: done\n---\n".to_owned();
            app.save_page("plan.md".to_owned(), page.note, done, "Text\n".to_owned())
                .await
                .unwrap();
            app.history("plan.md".to_owned()).await.unwrap()
        });
        let saved = std::fs::read(&file).unwrap();

        // Only a property differs.
        let change = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
        assert_eq!(
            compared(&versions[0].hash),
            [
                change("removed", "status: done"),
                change("added", "status: todo"),
            ]
        );
        assert_eq!(std::fs::read(&file).unwrap(), saved);
        let after = runtime()
            .block_on(app.history("plan.md".to_owned()))
            .unwrap();
        assert_eq!(after.len(), versions.len());

        // Deleted by another app: all of the version would come back.
        std::fs::remove_file(&file).unwrap();
        let whole = compared(&versions[0].hash);
        assert_eq!(whole.len(), 5);
        assert!(whole.iter().all(|(kind, _)| kind == "added"), "{whole:?}");
        assert!(!file.exists());

        std::fs::write(&file, "---\ntitle: Plan\nstatus: todo\n---\nText\n").unwrap();
        assert!(compared(&versions[0].hash).is_empty());
        let unknown = runtime()
            .block_on(app.compare_version("plan.md".to_owned(), "0".repeat(64)))
            .err()
            .unwrap();
        assert_eq!(unknown.code, "NOT_FOUND");
    }

    #[test]
    fn a_save_after_another_writer_merges_and_returns_the_merged_document() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "one\n\ntwo\n\nthree\n").unwrap();
        let app = started(dir.path());
        let outcome = runtime().block_on(async {
            let page = app.read_page("plan.md".to_owned()).await.unwrap();
            std::fs::write(&file, "ONE\n\ntwo\n\nthree\n").unwrap();
            app.save_page(
                "plan.md".to_owned(),
                page.note,
                String::new(),
                "one\n\ntwo\n\nTHREE\n".to_owned(),
            )
            .await
            .unwrap()
        });
        assert_eq!(outcome.status, SaveStatus::Merged);
        assert_eq!(outcome.note.unwrap().body, "ONE\n\ntwo\n\nTHREE\n");
        let doc: serde_json::Value = serde_json::from_str(&outcome.doc_json.unwrap()).unwrap();
        assert_eq!(doc["content"][0]["content"][0]["text"], "ONE");
    }

    #[test]
    fn a_property_change_saves_with_the_body() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CortexMD/plan.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "---\ntitle: Plan\n---\nText\n").unwrap();
        let app = started(dir.path());
        let outcome = runtime().block_on(async {
            let page = app.read_page("plan.md".to_owned()).await.unwrap();
            assert_eq!(page.note.properties.as_deref(), Some(r#"{"title":"Plan"}"#));
            let edited = set_properties(
                "plan.md".to_owned(),
                page.note.frontmatter.clone(),
                vec![PropertyEdit {
                    key: "tags".to_owned(),
                    value_json: Some(r#"["work"]"#.to_owned()),
                }],
            )
            .unwrap();
            assert_eq!(
                edited.properties.as_deref(),
                Some(r#"{"tags":["work"],"title":"Plan"}"#)
            );
            app.save_page(
                "plan.md".to_owned(),
                page.note,
                edited.frontmatter,
                "Text\n".to_owned(),
            )
            .await
            .unwrap()
        });
        assert_eq!(outcome.status, SaveStatus::Saved);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "---\ntitle: Plan\ntags:\n- work\n---\nText\n"
        );
    }

    #[test]
    fn markdown_round_trips_through_the_document() {
        let markdown = "## Plan\n\n- [ ] ship **it**\n";
        assert_eq!(markdown_of(doc_of(markdown.to_owned())).unwrap(), markdown);
        assert_eq!(
            markdown_of("not json".to_owned()).unwrap_err().code,
            "INTERNAL"
        );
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
