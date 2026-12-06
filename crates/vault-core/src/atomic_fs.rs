use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

// Temp file + fsync + rename + parent fsync: readers see old or new, never partial.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = stage(parent_of(target)?, bytes)?;
    publish(&temp, target).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

// Writes `bytes` to a new fsynced temp file in `dir` and returns its path.
pub fn stage(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    ensure_dir(dir)?;
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".{}-{unique}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.map(|()| temp)
}

// Atomically moves a staged file over `target` and makes the rename durable.
pub fn publish(temp: &Path, target: &Path) -> io::Result<()> {
    let parent = parent_of(target)?;
    ensure_dir(parent)?;
    replace(temp, target)?;
    sync_dir(parent)
}

// Renames a file or folder, never over an entry already at `to`, and makes it durable.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    move_new(from, to)?;
    sync_dir(parent_of(to)?)
}

// Idempotent, so journal replay can repeat it.
pub fn remove_durable(target: &Path) -> io::Result<()> {
    match fs::remove_file(target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    }
    sync_dir(parent_of(target)?)
}

// Removes `dir` and its ancestors below `root` while empty; stops at the first that is not.
pub fn remove_empty_dirs(root: &Path, dir: &Path) -> io::Result<()> {
    let mut current = dir;
    let mut removed = false;
    while current != root && current.starts_with(root) {
        // Not empty, already gone, or held open: leave it.
        if fs::remove_dir(current).is_err() {
            break;
        }
        removed = true;
        current = parent_of(current)?;
    }
    match removed {
        true => sync_dir(current),
        false => Ok(()),
    }
}

// Deletes every file in `dir`, creating it if missing.
pub fn clear_dir(dir: &Path) -> io::Result<()> {
    ensure_dir(dir)?;
    for entry in fs::read_dir(dir)? {
        fs::remove_file(entry?.path())?;
    }
    Ok(())
}

fn parent_of(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))
}

// Creates missing directories and makes each new entry durable in its parent.
fn ensure_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    ensure_dir(parent_of(dir)?)?;
    match fs::create_dir(dir) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    sync_dir(parent_of(dir)?)
}

#[cfg(unix)]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

// The kernel refuses to replace `to`, in the same step as the rename.
#[cfg(target_os = "linux")]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from_c, to_c) = (c_path(from)?, c_path(to)?);
    // SAFETY: Both are NUL-terminated paths that outlive the call.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from_c.as_ptr(),
            libc::AT_FDCWD,
            to_c.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    no_replace_result(result, from, to)
}

#[cfg(target_vendor = "apple")]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from_c, to_c) = (c_path(from)?, c_path(to)?);
    // SAFETY: Both are NUL-terminated paths that outlive the call.
    let result = unsafe { libc::renamex_np(from_c.as_ptr(), to_c.as_ptr(), libc::RENAME_EXCL) };
    no_replace_result(result, from, to)
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(io::Error::from)
}

// A filesystem without a no-replace rename (some network or FUSE ones) gets the check.
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn no_replace_result(result: libc::c_int, from: &Path, to: &Path) -> io::Result<()> {
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP) => check_then_rename(from, to),
        _ => Err(error),
    }
}

#[cfg(all(unix, not(any(target_os = "linux", target_vendor = "apple"))))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    check_then_rename(from, to)
}

// Racy: an entry made between the check and the rename is replaced.
#[cfg(unix)]
fn check_then_rename(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(error) => Err(error),
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

// Windows cannot fsync a directory; write-through rename gives the same durability.
#[cfg(windows)]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING;
    move_file(from, to, MOVEFILE_REPLACE_EXISTING)
}

// Fails if `to` exists, so nothing is ever replaced.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    move_file(from, to, 0)
}

#[cfg(windows)]
fn move_file(
    from: &Path,
    to: &Path,
    flags: windows_sys::Win32::Storage::FileSystem::MOVE_FILE_FLAGS,
) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: Both buffers are NUL-terminated UTF-16 that outlive the call.
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags | MOVEFILE_WRITE_THROUGH) };
    if moved == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_into_new_directories_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a/b/note.md");
        write_atomic(&target, b"one").unwrap();
        write_atomic(&target, b"two").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"two");
    }

    #[test]
    fn leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        write_atomic(&target, b"text").unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec!["note.md"]);
    }

    #[test]
    fn removes_file_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        write_atomic(&target, b"text").unwrap();
        remove_durable(&target).unwrap();
        remove_durable(&target).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn rename_new_never_replaces_a_file_or_an_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to, folder) = (
            dir.path().join("a.md"),
            dir.path().join("b.md"),
            dir.path().join("empty"),
        );
        fs::write(&from, "A").unwrap();
        fs::write(&to, "B").unwrap();
        fs::create_dir(&folder).unwrap();
        for taken in [&to, &folder] {
            let error = rename_new(&from, taken).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        }
        assert_eq!(fs::read(&to).unwrap(), b"B");
        rename_new(&from, &dir.path().join("c.md")).unwrap();
        assert_eq!(fs::read(dir.path().join("c.md")).unwrap(), b"A");
        assert!(!from.exists());
    }

    #[test]
    fn staged_file_publishes_into_new_directory() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        let temp = stage(&staging, b"staged").unwrap();
        let target = dir.path().join("x/note.md");
        publish(&temp, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"staged");

        stage(&staging, b"leftover").unwrap();
        clear_dir(&staging).unwrap();
        assert!(fs::read_dir(&staging).unwrap().next().is_none());
    }
}
