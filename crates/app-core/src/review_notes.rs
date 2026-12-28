// What was written for a GitHub review and not sent yet, kept on this device only: never in a
// vault, never synced, never logged. One file a note, at
// `review-notes/<account>/<pull request>/<id>.v1.json` in the app's data folder:
// - Two windows never overwrite each other, and a damaged file costs only itself.
// - A newer app's files have another ending, so this one neither reads nor changes them.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use github_sync::IssueRef;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::github_commands::parse_pull;
use crate::hex::hex;
use crate::invalid::invalid;
use crate::lock;

const FOLDER: &str = "review-notes";
const ENDING: &str = ".v1.json";
const HALF_WRITTEN: &str = ".tmp";
// Beside the folder from the account's removal until another token is given.
const REMOVED: &str = "review-notes-removed";
// GitHub takes 65,536 characters in a comment, of up to 4 bytes each.
const MAX_WORDS: usize = 65_536;
const MAX_TOTAL: u64 = 20 * 1024 * 1024;

const NOT_SIGNED_IN: &str = "CortexMD doesn’t know which GitHub account this is.";
const TOO_LONG: &str = "It is longer than GitHub takes.";
const FULL: &str = "Too much is waiting on this device. Send or discard some of it.";

// - `kind`: the window's name for it, such as a pending comment or the summary.
// - `code`: the lines it was written on.
// - `around`: those and the lines next to them, to tell whether they are still there.
// - `reply_to`: the comment a reply answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNote {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub side: String,
    pub from_line: i64,
    pub to_line: i64,
    pub code: String,
    #[serde(default)]
    pub around: String,
    pub reply_to: Option<i64>,
    pub body: String,
}

// - `account`: None while the token's user is unknown; nothing is kept then.
// - `sign_in`: which token this run is in use, that words written now go out with.
#[derive(Debug, Serialize)]
pub struct KeptReview {
    pub account: Option<String>,
    pub sign_in: u32,
    pub notes: Vec<ReviewNote>,
}

pub struct ReviewNotes {
    root: PathBuf,
    marker: PathBuf,
    // Whether the account was removed. Held through each write, so none lands after a removal.
    removed: Mutex<bool>,
}

fn named(text: &str) -> String {
    hex(&Sha256::digest(text.to_lowercase())[..16])
}

fn safe_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn gone_is_fine(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

// Folders only this user can open; Windows keeps the data folder per user already.
fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

fn private_file(file: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)
}

// Every file under `folder` with its size and last change, without those that go meanwhile.
fn files_under(folder: &Path, found: &mut Vec<(PathBuf, u64, SystemTime)>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let about = match entry.metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            about => about?,
        };
        if about.is_dir() {
            files_under(&entry.path(), found)?;
        } else {
            found.push((entry.path(), about.len(), about.modified()?));
        }
    }
    Ok(())
}

// Deletes all that can be under `folder`, itself left; the first failure.
fn empty(folder: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut done = Ok(());
    for entry in entries {
        let gone = entry.and_then(|entry| {
            let path = entry.path();
            gone_is_fine(if entry.file_type()?.is_dir() {
                empty(&path).and_then(|()| fs::remove_dir(&path))
            } else {
                fs::remove_file(&path)
            })
        });
        done = done.and(gone);
    }
    done
}

impl ReviewNotes {
    pub fn new(data_dir: &Path) -> Self {
        let marker = data_dir.join(REMOVED);
        Self {
            root: data_dir.join(FOLDER),
            removed: Mutex::new(marker.exists()),
            marker,
        }
    }

    fn folder(&self, account: &str, pull: &str) -> PathBuf {
        self.root.join(named(account)).join(named(pull))
    }

