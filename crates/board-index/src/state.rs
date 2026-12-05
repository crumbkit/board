//! Files a built-in plugin keeps on this machine outside every board, such
//! as autosync's status, log, run lock and launchd agent. board-index owns
//! them as it owns the cache's files (STANDARDS.md 7).

use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Instant;

use crumbkit_durable::Mode;

/// Writes `bytes` at `file`, readable only by its owner, in a directory only
/// its owner can enter, renamed into place so a reader never sees it half
/// written.
pub fn write_state(file: &Path, bytes: &[u8]) -> io::Result<()> {
    write_private(file, bytes)
}

/// Writes `bytes` at `file` with `mode` through
/// `crumbkit_durable::write_atomically`, which syncs the new file, renames
/// it into place and syncs the directory, so a crash or a power loss leaves
/// the old bytes or the new ones. It makes the directory when it is missing
/// and leaves its mode as it is, as a file in a shared directory such as
/// `~/Library/LaunchAgents` needs.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
pub fn replace_file(file: &Path, bytes: &[u8], mode: Mode) -> io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    write_durably(file, bytes, mode)
}

/// Replaces `file` with `bytes` through `crumbkit_durable::write_atomically`.
/// The error has the operating system's kind, and its text gives the
/// operating system's reason first, such as "Permission denied", as a
/// warning shows it, then the step that failed and the file.
pub(crate) fn write_durably(file: &Path, bytes: &[u8], mode: Mode) -> io::Result<()> {
    crumbkit_durable::write_atomically(file, bytes, mode)
        .map_err(|error| io::Error::new(error.source.kind(), format!("{}: {error}", error.source)))
}

/// Appends `line` and a newline to `file`, created readable only by its
/// owner in a directory only its owner can enter. When the file already
/// holds more than `rotate_above` bytes, it is first renamed to
/// `<file>.1`, replacing an older one.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
pub fn append_state(file: &Path, line: &str, rotate_above: u64) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt as _;
    private_directory(file.parent().unwrap_or(Path::new(".")))?;
    if std::fs::metadata(file).is_ok_and(|held| held.len() > rotate_above) {
        let mut rotated = file.as_os_str().to_owned();
        rotated.push(".1");
        std::fs::rename(file, rotated)?;
    }
    let mut opened = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(file)?;
    opened.write_all(format!("{line}\n").as_bytes())
}

/// Removes `file`; one already gone is not an error.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
pub fn remove_state(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// A new empty directory in the system's temporary directory, removed when
/// the value drops, for a process a built-in plugin runs. Soft limit: a
/// Board that dies on a signal leaves it behind, since it ends before the
/// value drops; the system's temporary directory is cleaned in time.
pub fn empty_directory() -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new().prefix("board-process-").tempdir()
}

/// Makes `directory` and leaves it enterable only by its owner.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
fn private_directory(directory: &Path) -> io::Result<&Path> {
    std::fs::create_dir_all(directory)?;
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))?;
    Ok(directory)
}

/// Writes `bytes` at `file`, readable only by its owner, in a directory only
/// its owner can enter, through `crumbkit_durable::write_atomically`, so a
/// reader, and after a crash or a power loss the file, holds the old bytes
/// or the new ones.
fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    private_directory(file.parent().unwrap_or(Path::new(".")))?;
    write_durably(file, bytes, Mode::Private)
}

/// A new directory whose name starts with `prefix` in `parent`, made only
/// its owner can enter, removed with what it holds when the value drops.
pub fn scratch_directory(parent: &Path, prefix: &str) -> io::Result<tempfile::TempDir> {
    private_directory(parent)?;
    tempfile::Builder::new()
        .prefix(prefix)
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)
}

/// Removes every directory in `parent` whose name starts with `prefix`,
/// such as one a killed run left. A missing `parent` holds none.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
pub fn remove_scratch(parent: &Path, prefix: &str) -> io::Result<()> {
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let named = entry.file_name().to_string_lossy().starts_with(prefix);
        if named && entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// Removes each directory in `parent` whose name starts with `prefix` and
/// that was last changed more than `age` ago, such as one a killed run
/// left, and keeps a newer one, which another run may still be using. A
/// missing `parent` holds none.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the files a plugin keeps outside every board"
)]
pub fn remove_scratch_older(
    parent: &Path,
    prefix: &str,
    age: std::time::Duration,
) -> io::Result<()> {
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let named = entry.file_name().to_string_lossy().starts_with(prefix);
        let metadata = entry.metadata()?;
        let old = (metadata.modified()?.elapsed()).is_ok_and(|elapsed| elapsed > age);
        if named && metadata.is_dir() && old {
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// An exclusive lock on `file`, created readable only by its owner in a
/// directory only its owner can enter, or `None` at once when another
/// process, or another holder in this one, has it. The kernel releases it
/// when the process ends, however it ends.
pub fn lock_state(file: &Path) -> io::Result<Option<crumbkit_durable::PathLock>> {
    use crumbkit_durable::{LockError, PathLock};
    private_directory(file.parent().unwrap_or(Path::new(".")))?;
    match PathLock::acquire(file, Instant::now()) {
        Ok(lock) => Ok(Some(lock)),
        Err(LockError::Io { source, .. }) => Err(source),
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests;
