use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

// Waits between tries while another app holds a file: about 1 s in all.
const IN_USE_PAUSES: [Duration; 6] = [
    Duration::from_millis(10),
    Duration::from_millis(30),
    Duration::from_millis(60),
    Duration::from_millis(120),
    Duration::from_millis(250),
    Duration::from_millis(500),
];

// Tries before the commit point: short, as a refused commit changed nothing and the
// editor tries again on its own, and each wait holds up the vault thread.
const CHECK_PAUSES: usize = 3;

// Windows error codes for a file another process holds open:
// - 32 ERROR_SHARING_VIOLATION and 33 ERROR_LOCK_VIOLATION.
// - 5 ERROR_ACCESS_DENIED, which a rename or delete can also get for a file open elsewhere.
const SHARING_CODES: [i32; 2] = [32, 33];
const ACCESS_DENIED: i32 = 5;

// Another app still held the file at this path after the retries.
#[derive(Debug, thiserror::Error)]
#[error("{} is open in another app", .0.display())]
pub struct InUse(pub PathBuf);

// The file at this path has the read-only attribute, so no replace or delete can pass.
// Only Windows refuses for it.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, thiserror::Error)]
#[error("{} is read-only", .0.display())]
pub struct ReadOnlyFile(pub PathBuf);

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
    when_free(target, || replace(temp, target))?;
    sync_dir(parent)
}

// Renames a file or folder, never over an entry already at `to`, and makes it durable.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    when_free(from, || move_new(from, to))?;
    sync_dir(parent_of(to)?)
}

// Idempotent, so journal replay can repeat it.
pub fn remove_durable(target: &Path) -> io::Result<()> {
    match when_free(target, || fs::remove_file(target)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    }
    sync_dir(parent_of(target)?)
}

// Waits briefly until no other app holds `target` open against replacing or removing it,
// so a commit fails before its commit point rather than leaving a step half-applied.
// A read-only or protected file fails here too, as the access error it is.
pub fn check_free(target: &Path) -> io::Result<()> {
    retry_in_use(
        target,
        &IN_USE_PAUSES[..CHECK_PAUSES],
        |error| cfg!(windows) && is_sharing(error),
        || probe_free(target),
    )
}

// Refuses a folder whose permissions forbid adding or removing entries. Only on Unix:
// Windows ignores a folder's read-only flag.
pub fn check_folder_writable(folder: &Path) -> io::Result<()> {
    if cfg!(unix) && fs::metadata(folder)?.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

// Runs `op`, retrying while another app holds `path`; `InUse` once the pauses run out.
fn when_free<T>(path: &Path, op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry_in_use(path, &IN_USE_PAUSES, |error| is_in_use(path, error), op)
}

fn retry_in_use<T>(
    path: &Path,
    pauses: &[Duration],
    in_use: impl Fn(&io::Error) -> bool,
    mut op: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut pauses = pauses.iter();
    loop {
        match op() {
            Err(error) if in_use(&error) => match pauses.next() {
                Some(pause) => thread::sleep(*pause),
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::ResourceBusy,
                        InUse(path.to_owned()),
                    ));
                }
            },
            result => return result,
        }
    }
}

// Only Windows refuses to replace or remove a file another process has open.
fn is_in_use(path: &Path, error: &io::Error) -> bool {
    cfg!(windows)
        && error
            .raw_os_error()
            .is_some_and(|code| means_in_use(code, || is_read_only_file(path)))
}

// Access denied means in use unless the file is read-only, which no wait fixes.
fn means_in_use(code: i32, read_only: impl FnOnce() -> bool) -> bool {
    SHARING_CODES.contains(&code) || (code == ACCESS_DENIED && !read_only())
}

fn is_sharing(error: &io::Error) -> bool {
    error
        .raw_os_error()
        .is_some_and(|code| SHARING_CODES.contains(&code))
}

// Folders are left out: Windows ignores their read-only flag.
fn is_read_only_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().readonly())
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
    fs::File::open(dir)?.sync_all()
}

// An open file never stops a rename or unlink here.
#[cfg(unix)]
fn probe_free(_target: &Path) -> io::Result<()> {
    Ok(())
}

// Asks for delete access while sharing everything: refused only if another process
// opened the file without sharing delete, which would also refuse the rename. A read-only
// file allows that open but not a replace or delete, so it is refused here first.
#[cfg(windows)]
fn probe_free(target: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    if is_read_only_file(target) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            ReadOnlyFile(target.to_owned()),
        ));
    }
    let opened = OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(target);
    match opened {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        opened => opened.map(drop),
    }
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
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

    let (from, to) = (wide_verbatim(from)?, wide_verbatim(to)?);
    // SAFETY: Both buffers are NUL-terminated UTF-16 that outlive the call.
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags | MOVEFILE_WRITE_THROUGH) };
    if moved == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// `path` as NUL-terminated UTF-16 in `\\?\` form, so MoveFileExW takes it past MAX_PATH as
// std's own calls do. A verbatim path (a canonicalized vault root) stays as it is.
#[cfg(windows)]
fn wide_verbatim(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};

    let path = std::path::absolute(path)?;
    let (head, skip) = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) => (r"\\?\", 0),
            // `\\server\share` keeps one of its two leading backslashes.
            Prefix::UNC(..) => (r"\\?\UNC", 1),
            _ => ("", 0),
        },
        _ => ("", 0),
    };
    Ok(head
        .encode_utf16()
        .chain(path.as_os_str().encode_wide().skip(skip))
        .chain(std::iter::once(0))
        .collect())
}

