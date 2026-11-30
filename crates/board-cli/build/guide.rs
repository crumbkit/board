//! The guide leaves a plugin's own skill ships, which build.rs runs and
//! `tests/guide_leaves.rs` includes, so that the test runs the code the
//! build runs (docs/plugins/lifecycle/skills.md).

use std::path::{Path, PathBuf};

/// The leaves under `guide`, in sorted order: each regular `.md` file at
/// any depth whose name and folders below `guide` are not hidden, which is
/// what `cargo xtask lint` holds to the skills budget. A symlink is never
/// followed or shipped, and a missing or unreadable folder holds none.
pub(crate) fn leaves(guide: &Path) -> Vec<PathBuf> {
    let mut leaves = Vec::new();
    let mut pending = vec![guide.to_owned()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory).into_iter().flatten();
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            // `file_type` does not follow a symlink, so a link is neither.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if hidden {
                // A hidden file or folder, such as .DS_Store, is no leaf.
            } else if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|found| found == "md") {
                leaves.push(path);
            }
        }
    }
    leaves.sort();
    leaves
}
