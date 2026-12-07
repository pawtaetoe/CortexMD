// Whether a vault folder is on a network drive, which vaults don't support (docs/03 §5).

use std::path::Path;

// File system types served over a network: Linux mount table names, then Apple ones.
#[cfg(any(target_os = "linux", target_vendor = "apple", test))]
fn network_type(kind: &str) -> bool {
    matches!(
        kind,
        "nfs"
            | "nfs4"
            | "cifs"
            | "smb3"
            | "smbfs"
            | "ncpfs"
            | "afs"
            | "ceph"
            | "davfs"
            | "fuse.sshfs"
            | "fuse.rclone"
            | "fuse.s3fs"
            | "fuse.glusterfs"
            | "fuse.gvfsd-fuse"
            | "fuse.kio-fuse"
            | "afpfs"
            | "webdav"
    )
}

// The type of the mount holding `path` (canonical), from `(mount point, type)` pairs in mount
// order. The longest mount point wins; of equal ones, the later mount, which hides the earlier.
#[cfg(any(target_os = "linux", target_vendor = "apple", test))]
fn holding_mount<P: AsRef<Path>, K>(
    mounts: impl Iterator<Item = (P, K)>,
    path: &Path,
) -> Option<K> {
    mounts
        .filter(|(point, _)| path.starts_with(point))
        .max_by_key(|(point, _)| point.as_ref().as_os_str().len())
        .map(|(_, kind)| kind)
}

// The type of the mount holding `path` (canonical), from `/proc/self/mountinfo` text.
#[cfg(any(target_os = "linux", test))]
fn mount_type<'a>(mountinfo: &'a str, path: &Path) -> Option<&'a str> {
    let mounts = mountinfo.lines().filter_map(|line| {
        let (mount, source) = line.split_once(" - ")?;
        Some((
            unescape(mount.split(' ').nth(4)?),
            source.split(' ').next()?,
        ))
    });
    holding_mount(mounts, path)
}

// A mount point with the kernel's octal escapes (`\040` for a space) undone.
#[cfg(any(target_os = "linux", test))]
fn unescape(field: &str) -> String {
    let mut plain = String::with_capacity(field.len());
    let mut rest = field;
    while let Some(at) = rest.find('\\') {
        plain.push_str(&rest[..at]);
        let code = rest
            .get(at + 1..at + 4)
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match code {
            Some(byte) => {
                plain.push(char::from(byte));
                rest = &rest[at + 4..];
            }
            None => {
                plain.push('\\');
                rest = &rest[at + 1..];
            }
        }
    }
    plain.push_str(rest);
    plain
}

// What a Windows path's volume is: a share, a drive letter, or neither (a volume GUID).
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq)]
enum Volume {
    Share,
    Drive(char),
    Other,
}

