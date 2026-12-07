// Text and links shared to CortexMD from Android's share sheet (docs/03 §5). MainActivity
// drops each share as `<data dir>/shared-inbox/<time>.json` (`{ text, subject }`, written to
// a `.tmp` file first); the webview asks for them to be captured when it starts and each
// time the app comes back to the foreground.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const SHARED_FOLDER: &str = "shared-inbox";

#[derive(Debug, Deserialize)]
struct Shared {
    #[serde(default)]
    text: String,
    #[serde(default)]
    subject: Option<String>,
}

// The shares waiting in `dir`, oldest first; none when the folder isn't there.
pub fn waiting(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut shares = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            shares.push(path);
        }
    }
    // Named by the time they were shared.
    shares.sort();
    Ok(shares)
}

// The share's text and subject; None if the file isn't a share, so it is dropped rather than
// read again at every start.
pub fn read(file: &Path) -> io::Result<Option<(String, Option<String>)>> {
    let bytes = fs::read(file)?;
    Ok(serde_json::from_slice::<Shared>(&bytes)
        .ok()
        .map(|shared| (shared.text, shared.subject)))
}

// The command, named `share_inbox::mobile::capture_shared` where commands are listed.
#[cfg(mobile)]
pub mod mobile {
    use tauri::{AppHandle, Emitter, Manager, State};

    use super::*;
    use crate::capture::{capture_on_device, shared_capture};
    use crate::commands::{CommandError, CommandResult};
    use crate::{AppState, VAULT_CHANGED};

    // Captures every waiting share, oldest first, and removes it; resolves to the inbox notes
    // they went to. A share that can't be captured now (no vault open) stays for next time.
    #[tauri::command]
    pub async fn capture_shared(
        app: AppHandle,
        state: State<'_, AppState>,
    ) -> CommandResult<Vec<String>> {
        let _one_at_a_time = state.sharing.lock().await;
        let dir = app
            .path()
            .data_dir()
            .map_err(CommandError::internal)?
            .join(SHARED_FOLDER);
        let mut captured = Vec::new();
        for file in waiting(&dir).map_err(CommandError::internal)? {
            let share = read(&file).map_err(CommandError::internal)?;
            let Some((text, subject)) = share else {
                eprintln!("Dropped a share that isn't readable: {}", file.display());
                remove(&file);
                continue;
            };
            if let Some((text, link)) = shared_capture(&text, subject.as_deref()) {
                let path = capture_on_device(&state.sides, text, link).await?;
                if !captured.contains(&path) {
                    captured.push(path);
                }
            }
            remove(&file);
        }
        if !captured.is_empty() {
            // Open notes and the page list catch up, as after another app's edit.
            let _ = app.emit(VAULT_CHANGED, &captured);
        }
        Ok(captured)
    }

    fn remove(file: &Path) {
        if let Err(error) = fs::remove_file(file) {
            eprintln!("Couldn't remove the share {}: {error}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_shares_are_listed_oldest_first_and_partial_ones_skipped() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("200.json"), "{}").unwrap();
        fs::write(dir.path().join("100.json"), "{}").unwrap();
        fs::write(dir.path().join("300.json.tmp"), "{").unwrap();
        let names: Vec<_> = waiting(dir.path())
            .unwrap()
            .iter()
            .map(|path| path.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["100.json", "200.json"]);
    }

    #[test]
    fn with_no_share_folder_nothing_waits() {
        let dir = tempfile::tempdir().unwrap();
        assert!(waiting(&dir.path().join(SHARED_FOLDER)).unwrap().is_empty());
    }

    #[test]
    fn a_share_reads_back_its_text_and_subject() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1.json");
        fs::write(
            &file,
            r#"{"text":"https://example.com","subject":"Example"}"#,
        )
        .unwrap();
        assert_eq!(
            read(&file).unwrap(),
            Some(("https://example.com".to_owned(), Some("Example".to_owned()),)),
        );
        fs::write(&file, r#"{"text":"Just text"}"#).unwrap();
        assert_eq!(read(&file).unwrap(), Some(("Just text".to_owned(), None)));
    }

    #[test]
    fn a_damaged_share_reads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1.json");
        fs::write(&file, "not json").unwrap();
        assert_eq!(read(&file).unwrap(), None);
    }
}
