//! Reads that go through one open descriptor, so that a rename or a link
//! made after the open changes nothing read: a small file in a folder,
//! opened without following a link at the folder or at the file; a small
//! file reached by a walk down from a folder above it that refuses a link
//! or a mount point on the way; and a folder's device, inode and file
//! system, opened without following a link at any component of its path.
//! board-ops's signed rounds module reads the owner's file and the board's
//! root through these.

use std::fs::File;
use std::io::{self, Read as _};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{FileType, Mode, OFlags};
use rustix::io::Errno;

/// Why a file could not be read.
#[derive(Debug)]
pub enum Unread {
    /// The folder or the file does not exist.
    Missing,
    /// The folder or the file is a symbolic link, or the folder is not a
    /// folder.
    Linked,
    /// The file is not a regular file.
    NotFile,
    /// The file holds more bytes than the limit: how many it holds.
    TooLarge(u64),
    /// This folder or file, below the folder a walk starts from, is on
    /// another device or, on Linux, another mount than the folder above
    /// it: a mount point, such as a disk image attached over it or a bind
    /// mount, which can hide what is below it.
    Mounted(PathBuf),
    /// Any other failure to open or read.
    Io(io::Error),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => formatter.write_str("it does not exist"),
            Self::Linked => {
                formatter.write_str("it or its folder is a symbolic link or not a folder")
            }
            Self::NotFile => formatter.write_str("it is not a regular file"),
            Self::TooLarge(bytes) => write!(formatter, "it holds {bytes} bytes"),
            Self::Mounted(point) => write!(
                formatter,
                "{} is on another device or mount than the folder above it, so something is mounted there",
                point.display()
            ),
            Self::Io(error) => write!(formatter, "it cannot be read: {error}"),
        }
    }
}

/// A file opened in its folder, which [`Opened::read`] reads through the
/// descriptor the open gave.
#[derive(Debug)]
pub struct Opened(OwnedFd);

impl Opened {
    /// Opens the folder `folder` and then the file `name` in it, each
    /// without following a symbolic link at that last step. A link higher
    /// up the folder's path is followed, as the owner's own files are.
    pub fn open(folder: &Path, name: &str) -> Result<Self, Unread> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let directory = rustix::fs::open(folder, flags | OFlags::DIRECTORY, Mode::empty())
            .map_err(|errno| unread(errno, true))?;
        // NONBLOCK, so that a FIFO put at the name cannot hold the open.
        let file = rustix::fs::openat(&directory, name, flags | OFlags::NONBLOCK, Mode::empty())
            .map_err(|errno| unread(errno, false))?;
        Ok(Self(file))
    }

    /// The file's bytes, read through the descriptor: refused when it is
    /// not a regular file or holds more than `most` bytes.
    pub fn read(self, most: u64) -> Result<Vec<u8>, Unread> {
        let stat = rustix::fs::fstat(&self.0).map_err(|errno| Unread::Io(errno.into()))?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(Unread::NotFile);
        }
        let size = u64::try_from(stat.st_size).unwrap_or(u64::MAX);
        if size > most {
            return Err(Unread::TooLarge(size));
        }
        // The file can grow after the size was read, so the read stops one
        // byte past the limit and a longer file is refused all the same.
        let mut bytes = Vec::new();
        (File::from(self.0).take(most.saturating_add(1)))
            .read_to_end(&mut bytes)
            .map_err(Unread::Io)?;
        let read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if read > most {
            return Err(Unread::TooLarge(read));
        }
        Ok(bytes)
    }
}

/// [`Opened::open`] then [`Opened::read`].
pub fn read_in(folder: &Path, name: &str, most: u64) -> Result<Vec<u8>, Unread> {
    Opened::open(folder, name)?.read(most)
}

/// The file at `path`, read as [`Opened::read`] reads it, after a walk
/// from the folder `levels` folders above the file's own folder down to
/// the file: each folder below that one, and then the file, is opened
/// without following a symbolic link through the descriptor of the folder
/// above it, and each must be in the same [`Place`] as the folder above it:
/// on the same device and, on Linux, reached through the same mount. One
/// that is not is [`Unread::Mounted`], so neither a disk image attached
/// over a folder on the way nor a Linux bind mount can hide the file. A
/// missing folder or file is [`Unread::Missing`] only when every one above
/// it is in its parent's place. The walk's first folder is opened as its path leads, links and
/// all.
pub fn read_below(path: &Path, levels: usize, most: u64) -> Result<Vec<u8>, Unread> {
    read_below_as(path, levels, most, &|_, place| place)
}