#[cfg(any(windows, test))]
fn volume(path: &str) -> Volume {
    let path = match path.strip_prefix(r"\\?\") {
        Some(verbatim)
            if verbatim
                .get(..4)
                .is_some_and(|unc| unc.eq_ignore_ascii_case(r"UNC\")) =>
        {
            return Volume::Share;
        }
        Some(verbatim) => verbatim,
        None if path.starts_with(r"\\") => return Volume::Share,
        None => path,
    };
    let mut chars = path.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => Volume::Drive(letter),
        _ => Volume::Other,
    }
}

// `GetDriveTypeW`'s answer for a mapped network drive.
#[cfg(any(windows, test))]
const DRIVE_REMOTE: u32 = 4;

// Whether `volume` is remote; `drive_type` asks Windows about a drive letter.
#[cfg(any(windows, test))]
fn remote(volume: Volume, drive_type: impl FnOnce(char) -> u32) -> bool {
    match volume {
        Volume::Share => true,
        Volume::Drive(letter) => drive_type(letter) == DRIVE_REMOTE,
        Volume::Other => false,
    }
}

// Whether the folder at `root` (canonical) is on a network drive; false if that can't be told.
#[cfg(target_os = "linux")]
pub fn on_network_drive(root: &Path) -> bool {
    // The mount table, never the drive itself, so a stalled share can't hang this. Read
    // loosely: another mount's non-UTF-8 name mustn't hide the vault's own mount.
    std::fs::read("/proc/self/mountinfo")
        .ok()
        .is_some_and(|table| {
            mount_type(&String::from_utf8_lossy(&table), root).is_some_and(network_type)
        })
}

#[cfg(target_vendor = "apple")]
pub fn on_network_drive(root: &Path) -> bool {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    // The kernel's cached mount list (MNT_NOWAIT), never the drive, so a stalled share can't
    // hang this; getfsstat fills our own buffer, unlike getmntinfo's shared one.
    // SAFETY: A null buffer only asks for the mount count.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let Ok(count) = usize::try_from(count) else {
        return false;
    };
    // Room for mounts added since counting.
    let mut mounts = Vec::<libc::statfs>::with_capacity(count + 8);
    let Ok(size) = libc::c_int::try_from(mounts.capacity() * std::mem::size_of::<libc::statfs>())
    else {
        return false;
    };
    // SAFETY: The buffer holds `size` bytes.
    let filled = unsafe { libc::getfsstat(mounts.as_mut_ptr(), size, libc::MNT_NOWAIT) };
    let Ok(filled) = usize::try_from(filled) else {
        return false;
    };
    // SAFETY: getfsstat filled the first `filled` entries, at most the capacity.
    unsafe { mounts.set_len(filled.min(mounts.capacity())) };
    let mounts = mounts.iter().map(|mount| {
        // SAFETY: getfsstat NUL-terminates both names within their arrays.
        let (point, kind) = unsafe {
            (
                CStr::from_ptr(mount.f_mntonname.as_ptr()),
                CStr::from_ptr(mount.f_fstypename.as_ptr()),
            )
        };
        (Path::new(OsStr::from_bytes(point.to_bytes())), kind)
    });
    holding_mount(mounts, root).is_some_and(|kind| kind.to_str().is_ok_and(network_type))
}

#[cfg(windows)]
pub fn on_network_drive(root: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    remote(volume(&root.to_string_lossy()), |letter| {
        let drive: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
        // SAFETY: A NUL-terminated drive root that outlives the call.
        unsafe { GetDriveTypeW(drive.as_ptr()) }
    })
}

