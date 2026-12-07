mod actor;
mod atomic_fs;
mod attachment;
mod attachment_index;
mod attachment_text;
mod briefing;
mod calendar;
mod diff;
mod envelope;
mod error;
mod extract;
mod folder;
mod format;
mod hash;
mod index_db;
mod indexer;
mod journal;
mod links;
mod media_size;
mod merge;
mod network_drive;
mod path;
mod policy;
mod portable;
mod schema;
mod section;
mod service;
mod session;
mod state_db;
mod text_extractor;
mod vault;
mod writer;

pub use actor::{Actor, ActorKind};
pub use attachment::{FileKind, MAX_ATTACHMENT_BYTES};
pub use attachment_text::attachment_text;
pub use calendar::{DatedTask, EventDates, is_date};
pub use diff::{DiffKind, DiffLine, line_diff};
pub use envelope::{Envelope, edit_frontmatter};
pub use error::{ErrorCode, Result, VaultError};
pub use extract::{Embed, NoteFacts, Observation};
pub use folder::{
    FolderKind, folder_name, in_hidden_folder, inspect_folder, is_vault, remove_vault_data,
};
pub use hash::RevHash;
pub use index_db::{CalendarEvent, CalendarTask, NoteListing, SearchFilter, SearchHit};
pub use indexer::{Indexer, ScanReport};
pub use media_size::{MediaSize, media_size};
pub use merge::{Merge, merge};
pub use network_drive::on_network_drive;
pub use path::VaultPath;
pub use policy::{AgentOp, WritePolicy, authorize};
pub use portable::{Kept, KeptReason, Renamed, Renames};
pub use schema::check_frontmatter;
pub use section::{Heading, SectionMode};
pub use serde_norway::{Mapping as YamlMapping, Value as YamlValue};
pub use service::{VaultGone, VaultQueue, VaultService};
pub use session::SessionLog;
pub use state_db::{BinEntry, Binned, HistoryEntry};
pub use text_extractor::TextExtractor;
pub use vault::{
    Backlink, BlockTarget, ConflictOriginals, EditorSave, Imported, LocalTime, LoggedSession,
    Moved, NoteDraft, NoteSlice, Outline, OutlineLink, Vault, is_conflict_copy,
};
pub use writer::{Change, CommitListener, Committed, VaultWriter};
