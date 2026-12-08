use app_core::commands::*;
use app_core::sides::Side;
use app_core::{App, CommandResult};
use serde_json::{Map as JsonMap, Value as JsonValue};
use tauri::State;
use tauri::ipc::{InvokeBody, Request};

#[tauri::command]
pub async fn list_notes(state: State<'_, App>) -> CommandResult<Vec<NoteEntry>> {
    state.list_notes().await
}

#[tauri::command]
pub async fn read_note(state: State<'_, App>, path: String) -> CommandResult<NoteParts> {
    state.read_note(path).await
}

#[tauri::command]
pub async fn save_note(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    frontmatter: String,
    body: String,
) -> CommandResult<SaveResult> {
    state.save_note(path, base, frontmatter, body).await
}

#[tauri::command]
pub fn set_properties(
    path: String,
    frontmatter: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<EditedFrontmatter> {
    app_core::commands::set_properties(path, frontmatter, edits)
}

#[tauri::command]
pub async fn edit_properties(
    state: State<'_, App>,
    path: String,
    edits: Vec<(String, JsonValue)>,
) -> CommandResult<String> {
    state.edit_properties(path, edits).await
}

#[tauri::command]
pub async fn search_notes(
    state: State<'_, App>,
    query: String,
) -> CommandResult<Vec<SearchResult>> {
    state.search_notes(query).await
}

#[tauri::command]
pub async fn linked_from(
    state: State<'_, App>,
    path: String,
) -> CommandResult<Vec<LinkedFromEntry>> {
    state.linked_from(path).await
}

#[tauri::command]
pub async fn calendar(
    state: State<'_, App>,
    from: String,
    to: String,
    today: String,
) -> CommandResult<CalendarRange> {
    state.calendar(from, to, today).await
}

#[tauri::command]
pub async fn set_task_done(
    state: State<'_, App>,
    path: String,
    rev: String,
    line: usize,
    done: bool,
) -> CommandResult<String> {
    state.set_task_done(path, rev, line, done).await
}

#[tauri::command]
pub async fn folder_view(state: State<'_, App>, path: String) -> CommandResult<FolderView> {
    state.folder_view(path).await
}

#[tauri::command]
pub async fn note_history(state: State<'_, App>, path: String) -> CommandResult<NoteHistory> {
    state.note_history(path).await
}

#[tauri::command]
pub async fn compare_version(
    state: State<'_, App>,
    path: String,
    version: String,
) -> CommandResult<Vec<Vec<DiffLineView>>> {
    state.compare_version(path, version).await
}

#[tauri::command]
pub async fn compare_notes(
    state: State<'_, App>,
    path: String,
    other: String,
) -> CommandResult<Vec<Vec<DiffLineView>>> {
    state.compare_notes(path, other).await
}

#[tauri::command]
pub async fn keep_copy(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    copy: String,
    copy_base: NoteParts,
) -> CommandResult<NoteParts> {
    state.keep_copy(path, base, copy, copy_base).await
}

#[tauri::command]
pub async fn keep_theirs(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    copy: String,
    copy_base: NoteParts,
) -> CommandResult<()> {
    state.keep_theirs(path, base, copy, copy_base).await
}

#[tauri::command]
pub async fn accept_review(
    state: State<'_, App>,
    path: String,
    rev: String,
    id: String,
) -> CommandResult<NoteParts> {
    state.accept_review(path, rev, id).await
}

#[tauri::command]
pub async fn dismiss_review(
    state: State<'_, App>,
    path: String,
    rev: String,
    id: String,
) -> CommandResult<NoteParts> {
    state.dismiss_review(path, rev, id).await
}

#[tauri::command]
pub async fn reply_review(
    state: State<'_, App>,
    path: String,
    rev: String,
    id: String,
    reply: String,
) -> CommandResult<NoteParts> {
    state.reply_review(path, rev, id, reply).await
}

#[tauri::command]
pub async fn start_comment(
    state: State<'_, App>,
    path: String,
    anchor: String,
    text: String,
) -> CommandResult<CommentSent> {
    state.start_comment(path, anchor, text).await
}

#[tauri::command]
pub async fn delete_comment(
    state: State<'_, App>,
    path: String,
    thread: String,
    comment: usize,
) -> CommandResult<CommentSent> {
    state.delete_comment(path, thread, comment).await
}

#[tauri::command]
pub async fn restore_version(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    version: String,
) -> CommandResult<NoteParts> {
    state.restore_version(path, base, version).await
}

#[tauri::command]
pub async fn create_note(
    state: State<'_, App>,
    title: Option<String>,
    properties: Option<JsonMap<String, JsonValue>>,
    side: Option<Side>,
) -> CommandResult<NoteEntry> {
    state.create_note(title, properties, side).await
}

#[tauri::command]
pub async fn create_sub_page(
    state: State<'_, App>,
    parent: String,
    title: String,
    properties: Option<JsonMap<String, JsonValue>>,
) -> CommandResult<NoteEntry> {
    state.create_sub_page(parent, title, properties).await
}

#[tauri::command]
pub async fn sub_page_path(
    state: State<'_, App>,
    parent: String,
    title: String,
) -> CommandResult<String> {
    state.sub_page_path(parent, title).await
}

#[tauri::command]
pub async fn move_blocks(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    body: String,
    blocks: String,
    to: BlocksTo,
) -> CommandResult<NoteParts> {
    state.move_blocks(path, base, body, blocks, to).await
}

#[tauri::command]
pub async fn move_page(
    state: State<'_, App>,
    path: String,
    base: NoteParts,
    parent: Option<String>,
    side: Option<Side>,
) -> CommandResult<PageMoves> {
    state.move_page(path, base, parent, side).await
}

#[tauri::command]
pub async fn bin_page(state: State<'_, App>, path: String, base: NoteParts) -> CommandResult<()> {
    state.bin_page(path, base).await
}

#[tauri::command]
pub async fn list_bin(state: State<'_, App>, side: Option<Side>) -> CommandResult<Vec<BinItem>> {
    state.list_bin(side).await
}

#[tauri::command]
pub async fn restore_binned(
    state: State<'_, App>,
    id: i64,
    side: Option<Side>,
) -> CommandResult<String> {
    state.restore_binned(id, side).await
}

#[tauri::command]
pub async fn forget_binned(
    state: State<'_, App>,
    id: i64,
    side: Option<Side>,
) -> CommandResult<()> {
    state.forget_binned(id, side).await
}

#[tauri::command]
pub async fn duplicate_page(state: State<'_, App>, path: String) -> CommandResult<NoteEntry> {
    state.duplicate_page(path).await
}

#[tauri::command]
pub async fn page_info(state: State<'_, App>, path: String) -> CommandResult<PageInfo> {
    state.page_info(path).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn reveal_page(state: State<'_, App>, path: String) -> CommandResult<()> {
    state
        .reveal_page(path, |file| tauri_plugin_opener::reveal_item_in_dir(file))
        .await
}

#[tauri::command]
pub async fn attachment_info(state: State<'_, App>, src: String) -> CommandResult<AttachmentInfo> {
    state.attachment_info(src).await
}

// The bytes come raw, not as JSON, as files run up to 100 MB; the target rides in a header.
#[tauri::command]
pub async fn import_attachment(
    state: State<'_, App>,
    request: Request<'_>,
) -> CommandResult<ImportedFile> {
    let (body, header) = raw_import(&request);
    state.import_attachment(body, header).await
}

#[tauri::command]
pub async fn set_cover(state: State<'_, App>, request: Request<'_>) -> CommandResult<ImportedFile> {
    let (body, header) = raw_import(&request);
    state.set_cover(body, header).await
}

fn raw_import<'a>(request: &'a Request<'_>) -> (Option<&'a [u8]>, Option<&'a str>) {
    let body = match request.body() {
        InvokeBody::Raw(bytes) => Some(bytes.as_slice()),
        InvokeBody::Json(_) => None,
    };
    let header = request
        .headers()
        .get(IMPORT_HEADER)
        .and_then(|value| value.to_str().ok());
    (body, header)
}

#[tauri::command]
pub async fn open_attachment(state: State<'_, App>, src: String) -> CommandResult<()> {
    state
        .open_attachment(src, |file| {
            tauri_plugin_opener::open_path(file, None::<&str>)
        })
        .await
}
