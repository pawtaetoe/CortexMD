// A Notion export zip read as one tree of files (docs/03 §6, Zips). Notion splits large
// exports into `…-Part-N.zip` files inside one zip, so a zip holding only zips reads as their
// files together. A name that is absolute or climbs out with `..` refuses the whole export.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek};
use std::path::Path;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zip::ZipArchive;

use crate::error::{Result, VaultError};

const HASH_CHUNK: usize = 64 * 1024;
// Finder's metadata, never part of an export.
const MAC_METADATA: &str = "__MACOSX/";

enum Part {
    File(ZipArchive<File>),
    Memory(ZipArchive<Cursor<Vec<u8>>>),
}

#[derive(Clone, Copy)]
struct Entry {
    part: usize,
    index: usize,
    size: u64,
}

pub(crate) struct Archive {
    parts: Vec<Part>,
    // Each file by its name in the export: `/`-separated, NFC.
    entries: BTreeMap<String, Entry>,
    hash: String,
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let hash = file_hash(path)?;
        let outer = ZipArchive::new(File::open(path)?).map_err(|_| not_a_zip())?;
        let mut archive = Self {
            parts: vec![Part::File(outer)],
            entries: BTreeMap::new(),
            hash,
        };
        let listed = archive.list(0)?;
        let is_zip = |name: &String| name.to_lowercase().ends_with(".zip");
        if !listed.is_empty() && listed.keys().all(is_zip) {
            for (_, entry) in listed {
                let bytes = archive.read_entry(entry)?;
                let part = ZipArchive::new(Cursor::new(bytes)).map_err(|_| not_a_zip())?;
                archive.parts.push(Part::Memory(part));
                let inner = archive.list(archive.parts.len() - 1)?;
                for (name, entry) in inner {
                    archive.entries.entry(name).or_insert(entry);
                }
            }
        } else {
            archive.entries = listed;
        }
        Ok(archive)
    }

    // The SHA-256 of the zip file, as 64 lowercase hex digits.
    pub(crate) fn hash(&self) -> &str {
        &self.hash
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    // The size of the file named `name`, or None if the export has no such file.
    pub(crate) fn size(&self, name: &str) -> Option<u64> {
        self.entries.get(name).map(|entry| entry.size)
    }

    // The bytes of the file named `name`; NotFound if there is none.
    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let entry = *self
            .entries
            .get(name)
            .ok_or_else(|| VaultError::NotFound(name.to_owned()))?;
        self.read_entry(entry)
    }

    // Reads no more than the size the zip declares, so a forged header can't grow it.
    fn read_entry(&mut self, entry: Entry) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match &mut self.parts[entry.part] {
            Part::File(zip) => read_limited(zip, entry, &mut bytes)?,
            Part::Memory(zip) => read_limited(zip, entry, &mut bytes)?,
        }
        Ok(bytes)
    }

    // The files of part `part`, by name; refuses the export for any unsafe name.
    fn list(&mut self, part: usize) -> Result<BTreeMap<String, Entry>> {
        let mut listed = BTreeMap::new();
        let len = match &self.parts[part] {
            Part::File(zip) => zip.len(),
            Part::Memory(zip) => zip.len(),
        };
        for index in 0..len {
            let (name, size, is_dir) = match &mut self.parts[part] {
                Part::File(zip) => describe(zip, index)?,
                Part::Memory(zip) => describe(zip, index)?,
            };
            let name = safe_name(&name)?;
            if is_dir || name.ends_with('/') || name.starts_with(MAC_METADATA) {
                continue;
            }
            listed.entry(name).or_insert(Entry { part, index, size });
        }
        Ok(listed)
    }
}

fn describe<R: Read + Seek>(zip: &mut ZipArchive<R>, index: usize) -> Result<(String, u64, bool)> {
    let file = zip.by_index(index).map_err(|_| not_a_zip())?;
    let name = file.name().map_err(|_| not_a_zip())?.into_owned();
    Ok((name, file.size(), file.is_dir()))
}

fn read_limited<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    entry: Entry,
    bytes: &mut Vec<u8>,
) -> Result<()> {
    let file = zip.by_index(entry.index).map_err(|_| not_a_zip())?;
    file.take(entry.size).read_to_end(bytes)?;
    Ok(())
}

// `name` with `/` separators and NFC, or the refusal when it is absolute or climbs out.
fn safe_name(name: &str) -> Result<String> {
    let unified: String = name.replace('\\', "/").nfc().collect();
    // A Windows drive, as in `C:` or `C:\`.
    let drive = matches!(unified.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let escapes =
        unified.starts_with('/') || drive || unified.split('/').any(|segment| segment == "..");
    if escapes {
        return Err(VaultError::ImportRefused(format!(
            "This zip has a file outside its own folder (“{name}”), so nothing was imported. Export from Notion again, then try again."
        )));
    }
    Ok(unified.trim_start_matches("./").to_owned())
}

fn file_hash(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; HASH_CHUNK];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => hasher.update(&chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn not_a_zip() -> VaultError {
    VaultError::ImportRefused(
        "That file isn’t a zip CortexMD can read. In Notion, export as Markdown & CSV, then choose the zip it gives you.".to_owned(),
    )
}
