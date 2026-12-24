//! Writes outside any working tree, such as a directory-backed attachment
//! store (docs/architecture/attachments.md).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crumbkit_durable::{Mode, write_atomically};

use super::replace;

/// Writes `bytes` to the file `name` in `directory`, which need not be in
/// any working tree, as [`crate::Repository::write_file`] writes: through a
/// temporary file beside it and a rename, so a kill leaves the old file or
/// the new one. Returns the file's path.
pub fn write_outside(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let target = directory.join(name);
    replace(&target, bytes)?;
    Ok(target)
}

/// Stores `bytes` as the file `name` in `directory`, creating the directory,
/// so that any number of writers of the same name at once, in threads or
/// processes, leave it holding whole bytes. Each writer fills its own
/// temporary file `.<name>.<pid>.<n>.tmp`, which it creates and never
/// shares, syncs it, renames it over the file and syncs the directory. A
/// kill leaves the file absent or whole. A failed step removes only the
/// writer's own temporary file, and the error names the step and then the
/// operating system's reason, such as "No space left on device". The new
/// file has the mode the umask leaves of 666. Returns the file's path.
pub fn store_outside(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let target = directory.join(name);
    write_atomically(&target, bytes, Mode::Umask).map_err(|error| {
        io::Error::new(error.source.kind(), format!("{error}: {}", error.source))
    })?;
    Ok(target)
}