#[cfg(windows)]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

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
    fn only_sharing_lock_and_access_errors_mean_in_use() {
        let cases = [
            (32, true),
            (33, true),
            (5, true),
            (2, false),
            (4, false),
            (6, false),
            (31, false),
            (34, false),
        ];
        for (code, expected) in cases {
            assert_eq!(means_in_use(code, || false), expected, "code {code}");
        }
    }

    #[test]
    fn access_denied_on_a_read_only_file_is_not_in_use() {
        assert!(!means_in_use(5, || true));
        assert!(means_in_use(32, || true));
    }

    #[test]
    fn only_a_read_only_file_counts_as_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        assert!(!is_read_only_file(&target));
        fs::write(&target, "text").unwrap();
        assert!(!is_read_only_file(&target));
        let mut permissions = fs::metadata(&target).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&target, permissions.clone()).unwrap();
        assert!(is_read_only_file(&target));
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&target, permissions).unwrap();
    }

    #[test]
    fn in_use_errors_retry_only_on_windows() {
        let path = Path::new("a.md");
        let sharing = io::Error::from_raw_os_error(32);
        assert_eq!(is_in_use(path, &sharing), cfg!(windows));
        assert!(!is_in_use(
            path,
            &io::Error::from(io::ErrorKind::ResourceBusy)
        ));
    }

    // `op` fails as in use `failures` times, then succeeds.
    fn flaky(failures: usize) -> (impl FnMut() -> io::Result<&'static str>, Rc<Cell<usize>>) {
        let calls = Rc::new(Cell::new(0));
        let counted = Rc::clone(&calls);
        let op = move || {
            counted.set(counted.get() + 1);
            match counted.get() <= failures {
                true => Err(io::Error::from_raw_os_error(32)),
                false => Ok("done"),
            }
        };
        (op, calls)
    }

    const PAUSES: [Duration; 3] = [Duration::ZERO; 3];
    const IN_USE: fn(&io::Error) -> bool = |error| error.raw_os_error() == Some(32);

    #[test]
    fn retries_until_the_file_is_free() {
        for failures in [0, 1, 3] {
            let (op, calls) = flaky(failures);
            let result = retry_in_use(Path::new("a.md"), &PAUSES, IN_USE, op);
            assert_eq!(result.unwrap(), "done");
            assert_eq!(calls.get(), failures + 1);
        }
    }

    #[test]
    fn gives_up_as_in_use_after_the_last_pause() {
        let (op, calls) = flaky(4);
        let error = retry_in_use(Path::new("dir/a.md"), &PAUSES, IN_USE, op).unwrap_err();
        assert_eq!(calls.get(), 4);
        assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
        let in_use = error.get_ref().unwrap().downcast_ref::<InUse>().unwrap();
        assert_eq!(in_use.0, Path::new("dir/a.md"));
    }

    #[test]
    fn other_errors_are_not_retried() {
        let mut calls = 0;
        let error = retry_in_use(Path::new("a.md"), &PAUSES, IN_USE, || {
            calls += 1;
            Err::<(), _>(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_missing_or_closed_file_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        check_free(&target).unwrap();
        fs::write(&target, "text").unwrap();
        check_free(&target).unwrap();
    }

    // Windows refuses to replace a file opened without delete sharing, as Word does.
    #[cfg(windows)]
    #[test]
    fn a_file_held_open_by_another_app_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        fs::write(&target, "old").unwrap();
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        let error = check_free(&target).unwrap_err();
        assert!(error.get_ref().unwrap().is::<InUse>());
        let temp = stage(dir.path(), b"new").unwrap();
        assert!(publish(&temp, &target).is_err());
        drop(held);
        check_free(&target).unwrap();
        publish(&temp, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }

    // A read-only file is refused at once as what it is, not as in use.
    #[cfg(windows)]
    #[test]
    fn a_read_only_file_is_not_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("note.md");
        fs::write(&target, "old").unwrap();
        let mut permissions = fs::metadata(&target).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&target, permissions).unwrap();
        let error = check_free(&target).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        let read_only = error.get_ref().unwrap().downcast_ref::<ReadOnlyFile>();
        assert_eq!(read_only.unwrap().0, target);
        let temp = stage(dir.path(), b"new").unwrap();
        let error = publish(&temp, &target).unwrap_err();
        assert!(!error.get_ref().is_some_and(|inner| inner.is::<InUse>()));
    }

    #[cfg(windows)]
    #[test]
    fn paths_for_moves_are_verbatim() {
        let wide = |path: &str| String::from_utf16(&wide_verbatim(Path::new(path)).unwrap());
        for (path, expected) in [
            (r"C:\a\b.md", "\\\\?\\C:\\a\\b.md\0"),
            (r"C:\a/b.md", "\\\\?\\C:\\a\\b.md\0"),
            (r"\\nas\share\b.md", "\\\\?\\UNC\\nas\\share\\b.md\0"),
            (r"\\?\C:\a\b.md", "\\\\?\\C:\\a\\b.md\0"),
        ] {
            assert_eq!(wide(path).unwrap(), expected, "for {path}");
        }
    }

    // Past MAX_PATH, as a vault's deep pages can be.
    #[cfg(windows)]
    #[test]
    fn renames_past_260_characters() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("a".repeat(120)).join("b".repeat(120));
        fs::create_dir_all(&deep).unwrap();
        let (from, to) = (deep.join("old.md"), deep.join("new.md"));
        fs::write(&from, "text").unwrap();
        assert!(to.as_os_str().len() > 260);
        rename_new(&from, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"text");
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
