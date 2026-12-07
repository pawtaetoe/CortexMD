use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::num::ParseIntError;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store::atomic_fs::{publish, remove_durable, remove_empty_dirs, rename_new};

// One redo step of a multi-file op; paths are relative to the vault root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    Publish { temp: String, target: String },
    Remove { target: String },
    // A file or folder moved whole, never over an existing entry.
    Rename(Move),
}

// An entry moved whole, paths from the vault root. `from_name` is `from`'s own name on
// disk when it isn't valid UTF-8; `from` then shows it lossily.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<OsName>,
}

impl Move {
    pub fn new(from: &str, to: &str) -> Self {
        Self {
            from: from.to_owned(),
            to: to.to_owned(),
            from_name: None,
        }
    }

    // Where `from` is on disk.
    pub fn source(&self, root: &Path) -> PathBuf {
        let path = root.join(&self.from);
        match &self.from_name {
            Some(name) => path.with_file_name(&name.0),
            None => path,
        }
    }
}

// A file name kept losslessly in the journal as hex: bytes on Unix, UTF-16 units on Windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OsName(OsString);

impl OsName {
    pub fn new(name: &OsStr) -> Self {
        Self(name.to_owned())
    }
}

impl From<OsName> for String {
    fn from(name: OsName) -> Self {
        #[cfg(unix)]
        let hex = {
            use std::os::unix::ffi::OsStrExt;
            name.0
                .as_bytes()
                .iter()
                .map(|unit| format!("{unit:02x}"))
                .collect()
        };
        #[cfg(windows)]
        let hex = {
            use std::os::windows::ffi::OsStrExt;
            name.0
                .encode_wide()
                .map(|unit| format!("{unit:04x}"))
                .collect()
        };
        hex
    }
}

impl TryFrom<String> for OsName {
    type Error = &'static str;

    fn try_from(hex: String) -> Result<Self, Self::Error> {
        #[cfg(unix)]
        let name = {
            use std::os::unix::ffi::OsStringExt;
            hex_units(&hex, u8::from_str_radix).map(OsString::from_vec)
        };
        #[cfg(windows)]
        let name = {
            use std::os::windows::ffi::OsStringExt;
            hex_units(&hex, u16::from_str_radix).map(|units| OsString::from_wide(&units))
        };
        name.map(Self)
            .ok_or("a file name in the journal isn't whole hex units")
    }
}

// Fixed-width hex units, two digits per byte of `T`; never empty.
fn hex_units<T>(hex: &str, parse: fn(&str, u32) -> Result<T, ParseIntError>) -> Option<Vec<T>> {
    let width = 2 * size_of::<T>();
    let whole = !hex.is_empty() && hex.len().is_multiple_of(width);
    if !whole || !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len())
        .step_by(width)
        .map(|at| parse(&hex[at..at + width], 16).ok())
        .collect()
}

impl Step {
    // The path the step writes to or removes.
    pub fn target(&self) -> &str {
        match self {
            Self::Publish { target, .. } | Self::Remove { target } => target,
            Self::Rename(moved) => &moved.to,
        }
    }

    pub fn is_rename(&self) -> bool {
        matches!(self, Self::Rename { .. })
    }

    // Idempotent: a missing temp file means its rename already happened.
    pub fn apply(&self, root: &Path) -> io::Result<()> {
        match self {
            // Done once `from` is gone by its exact name: a case-insensitive lookup could
            // find the page that kept the name.
            Self::Rename(moved) => {
                let from = moved.source(root);
                match is_listed(&from)? {
                    true => rename_new(&from, &root.join(&moved.to)),
                    false => Ok(()),
                }
            }
            Self::Publish { temp, target } => {
                let temp = root.join(temp);
                if temp.exists() {
                    publish(&temp, &root.join(target))?;
                }
                Ok(())
            }
            // Also drops folders the delete left empty, e.g. a moved page's sub-page folder.
            Self::Remove { target } => {
                let target = root.join(target);
                remove_durable(&target)?;
                match target.parent() {
                    Some(parent) => remove_empty_dirs(root, parent),
                    None => Ok(()),
                }
            }
        }
    }
}