    // The notes of one pull request, oldest first. A file that can't be read, or holds a note of
    // another name and so could never be dropped, is left out and left alone.
    fn read(&self, account: &str, pull: &str) -> io::Result<Vec<ReviewNote>> {
        let mut files = Vec::new();
        files_under(&self.folder(account, pull), &mut files)?;
        files.sort_by_key(|(_, _, changed)| *changed);
        let kept = files
            .iter()
            .filter(|(file, ..)| file.to_string_lossy().ends_with(ENDING));
        let read = kept.filter_map(|(file, ..)| {
            let note = fs::read(file)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<ReviewNote>(&bytes).ok())
                .filter(|note| file.ends_with(format!("{}{ENDING}", note.id)));
            if note.is_none() {
                // Without the reason, which may quote the words.
                eprintln!("Left out an unsent review comment that can't be read.");
            }
            note
        });
        Ok(read.collect())
    }

    // Replaced whole and synced, so a crash leaves the old words or the new ones.
    fn write(&self, account: &str, pull: &str, note: &ReviewNote) -> CommandResult<()> {
        if !safe_id(&note.id) {
            return Err(invalid("That isn’t a review comment."));
        }
        if note.body.chars().count() > MAX_WORDS {
            return Err(invalid(TOO_LONG));
        }
        let removed = lock(&self.removed);
        if *removed {
            return Err(CommandError::new(ErrorCode::PolicyDenied, NOT_SIGNED_IN));
        }
        let folder = self.folder(account, pull);
        let file = folder.join(format!("{}{ENDING}", note.id));
        let text = serde_json::to_vec(note).map_err(CommandError::internal)?;
        let mut files = Vec::new();
        files_under(&self.root, &mut files).map_err(CommandError::internal)?;
        let others: u64 = files
            .iter()
            .filter(|(each, ..)| *each != file)
            .map(|(_, size, _)| size)
            .sum();
        if others + text.len() as u64 > MAX_TOTAL {
            return Err(invalid(FULL));
        }
        private_folder(&folder)
            .and_then(|()| {
                let next = folder.join(format!("{}{HALF_WRITTEN}", note.id));
                let mut open = private_file(&next)?;
                open.write_all(&text)?;
                open.sync_all()?;
                fs::rename(&next, &file)
            })
            .map_err(CommandError::internal)
    }

    fn drop_note(&self, account: &str, pull: &str, id: &str) -> CommandResult<()> {
        if !safe_id(id) {
            return Err(invalid("That isn’t a review comment."));
        }
        let _removed = lock(&self.removed);
        let folder = self.folder(account, pull);
        for ending in [ENDING, HALF_WRITTEN] {
            gone_is_fine(fs::remove_file(folder.join(format!("{id}{ending}"))))
                .map_err(CommandError::internal)?;
        }
        Ok(())
    }

    // The GitHub account was removed from this device: its notes go, and none come after. The
    // folder itself stays, as iOS marks it to be left out of backups.
    pub fn forget(&self) -> io::Result<()> {
        let mut removed = lock(&self.removed);
        *removed = true;
        // What can't be deleted now is tried again at the next start or token.
        if let Err(error) = File::create(&self.marker) {
            eprintln!("Couldn't note that the GitHub account was removed: {error}");
        }
        empty(&self.root)
    }

    pub fn is_removed(&self) -> bool {
        *lock(&self.removed)
    }

    // A token is given, so notes are kept again, once none of the removed account's are left.
    // `Err` names what the user has to delete.
    pub fn reopen(&self) -> Result<(), String> {
        let mut removed = lock(&self.removed);
        if *removed {
            empty(&self.root).map_err(|error| {
                format!(
                    "Couldn’t delete the removed account’s unsent review comments. Delete what is \
                     in {}, then save the token again. {error}",
                    self.root.display()
                )
            })?;
            gone_is_fine(fs::remove_file(&self.marker)).map_err(|error| {
                format!(
                    "Couldn’t finish removing the last account. Delete {}, then save the token \
                     again. {error}",
                    self.marker.display()
                )
            })?;
            *removed = false;
        }
        Ok(())
    }

    // At launch: drops what a crash left half-written, and all that a removed account left.
    // Notes themselves never go by age.
    pub fn tidy(&self) -> io::Result<()> {
        let removed = lock(&self.removed);
        if *removed {
            return empty(&self.root);
        }
        let mut files = Vec::new();
        files_under(&self.root, &mut files)?;
        for (file, ..) in files {
            if file.to_string_lossy().ends_with(HALF_WRITTEN) {
                gone_is_fine(fs::remove_file(file))?;
            }
        }
        Ok(())
    }
}

