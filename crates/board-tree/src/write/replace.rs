//! Replacing one file so that a kill leaves the old one or the new one, and
//! the executable bit it gets (docs/architecture/writes/sync/checkout.md).

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

use gix::object::tree::EntryKind;

/// The executable bit of a file to write, on disk and in git's index.
#[derive(Clone, Copy, Debug)]
pub(super) struct Executable {
    /// Whether the file is executable.
    pub(super) bit: bool,
    /// Whether a file or index entry that is already there takes `bit`.
    /// Otherwise it keeps its own, and only a new one takes `bit`.
    pub(super) replaces: bool,
}

impl Executable {
    /// A put's: a new file is not executable, and an existing one keeps its
    /// bit.
    pub(super) const KEPT: Self = Self {
        bit: false,
        replaces: false,
    };

    /// The kind of tree entry a commit holds a file with this bit as.
    pub(super) fn kind(self) -> EntryKind {
        if self.bit {
            EntryKind::BlobExecutable
        } else {
            EntryKind::Blob
        }
    }
}

/// Writes `bytes` to the file `target` so that a kill leaves the old file or
/// the new one: to the temporary file `.<name>.board-tmp` beside it, fsynced,
/// then renamed into place. A failed step removes the temporary file. The
/// directory must exist, and the caller fsyncs it when it needs the rename
/// to survive a power loss.
pub(super) fn replace(target: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_as(target, bytes, Executable::KEPT)
}

/// [`replace`], with the executable bit `executable` gives the file.
pub(super) fn replace_as(target: &Path, bytes: &[u8], executable: Executable) -> io::Result<()> {
    let name = target
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let temporary = target.with_file_name(format!(".{name}.board-tmp"));
    let written = write_temporary(&temporary, target, bytes, executable)
        .and_then(|()| fs::rename(&temporary, target));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Writes and fsyncs the temporary file, with the target's permissions when
/// the target exists, changed by `executable` when that replaces its bit. A
/// new file has the permissions the umask leaves of git's 666, or of 777
/// when it is executable. A symlink at `temporary`, which a commit can plant,
/// is removed first so the write never follows it, and so is a file that a
/// killed write left, whose permissions would stay. Soft limit: a symlink
/// made between that check and the open is still followed, and so is a
/// hard link a local process makes there; opening with `O_NOFOLLOW`, at
/// the cost of a direct `libc` dependency, would close the first.
/// Anything else there is reused, which the kill test's FIFO relies on.
pub(super) fn write_temporary(
    temporary: &Path,
    target: &Path,
    bytes: &[u8],
    executable: Executable,
) -> io::Result<()> {
    let left = fs::symlink_metadata(temporary);
    if left.is_ok_and(|metadata| metadata.is_symlink() || metadata.is_file()) {
        fs::remove_file(temporary)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(if executable.bit { 0o777 } else { 0o666 })
        .open(temporary)?;
    file.write_all(bytes)?;
    if let Ok(metadata) = fs::metadata(target) {
        let mut permissions = metadata.permissions();
        let mode = permissions.mode();
        // Git reads the owner's bit alone, so a file whose owner's bit is
        // right keeps the others.
        if executable.replaces && (mode & 0o100 != 0) != executable.bit {
            permissions.set_mode(if executable.bit {
                mode | (mode & 0o444) >> 2
            } else {
                mode & !0o111
            });
        }
        file.set_permissions(permissions)?;
    }
    // Only a regular file can be flushed: Linux refuses `fsync` on a FIFO
    // with `EINVAL`, which the tests that hold a write at its temporary file
    // put there.
    if file.metadata()?.is_file() {
        file.sync_all()?;
    }
    Ok(())
}