// Whether `path`'s folder lists an entry by exactly its name, byte for byte.
pub(crate) fn is_listed(path: &Path) -> io::Result<bool> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(false);
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    for entry in entries {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::store::atomic_fs::stage;

    #[test]
    fn steps_can_be_applied_twice() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let temp = stage(&root.join("staging"), b"new").unwrap();
        fs::write(root.join("old.md"), b"old").unwrap();
        let steps = [
            Step::Publish {
                temp: temp
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                target: "dir/new.md".to_owned(),
            },
            Step::Remove {
                target: "old.md".to_owned(),
            },
        ];
        for _ in 0..2 {
            for step in &steps {
                step.apply(root).unwrap();
            }
        }
        assert_eq!(fs::read(root.join("dir/new.md")).unwrap(), b"new");
        assert!(!root.join("old.md").exists());
    }

    #[test]
    fn remove_drops_emptied_folders_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("a/b/c")).unwrap();
        fs::write(root.join("a/keep.md"), b"keep").unwrap();
        fs::write(root.join("a/b/c/x.md"), b"x").unwrap();
        let step = Step::Remove {
            target: "a/b/c/x.md".to_owned(),
        };
        step.apply(root).unwrap();
        assert!(!root.join("a/b").exists());
        assert!(root.join("a/keep.md").exists());
        step.apply(root).unwrap();
    }

    #[test]
    fn a_rename_applied_twice_moves_only_its_own_entry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("Idea.md"), b"kept").unwrap();
        fs::create_dir(root.join("old")).unwrap();
        fs::write(root.join("old/x.md"), b"x").unwrap();
        let step = Step::Rename(Move::new("old", "new"));
        step.apply(root).unwrap();
        step.apply(root).unwrap();
        assert_eq!(fs::read(root.join("new/x.md")).unwrap(), b"x");
        assert!(!root.join("old").exists());
        // Another case of a kept name is never taken for the entry to move.
        let other_case = Step::Rename(Move::new("idea.md", "idea-2.md"));
        other_case.apply(root).unwrap();
        assert_eq!(fs::read(root.join("Idea.md")).unwrap(), b"kept");
        assert!(!is_listed(&root.join("idea-2.md")).unwrap());
    }

    #[test]
    fn serializes_as_tagged_json() {
        let step = Step::Remove {
            target: "a.md".to_owned(),
        };
        let json = serde_json::to_string(&step).unwrap();
        assert_eq!(json, r#"{"kind":"remove","target":"a.md"}"#);
        assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
        // A rename of a UTF-8 name reads as journals before `from_name` wrote it.
        let step = Step::Rename(Move::new("a:b.md", "a-b.md"));
        let json = serde_json::to_string(&step).unwrap();
        assert_eq!(json, r#"{"kind":"rename","from":"a:b.md","to":"a-b.md"}"#);
        assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
    }

    // Linux names are bytes, so one that isn't UTF-8 can be made there (APFS refuses it).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_rename_keeps_a_name_that_isnt_utf8_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("dir")).unwrap();
        let name = OsStr::from_bytes(b"caf\xe9.md");
        let twin = OsStr::from_bytes(b"caf\xe8.md");
        fs::write(root.join("dir").join(name), b"mine").unwrap();
        fs::write(root.join("dir").join(twin), b"twin").unwrap();
        let step = Step::Rename(Move {
            from: "dir/caf\u{fffd}.md".to_owned(),
            to: "dir/caf\u{fffd}-2.md".to_owned(),
            from_name: Some(OsName::new(name)),
        });
        let json = serde_json::to_string(&step).unwrap();
        assert!(json.ends_with(r#""from_name":"636166e92e6d64"}"#), "{json}");
        let step: Step = serde_json::from_str(&json).unwrap();
        for _ in 0..2 {
            step.apply(root).unwrap();
        }
        let moved = fs::read(root.join("dir/caf\u{fffd}-2.md")).unwrap();
        assert_eq!(moved, b"mine");
        assert_eq!(fs::read(root.join("dir").join(twin)).unwrap(), b"twin");
        assert!(!is_listed(&root.join("dir").join(name)).unwrap());
    }

    // NTFS names are UTF-16 units, so one with a lone surrogate can be made there.
    #[cfg(windows)]
    #[test]
    fn a_rename_keeps_a_wide_name_with_a_lone_surrogate_unit_for_unit() {
        use std::os::windows::ffi::OsStringExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("dir")).unwrap();
        let wide =
            |surrogate: u16| OsString::from_wide(&[0x63, 0x61, 0x66, surrogate, 0x2e, 0x6d, 0x64]);
        let (name, twin) = (wide(0xd800), wide(0xdc00));
        fs::write(root.join("dir").join(&name), b"mine").unwrap();
        fs::write(root.join("dir").join(&twin), b"twin").unwrap();
        let step = Step::Rename(Move {
            from: "dir/caf\u{fffd}.md".to_owned(),
            to: "dir/caf\u{fffd}-2.md".to_owned(),
            from_name: Some(OsName::new(&name)),
        });
        let json = serde_json::to_string(&step).unwrap();
        assert!(
            json.ends_with(r#""from_name":"006300610066d800002e006d0064"}"#),
            "{json}"
        );
        let step: Step = serde_json::from_str(&json).unwrap();
        for _ in 0..2 {
            step.apply(root).unwrap();
        }
        let moved = fs::read(root.join("dir/caf\u{fffd}-2.md")).unwrap();
        assert_eq!(moved, b"mine");
        assert_eq!(fs::read(root.join("dir").join(&twin)).unwrap(), b"twin");
        assert!(!is_listed(&root.join("dir").join(&name)).unwrap());
    }

    #[test]
    fn a_name_that_isnt_whole_hex_units_is_refused() {
        let step = |name: &str| {
            let json = format!(r#"{{"kind":"rename","from":"a","to":"b","from_name":"{name}"}}"#);
            serde_json::from_str::<Step>(&json)
        };
        for broken in ["", "6", "6g", "+f", "61 "] {
            assert!(step(broken).is_err(), "{broken}");
        }
        assert!(step("61626364").is_ok());
    }
}
