//! Small values a built-in plugin caches, such as a model's verdicts, each
//! in a file named by the hex of the content hash its caller derives from
//! what the value answers. Deleting the directory loses nothing but time:
//! each value is computed again.

use std::io;
use std::path::{Path, PathBuf};

use crate::open::hex;

/// The value cached under `digest` in `directory`, or none when there is
/// none or it cannot be read.
pub fn cached(directory: &Path, digest: &[u8]) -> Option<Vec<u8>> {
    std::fs::read(file(directory, digest)).ok()
}

fn file(directory: &Path, digest: &[u8]) -> PathBuf {
    directory.join(format!("{}.json", hex(digest)))
}

/// Caches `answer` under `digest` in `directory`, which it creates. The file
/// is written through `crumbkit_durable::write_atomically`, readable only by
/// its owner, so another call, and after a crash the file, holds the old
/// value or the new one, never part of either.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the cache's files"
)]
pub fn cache(directory: &Path, digest: &[u8], answer: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let mode = crumbkit_durable::Mode::Private;
    crumbkit_durable::write_atomically(&file(directory, digest), answer, mode)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cached_is_read_back_and_a_missing_one_is_none() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("rules").join("judged");
        assert_eq!(cached(&directory, b"abc"), None);
        cache(&directory, b"abc", b"[]").unwrap();
        assert_eq!(cached(&directory, b"abc"), Some(b"[]".to_vec()));
        cache(&directory, b"abc", b"[1]").unwrap();
        assert_eq!(cached(&directory, b"abc"), Some(b"[1]".to_vec()));
    }

    /// The permission bits of the file at `path`.
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_cached_value_is_readable_only_by_its_owner() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("judged");
        cache(&directory, b"abc", b"[]").unwrap();
        assert_eq!(mode(&file(&directory, b"abc")), 0o600);
    }

    #[test]
    fn a_value_whose_directory_refuses_a_new_file_keeps_its_old_bytes_and_one_that_accepts_it_is_cached()
     {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("judged");
        cache(&directory, b"abc", b"old").unwrap();
        let bits = std::fs::Permissions::from_mode;
        std::fs::set_permissions(&directory, bits(0o500)).unwrap();
        assert!(cache(&directory, b"abc", b"new").is_err());
        assert_eq!(cached(&directory, b"abc"), Some(b"old".to_vec()));
        std::fs::set_permissions(&directory, bits(0o700)).unwrap();
        cache(&directory, b"abc", b"new").unwrap();
        assert_eq!(cached(&directory, b"abc"), Some(b"new".to_vec()));
    }
}
