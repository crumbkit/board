//! Taking `.` and `..` out of a path as text.

use std::path::{Component, Path, PathBuf};

/// `path` with each `.` left out and each `..` taking out the name before
/// it, without reading the file system, so a link is not followed. A `..`
/// at the root of an absolute path is left out, and one above the start of
/// a relative path is kept.
pub fn lexical(path: &Path) -> PathBuf {
    let mut kept = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if kept.file_name().is_some() => {
                kept.pop();
            }
            Component::ParentDir if kept.has_root() => {}
            component => kept.push(component),
        }
    }
    kept
}

#[cfg(test)]
mod tests;
