// The vault's format marker, `.cortex/vault.json` (docs/01 §1, docs/05 §3).

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use crate::error::{Result, VaultError};
use crate::notes::folder::CORTEX_DIR;
use crate::store::atomic_fs::write_atomic;

// The newest vault format this build reads and writes.
const VAULT_FORMAT: u32 = 1;
const FORMAT_FILE: &str = "vault.json";

// Keys other than `format` are a later format's business.
#[derive(Deserialize)]
struct Marker {
    format: u32,
}

// The format the vault at `root` records, or None if no CortexMD has written one yet.
pub(crate) fn recorded_format(root: &Path) -> Result<Option<u32>> {
    let bytes = match fs::read(root.join(CORTEX_DIR).join(FORMAT_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let marker: Marker =
        serde_json::from_slice(&bytes).map_err(|_| VaultError::FormatUnreadable)?;
    Ok(Some(marker.format))
}

// Whether the vault at `root` was made by a newer CortexMD, so this one only reads it.
pub(crate) fn is_newer(root: &Path) -> Result<bool> {
    Ok(recorded_format(root)?.is_some_and(|format| format > VAULT_FORMAT))
}

// Records this build's format in a vault that has none yet; a recorded one is never changed.
// Every vault is local for now (docs/01 §1); no `storage` also means local.
pub(crate) fn record_format(root: &Path) -> Result<()> {
    if recorded_format(root)?.is_none() {
        let marker = format!("{{ \"format\": {VAULT_FORMAT}, \"storage\": \"local\" }}\n");
        write_atomic(&root.join(CORTEX_DIR).join(FORMAT_FILE), marker.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(root: &Path, text: &str) {
        fs::create_dir_all(root.join(CORTEX_DIR)).unwrap();
        fs::write(root.join(CORTEX_DIR).join(FORMAT_FILE), text).unwrap();
    }

    #[test]
    fn a_vault_without_a_marker_records_none_until_one_is_written() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(recorded_format(dir.path()).unwrap(), None);
        fs::create_dir(dir.path().join(CORTEX_DIR)).unwrap();
        record_format(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(".cortex/vault.json")).unwrap(),
            "{ \"format\": 1, \"storage\": \"local\" }\n",
        );
        assert_eq!(recorded_format(dir.path()).unwrap(), Some(1));
    }

    #[test]
    fn a_recorded_format_is_never_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        marker(dir.path(), "{\"format\": 2, \"since\": \"2027\"}");
        record_format(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(".cortex/vault.json")).unwrap(),
            "{\"format\": 2, \"since\": \"2027\"}",
        );
    }

    #[test]
    fn only_a_format_past_this_builds_is_newer() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_newer(dir.path()).unwrap());
        marker(dir.path(), "{ \"format\": 1 }");
        assert!(!is_newer(dir.path()).unwrap());
        marker(dir.path(), "{ \"format\": 2 }");
        assert!(is_newer(dir.path()).unwrap());
    }

    #[test]
    fn a_damaged_marker_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        marker(dir.path(), "{ \"format\": ");
        assert!(matches!(
            recorded_format(dir.path()),
            Err(VaultError::FormatUnreadable)
        ));
        marker(dir.path(), "{ \"version\": 1 }");
        assert!(matches!(
            recorded_format(dir.path()),
            Err(VaultError::FormatUnreadable)
        ));
    }
}
