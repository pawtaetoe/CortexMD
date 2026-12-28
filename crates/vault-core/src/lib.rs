mod agent;
mod attachments;
mod error;
mod import;
mod index;
mod notes;
mod store;
mod sync;
mod vault;

pub use agent::session::SessionLog;
pub use attachments::attachment::{FileKind, MAX_ATTACHMENT_BYTES, embed_line};
pub use attachments::attachment_text::attachment_text;
pub use attachments::media_size::{MediaSize, media_size};
pub use attachments::text_extractor::TextExtractor;
pub use error::{ErrorCode, Result, VaultError};
pub use import::{ImportTarget, NotionImported, import_notion};
pub use index::extract::{Embed, NoteFacts, Observation};
pub use index::index_db::{
    CalendarEvent, CalendarPage, CalendarTask, DueFilter, FolderNote, ListedTask, NoteListing,
    SearchFilter, SearchHit, TaskQuery, TaskStatus,
};
pub use index::indexer::{Indexer, ScanReport};
pub use index::links::embedded_page;
pub use md_codec::Stopped;
pub use notes::actor::{Actor, ActorKind};
pub use notes::calendar::{DatedTask, EventDates, calendar_of, is_date};
pub use notes::diff::{DiffKind, DiffLine, line_diff};
pub use notes::envelope::{
    Envelope, check_member_keys, edit_frontmatter, keep_member_keys, page_id, reopen_frontmatter,
    with_frontmatter,
};
pub use notes::folder::{
    FolderKind, folder_name, in_hidden_folder, inspect_folder, is_vault, remove_vault_data,
};
pub use notes::format::mark_server_vault;
pub use notes::gh_ref::{IssueNumber, IssueRef, RepoName};
pub use notes::merge::{Merge, merge, merge_guest};
pub use notes::network_drive::on_network_drive;
pub use notes::path::{ATTACHMENTS_DIR, ATTACHMENTS_PREFIX, VIEWS_SUFFIX, VaultPath};
pub use notes::policy::{AgentOp, WritePolicy, authorize};
pub use notes::portable::{Kept, KeptReason, Renamed, Renames};
pub use notes::projection::{Projection, ShareScope, TOKEN_LEN};
pub use notes::property_defs::{PropertyDef, PropertyKind, name_problem as property_name_problem};
pub use notes::review::{
    Annotation, PAGE_THREAD_TITLE, Place, ReviewEntry, ReviewMode, Suggestion, Thread,
    ThreadComment, block_last, is_derived_comment_id, link_guest_text, note_text, review_entries,
    review_threads, with_review_of,
};
pub use notes::rewrite::LinkCheck;
pub use notes::schema::check_frontmatter;
pub use notes::section::{Heading, SectionMode};
pub use notes::tasks::{Priority, Task};
pub use notes::view_rows::compare_text;
pub use notes::views::{
    Condition, SavedView, ViewFilter, ViewLayout, ViewSort, ViewsFile, read_views, view_value,
    views_yaml,
};
pub use notes::yaml::{YamlError, read_yaml};
pub use serde_norway::{Mapping as YamlMapping, Value as YamlValue};
pub use store::hash::RevHash;
pub use store::service::{VaultGone, VaultQueue, VaultService};
pub use store::state_db::{BinEntry, Binned, HistoryEntry};
pub use store::writer::{Change, CommitListener, Committed, VaultWriter};
pub use sync::client::{
    Held, HeldAnswer, MANY_PAGES, RemoteError, SyncDevice, SyncError, SyncReport, SyncStep,
    SyncTransport, SyncVault, server_went_back, sync_once,
};
pub use sync::client_state::{is_copy_of, unconfirmed_files, unsent_files};
pub use sync::direct::DirectTransport;
pub use sync::effects::Base;
pub use sync::log::Departure;
pub use sync::protocol::{
    BASE_HASH_HEADER, CONTENT_SHA256_HEADER, MIN_CLIENT_VERSION, Manifest, ManifestEntry,
    ManifestMove, MoveRequest, PushReply, Pushed, RemoteFile, SEQ_HEADER, SYNC_VERSION,
    version_at_least,
};
pub use sync::server::sync_upload_dir;
pub use vault::{
    Backlink, BlockTarget, CommentOp, Commented, ConflictOriginals, DeletedProperty, EditorSave,
    EmbeddedPage, FOLDER_VIEW_LIMIT, FolderListing, FolderViews, Imported, LINK_ALL_LIMIT,
    LinkedPage, LocalTime, LoggedSession, MENTIONS_PER_PAGE, Mention, MentioningPage, Mentions,
    Moved, NoteDraft, NoteSlice, Outline, OutlineLink, PagePreview, ProjectedEdit, RelatedPage,
    SharedFile, Vault, ViewPage, ViewPages, ViewQuery, is_conflict_copy,
};