impl App {
    // `account` is the one the window read its notes under: a write for another is refused, so
    // words never land with someone else's.
    async fn on_notes<T: Send + 'static>(
        &self,
        account: String,
        pull: &str,
        work: impl FnOnce(&ReviewNotes, &str, &IssueRef) -> CommandResult<T> + Send + 'static,
    ) -> CommandResult<T> {
        let pull = parse_pull(pull)?;
        let current = self.github.account();
        if !current.is_some_and(|login| login.eq_ignore_ascii_case(&account)) {
            return Err(CommandError::new(ErrorCode::PolicyDenied, NOT_SIGNED_IN));
        }
        let notes = std::sync::Arc::clone(&self.github.review_notes);
        tokio::task::spawn_blocking(move || work(&notes, &account, &pull))
            .await
            .map_err(CommandError::internal)?
    }

    pub async fn github_review_notes(&self, pull: String) -> CommandResult<KeptReview> {
        let (account, sign_in) = self.github.signed_in();
        let Some(account) = account else {
            return Ok(KeptReview {
                account: None,
                sign_in,
                notes: Vec::new(),
            });
        };
        let notes = self
            .on_notes(account.clone(), &pull, |notes, account, pull| {
                notes
                    .read(account, &pull.to_string())
                    .map_err(CommandError::internal)
            })
            .await?;
        Ok(KeptReview {
            account: Some(account),
            sign_in,
            notes,
        })
    }

    pub async fn github_keep_review_note(
        &self,
        account: String,
        pull: String,
        note: ReviewNote,
    ) -> CommandResult<()> {
        self.on_notes(account, &pull, move |notes, account, pull| {
            notes.write(account, &pull.to_string(), &note)
        })
        .await
    }

    pub async fn github_drop_review_note(
        &self,
        account: String,
        pull: String,
        id: String,
    ) -> CommandResult<()> {
        self.on_notes(account, &pull, move |notes, account, pull| {
            notes.drop_note(account, &pull.to_string(), &id)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PULL: &str = "octo/notes#12";

    fn note(id: &str, body: &str) -> ReviewNote {
        ReviewNote {
            id: id.to_owned(),
            kind: "pending".to_owned(),
            path: "lib/week.dart".to_owned(),
            side: "RIGHT".to_owned(),
            from_line: 11,
            to_line: 11,
            code: "final day = 1;".to_owned(),
            around: "0 final day = 1;".to_owned(),
            reply_to: None,
            body: body.to_owned(),
        }
    }

    fn kept(data: &Path) -> ReviewNotes {
        ReviewNotes::new(data)
    }

    fn files(notes: &ReviewNotes) -> Vec<PathBuf> {
        let mut found = Vec::new();
        files_under(&notes.root, &mut found).unwrap();
        found.into_iter().map(|(file, ..)| file).collect()
    }

    #[test]
    fn notes_come_back_only_for_their_account_and_pull_request() {
        let data = tempfile::tempdir().unwrap();
        let first = note("a1", "Wait for it.");
        kept(data.path()).write("Ada", PULL, &first).unwrap();

        let notes = kept(data.path());
        assert_eq!(notes.read("ada", "Octo/Notes#12").unwrap(), [first]);
        assert_eq!(notes.read("grace", PULL).unwrap(), []);
        assert_eq!(notes.read("ada", "octo/notes#1").unwrap(), []);
        assert_eq!(notes.read("ada", "octo/other#12").unwrap(), []);
    }

    #[test]
    fn two_windows_keep_each_others_notes() {
        let data = tempfile::tempdir().unwrap();
        let (one, two) = (kept(data.path()), kept(data.path()));
        one.write("ada", PULL, &note("a1", "One.")).unwrap();
        two.write("ada", PULL, &note("b1", "Two.")).unwrap();
        one.write("ada", PULL, &note("a1", "One, longer.")).unwrap();
        two.drop_note("ada", PULL, "b1").unwrap();
        two.drop_note("ada", PULL, "b1").unwrap();
        assert_eq!(one.read("ada", PULL).unwrap(), [note("a1", "One, longer.")]);
    }

    #[test]
    fn damaged_and_newer_files_cost_only_themselves() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Whole.")).unwrap();
        let folder = notes.folder("ada", PULL);
        fs::write(folder.join("a2.v1.json"), "{\"id\":").unwrap();
        fs::write(folder.join("a3.v2.json"), "{\"later\":true}").unwrap();
        fs::write(folder.join("a4.tmp"), "half").unwrap();

        assert_eq!(notes.read("ada", PULL).unwrap(), [note("a1", "Whole.")]);
        notes.write("ada", PULL, &note("a5", "After.")).unwrap();
        assert_eq!(notes.read("ada", PULL).unwrap().len(), 2);
        let newer = fs::read_to_string(folder.join("a3.v2.json")).unwrap();
        assert_eq!(newer, "{\"later\":true}");
    }

    #[test]
    fn removing_the_account_deletes_its_notes_and_refuses_later_ones() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Mine.")).unwrap();
        notes.forget().unwrap();
        let left = || fs::read_dir(&notes.root).unwrap().count();
        assert_eq!(left(), 0);
        assert!(notes.write("ada", PULL, &note("a1", "Late.")).is_err());
        assert_eq!(left(), 0);

        notes.reopen().unwrap();
        notes.write("ada", PULL, &note("a1", "Again.")).unwrap();
        assert_eq!(notes.read("ada", PULL).unwrap().len(), 1);
        kept(data.path()).tidy().unwrap();
        assert_eq!(notes.read("ada", PULL).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_note_that_cant_be_deleted_spares_no_other_and_goes_at_the_next_start_or_token() {
        use std::os::unix::fs::PermissionsExt;

        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        let pulls = ["octo/notes#1", "octo/notes#2", "octo/notes#3"];
        for pull in pulls {
            notes.write("ada", pull, &note("a1", "Mine.")).unwrap();
        }
        let stuck = notes.folder("ada", pulls[1]);
        let allow = |mode| fs::set_permissions(&stuck, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        assert!(notes.forget().is_err());
        assert_eq!(files(&notes), [stuck.join("a1.v1.json")]);
        // Nobody signs in over them.
        assert!(notes.reopen().is_err());
        assert!(notes.is_removed());

        allow(0o700);
        let again = kept(data.path());
        assert!(again.is_removed());
        again.tidy().unwrap();
        assert!(files(&again).is_empty());
        again.reopen().unwrap();
        assert!(!kept(data.path()).is_removed());
    }

    #[test]
    fn only_half_written_files_are_cleared_however_old_the_notes() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Old.")).unwrap();
        let folder = notes.folder("ada", PULL);
        fs::write(folder.join("a3.v2.json"), "{\"later\":true}").unwrap();
        for file in files(&notes) {
            let open = File::options().write(true).open(file).unwrap();
            open.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
        fs::write(folder.join("a4.tmp"), "half").unwrap();
        notes.tidy().unwrap();
        let mut left = files(&notes);
        left.sort();
        assert_eq!(
            left,
            ["a1.v1.json", "a3.v2.json"].map(|name| folder.join(name))
        );
    }

    #[test]
    fn a_dropped_note_leaves_no_half_written_words() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Sent.")).unwrap();
        fs::write(notes.folder("ada", PULL).join("a1.tmp"), "Sent").unwrap();
        notes.drop_note("ada", PULL, "a1").unwrap();
        assert!(files(&notes).is_empty());
    }

    #[test]
    fn a_note_under_another_files_name_is_left_out() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Mine.")).unwrap();
        let folder = notes.folder("ada", PULL);
        fs::copy(folder.join("a1.v1.json"), folder.join("a2.v1.json")).unwrap();
        assert_eq!(notes.read("ada", PULL).unwrap(), [note("a1", "Mine.")]);
    }

    #[test]
    fn too_long_or_too_much_is_refused_and_deletes_nothing() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        let longest = "é".repeat(MAX_WORDS);
        notes.write("ada", PULL, &note("a1", &longest)).unwrap();
        let over = notes.write("ada", PULL, &note("a1", &format!("{longest}é")));
        assert_eq!(over.unwrap_err().code(), ErrorCode::PathInvalid);

        let filler = notes.root.join("filler");
        let file = File::create(&filler).unwrap();
        file.set_len(MAX_TOTAL).unwrap();
        assert!(notes.write("ada", PULL, &note("a2", "More.")).is_err());
        fs::remove_file(filler).unwrap();
        assert_eq!(notes.read("ada", PULL).unwrap(), [note("a1", &longest)]);
    }

    #[test]
    fn an_id_never_names_another_file() {
        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        for id in ["", "../a", "a/b", "a.b", &"a".repeat(41)] {
            assert!(notes.write("ada", PULL, &note(id, "Out.")).is_err());
            assert!(notes.drop_note("ada", PULL, id).is_err());
        }
        assert!(files(&notes).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_open_them() {
        use std::os::unix::fs::PermissionsExt;

        let data = tempfile::tempdir().unwrap();
        let notes = kept(data.path());
        notes.write("ada", PULL, &note("a1", "Private.")).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&notes.root), 0o700);
        assert_eq!(mode(&files(&notes)[0]), 0o600);
    }
}