// Other systems keep vaults in the app's own folder (docs/03 §5).
#[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
pub fn on_network_drive(_root: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
40 22 0:38 / /mnt/nas rw,relatime shared:20 - nfs4 nas:/export rw,vers=4.2
41 22 0:39 / /mnt/My\\040Share rw,relatime shared:21 - cifs //nas/share rw
42 40 259:3 / /mnt/nas/usb rw,relatime shared:22 - vfat /dev/sdb1 rw
43 22 0:40 / /home/me/remote rw,nosuid shared:23 - fuse.sshfs me@host:/ rw
44 22 0:41 / /home/me/remote rw,relatime shared:24 - ext4 /dev/sdc1 rw
45 22 0:42 / /media/me/Windows rw,nosuid shared:25 - fuseblk /dev/sda3 rw
46 22 0:43 / /run/user/1000/kio-fuse-bsAuqX rw,nosuid shared:26 - fuse.kio-fuse kio-fuse rw
";

    fn network_at(path: &str) -> bool {
        mount_type(MOUNTINFO, Path::new(path)).is_some_and(network_type)
    }

    #[test]
    fn a_folder_is_on_the_mount_with_the_longest_point_holding_it() {
        assert_eq!(
            mount_type(MOUNTINFO, Path::new("/home/me/Notes")),
            Some("ext4")
        );
        assert_eq!(
            mount_type(MOUNTINFO, Path::new("/mnt/nas/Notes")),
            Some("nfs4")
        );
        // A local drive mounted inside a share is local.
        assert_eq!(
            mount_type(MOUNTINFO, Path::new("/mnt/nas/usb/Notes")),
            Some("vfat")
        );
        // Only whole folder names match: /mnt/nasty isn't on /mnt/nas.
        assert_eq!(mount_type(MOUNTINFO, Path::new("/mnt/nasty")), Some("ext4"));
        assert_eq!(mount_type("", Path::new("/home")), None);
    }

    #[test]
    fn network_mounts_are_told_from_local_ones() {
        assert!(!network_at("/home/me/Notes"));
        assert!(network_at("/mnt/nas/Notes"));
        assert!(network_at("/mnt/My Share/Notes"));
        // A KDE share picked through the portal.
        assert!(network_at(
            "/run/user/1000/kio-fuse-bsAuqX/smb/nas/share/Notes"
        ));
        assert!(!network_at("/mnt/nas/usb/Notes"));
        // NTFS through FUSE is a local disk.
        assert!(!network_at("/media/me/Windows/Notes"));
    }

    #[test]
    fn a_later_mount_hides_an_earlier_one_at_the_same_point() {
        assert_eq!(
            mount_type(MOUNTINFO, Path::new("/home/me/remote/a")),
            Some("ext4")
        );
        let sshfs_only = MOUNTINFO.replace("44 22 0:41 / /home/me/remote", "44 22 0:41 / /x");
        assert!(mount_type(&sshfs_only, Path::new("/home/me/remote/a")).is_some_and(network_type));
    }

    #[test]
    fn a_non_utf8_mount_point_leaves_the_others_readable() {
        let mut table = MOUNTINFO.as_bytes().to_vec();
        table.extend_from_slice(
            b"47 22 0:44 / /media/me/Caf\xe9 rw shared:27 - vfat /dev/sdd1 rw\n",
        );
        let table = String::from_utf8_lossy(&table);
        assert_eq!(
            mount_type(&table, Path::new("/mnt/nas/Notes")),
            Some("nfs4")
        );
        assert_eq!(
            mount_type(&table, Path::new("/media/me/Caf\u{FFFD}/Notes")),
            Some("vfat")
        );
    }

    #[test]
    fn mount_points_are_unescaped() {
        assert_eq!(unescape(r"/mnt/My\040Share"), "/mnt/My Share");
        assert_eq!(unescape(r"/a\134b\011c"), "/a\\b\tc");
        // A stray backslash is kept as it is.
        assert_eq!(unescape(r"/a\b"), r"/a\b");
        assert_eq!(unescape(r"/a\"), r"/a\");
    }

    #[test]
    fn apple_network_types_are_network() {
        for kind in ["smbfs", "nfs", "afpfs", "webdav"] {
            assert!(network_type(kind), "{kind}");
        }
        for kind in [
            "apfs", "hfs", "msdos", "exfat", "fuse", "fuseblk", "tmpfs", "btrfs",
        ] {
            assert!(!network_type(kind), "{kind}");
        }
    }

    #[test]
    fn windows_paths_name_their_volume() {
        assert_eq!(volume(r"\\?\UNC\nas\share\Notes"), Volume::Share);
        assert_eq!(volume(r"\\?\unc\nas\share"), Volume::Share);
        assert_eq!(volume(r"\\nas\share\Notes"), Volume::Share);
        assert_eq!(volume(r"\\?\C:\Users\me\Notes"), Volume::Drive('C'));
        assert_eq!(volume(r"Z:\Notes"), Volume::Drive('Z'));
        assert_eq!(volume(r"\\?\Volume{0b1c}\Notes"), Volume::Other);
        assert_eq!(volume(""), Volume::Other);
    }

    #[test]
    fn shares_and_mapped_drives_are_remote() {
        let never = |_: char| -> u32 { unreachable!("a share needs no drive type") };
        assert!(remote(Volume::Share, never));
        assert!(remote(Volume::Drive('Z'), |_| DRIVE_REMOTE));
        // DRIVE_FIXED, then DRIVE_REMOVABLE.
        assert!(!remote(Volume::Drive('C'), |_| 3));
        assert!(!remote(Volume::Drive('E'), |_| 2));
        assert!(!remote(Volume::Other, never));
    }

    #[test]
    fn a_temporary_folder_is_local() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        assert!(!on_network_drive(&root));
    }
}