/// Where a folder or file lies: its file system's device, and on Linux
/// the id of the mount it is reached through, which a bind mount of a
/// folder on the same file system changes while the device stays. Other
/// systems report mount 0, since a mount there gives a new device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub device: u64,
    pub mount: u64,
}

/// [`read_below`], taking each folder's and the file's place as `place`
/// reports it from its path and its [`Place`]; tests stub a mount with it.
pub fn read_below_as(
    path: &Path,
    levels: usize,
    most: u64,
    place: &dyn Fn(&Path, Place) -> Place,
) -> Result<Vec<u8>, Unread> {
    let too_short = || {
        Unread::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the path has fewer than {levels} folders above its file's folder"),
        ))
    };
    let top = path.ancestors().nth(levels + 1).ok_or_else(too_short)?;
    let below = path.strip_prefix(top).map_err(|_| too_short())?;
    let mut names = Vec::new();
    for component in below.components() {
        let Component::Normal(name) = component else {
            return Err(too_short());
        };
        names.push(name);
    }
    let Some((file, folders)) = names.split_last() else {
        return Err(too_short());
    };
    let stat_of =
        |at: &OwnedFd, path: &Path| -> Result<Place, Unread> { Ok(place(path, place_of(at)?)) };
    let mut at =
        rustix::fs::open(top, FOLDER, Mode::empty()).map_err(|errno| unread(errno, true))?;
    let mut walked = top.to_path_buf();
    let mut above = stat_of(&at, &walked)?;
    for name in folders {
        walked.push(name);
        at = rustix::fs::openat(&at, *name, FOLDER | OFlags::NOFOLLOW, Mode::empty())
            .map_err(|errno| unread(errno, true))?;
        let here = stat_of(&at, &walked)?;
        if here != above {
            return Err(Unread::Mounted(walked));
        }
        above = here;
    }
    walked.push(file);
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let opened = rustix::fs::openat(&at, *file, flags, Mode::empty())
        .map_err(|errno| unread(errno, false))?;
    if stat_of(&opened, &walked)? != above {
        return Err(Unread::Mounted(walked));
    }
    Opened(opened).read(most)
}

/// The place of the folder or file `at` is open on. On Linux the mount id
/// comes from `statx` with `STATX_MNT_ID` (Linux 5.8); a kernel that does
/// not report it is an [`Unread::Io`], so the file reads as unreadable.
#[cfg(target_os = "linux")]
fn place_of(at: &OwnedFd) -> Result<Place, Unread> {
    use rustix::fs::{AtFlags, StatxFlags};
    let io = |errno: Errno| Unread::Io(errno.into());
    let flags = AtFlags::EMPTY_PATH | AtFlags::SYMLINK_NOFOLLOW;
    let mask = StatxFlags::MNT_ID;
    let stat = rustix::fs::statx(at, "", flags, mask).map_err(io)?;
    if stat.stx_mask & StatxFlags::MNT_ID.bits() == 0 {
        return Err(Unread::Io(io::Error::other(
            "the kernel reports no mount id, so a bind mount on the way cannot be seen",
        )));
    }
    let raw = rustix::fs::fstat(at).map_err(io)?.st_dev;
    Ok(Place {
        device: device(raw),
        mount: stat.stx_mnt_id,
    })
}

/// The place of the folder or file `at` is open on: its device, and mount
/// 0, since a mount on these systems gives a new device.
#[cfg(not(target_os = "linux"))]
fn place_of(at: &OwnedFd) -> Result<Place, Unread> {
    let stat = rustix::fs::fstat(at).map_err(|errno| Unread::Io(errno.into()))?;
    Ok(Place {
        device: device(stat.st_dev),
        mount: 0,
    })
}

/// This process's uid map, `/proc/self/uid_map`, read through one
/// descriptor that must be on procfs, so a plain file mounted in its place
/// is refused. The first user namespace's map is `0 0 4294967295`.
#[cfg(target_os = "linux")]
pub fn uid_map() -> Result<String, Unread> {
    /// procfs's magic number, `PROC_SUPER_MAGIC`.
    const PROC: u64 = 0x9fa0;
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let opened = rustix::fs::open("/proc/self/uid_map", flags, Mode::empty())
        .map_err(|errno| unread(errno, false))?;
    let system = rustix::fs::fstatfs(&opened).map_err(|errno| Unread::Io(errno.into()))?;
    let magic = u64::try_from(i128::from(system.f_type) & 0xffff_ffff).unwrap_or(0);
    if magic != PROC {
        return Err(Unread::Io(io::Error::other(
            "/proc/self/uid_map is not on procfs",
        )));
    }
    let bytes = Opened(opened).read(4096)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A folder's device and inode, and the name of the file system it is on,
/// all read from one descriptor of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub device: u64,
    pub inode: u64,
    /// Such as `apfs` or `ext4`; a Linux file system with no name here is
    /// its magic number in hexadecimal.
    pub file_system: String,
}

/// The identity of the folder at `folder`, an absolute path, opened
/// without following a symbolic link at any of its components: a link
/// there or above it is refused, so a link put in a folder's place, or in
/// the place of a folder above it, is never taken for the folder it names.
pub fn identity(folder: &Path) -> io::Result<Identity> {
    let directory = unlinked(folder)?;
    let stat = rustix::fs::fstat(&directory)?;
    let system = rustix::fs::fstatfs(&directory)?;
    Ok(Identity {
        device: device(stat.st_dev),
        inode: stat.st_ino,
        file_system: file_system(&system),
    })
}

/// The flags that open a folder to read its identity.
const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::DIRECTORY);

/// The folder at `folder`, opened with `O_NOFOLLOW_ANY`, which refuses a
/// link at any component of the path.
#[cfg(target_vendor = "apple")]
fn unlinked(folder: &Path) -> io::Result<OwnedFd> {
    Ok(rustix::fs::open(
        folder,
        FOLDER | OFlags::NOFOLLOW_ANY,
        Mode::empty(),
    )?)
}

/// The folder at `folder`, opened by [`walked`]: other platforms have no
/// `O_NOFOLLOW_ANY`, and Linux's `openat2` is not offered by every rustix
/// backend.
#[cfg(not(target_vendor = "apple"))]
fn unlinked(folder: &Path) -> io::Result<OwnedFd> {
    walked(folder)
}

/// The folder at the absolute path `folder`, opened one component at a
/// time from `/`, each with `O_NOFOLLOW` through the descriptor of the
/// folder above it, so a link at any component is refused. A path that is
/// relative or names `.` or `..` is refused too.
#[cfg(any(not(target_vendor = "apple"), test))]
fn walked(folder: &Path) -> io::Result<OwnedFd> {
    let mut components = folder.components();
    if components.next() != Some(Component::RootDir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path is not absolute",
        ));
    }
    let mut at = rustix::fs::open("/", FOLDER, Mode::empty())?;
    for component in components {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path names `.` or `..`",
            ));
        };
        at = rustix::fs::openat(&at, name, FOLDER | OFlags::NOFOLLOW, Mode::empty())?;
    }
    Ok(at)
}

/// What a failed open's `errno` means; `folder` when it opened the folder.
fn unread(errno: Errno, folder: bool) -> Unread {
    match errno {
        Errno::NOENT => Unread::Missing,
        // O_NOFOLLOW refuses a link with ELOOP; O_DIRECTORY refuses a link
        // or a file with ENOTDIR.
        Errno::LOOP => Unread::Linked,
        Errno::NOTDIR if folder => Unread::Linked,
        other => Unread::Io(other.into()),
    }
}

/// `st_dev` as an unsigned number: macOS keeps it in an `i32`, Linux in a
/// `u64`; a negative one, which no device has, reads as 0.
fn device(raw: rustix::fs::Dev) -> u64 {
    u64::try_from(i128::from(raw)).unwrap_or(0)
}

/// The name of the file system `system` describes.
#[cfg(target_vendor = "apple")]
fn file_system(system: &rustix::fs::StatFs) -> String {
    let name: Vec<u8> = (system.f_fstypename.iter())
        .take_while(|byte| **byte != 0)
        .map(|byte| byte.to_ne_bytes()[0])
        .collect();
    String::from_utf8_lossy(&name).into_owned()
}

/// The name of the file system `system` describes, by its magic number:
/// the local ones a board is usually on, and else the number in hex.
#[cfg(not(target_vendor = "apple"))]
fn file_system(system: &rustix::fs::StatFs) -> String {
    // The magic number is a bit pattern, whatever the width and sign of
    // the field that holds it on this architecture.
    let magic = u64::try_from(i128::from(system.f_type) & 0xffff_ffff).unwrap_or(0);
    match magic {
        0xef53 => "ext4".to_owned(),
        0x5846_5342 => "xfs".to_owned(),
        0x9123_683e => "btrfs".to_owned(),
        0x0102_1994 => "tmpfs".to_owned(),
        0x2fc1_2fc1 => "zfs".to_owned(),
        other => format!("{other:#x}"),
    }
}

#[cfg(test)]
mod tests;
