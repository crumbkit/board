//! After a sync moves HEAD, fetching each mounted clone that lacks the
//! commit a moved mount pointer pins, so a read through the mount finds it
//! at once (docs/architecture.md, Writes).

use std::collections::HashMap;

use board_model::{Mount, ObjectId, Pointer, Source, can_hold_pointer, pointer};
use board_tree::{Deadline, GitError, Repository, Synced, TreeRow};

use crate::board::Board;

impl Board {
    /// Fetches the upstream branch of each repository that a mount pointer
    /// `synced` moved names, when that repository opens here as a read
    /// would open it and lacks the pinned commit. The caller has released
    /// every board lock, so a slow remote holds up no other writer. Only the
    /// board's own pointers count, not those inside mounted boards. Best
    /// effort: a pointer that cannot be read, a repository without an
    /// upstream and a fetch that fails are each skipped.
    pub(crate) fn fetch_moved_pins(&self, synced: &Synced, deadline: Deadline) {
        let Some(old) = synced.old.filter(|old| *old != synced.new) else {
            return;
        };
        let root = self.repository();
        let Ok(moved) = moved(root, old, synced.new) else {
            return;
        };
        let repositories = self.repositories();
        for mount in moved {
            let Some(path) = repositories.named(root.path(), &mount) else {
                continue;
            };
            let Ok(clone) = repositories.open_at(&path) else {
                continue;
            };
            if let Err(GitError::NoCommit { .. }) = clone.commit(mount.commit) {
                // A failed fetch leaves the read to report the missing
                // commit, with its hint to sync the clone.
                let _ = clone.fetch_upstream(deadline);
            }
        }
    }
}

/// The mount each pointer file in `repository`'s commit `new` names when
/// the commit `old` held other bytes, or nothing, at its path. Only trees
/// that differ between the two are read.
fn moved(repository: &Repository, old: ObjectId, new: ObjectId) -> Result<Vec<Mount>, GitError> {
    let roots = (repository.root_of(old)?, repository.root_of(new)?);
    let mut pending = vec![(String::new(), Some(roots.0), roots.1)];
    let mut moved = Vec::new();
    while let Some((prefix, before, after)) = pending.pop() {
        let before: HashMap<Vec<u8>, (u32, ObjectId)> = match before {
            Some(tree) => rows(repository, tree)?,
            None => Vec::new(),
        }
        .into_iter()
        .map(|row| (row.name, (row.mode, row.object)))
        .collect();
        for row in rows(repository, after)? {
            let earlier = before.get(&row.name).copied();
            if earlier == Some((row.mode, row.object)) {
                continue;
            }
            let path = format!("{prefix}{}", String::from_utf8_lossy(&row.name));
            if row.mode == TreeRow::TREE_MODE {
                let tree = earlier.filter(|(mode, _)| *mode == TreeRow::TREE_MODE);
                pending.push((format!("{path}/"), tree.map(|(_, id)| id), row.object));
            } else if matches!(row.mode, 0o100_644 | 0o100_755) && can_hold_pointer(&path) {
                let read = repository
                    .reader()
                    .read(&Source::Commit(new), &path, row.object);
                let read = read.ok().flatten().map(|read| pointer(&read.bytes));
                if let Some(Ok(Some(Pointer::Mount(mount)))) = read {
                    moved.push(mount);
                }
            }
        }
    }
    Ok(moved)
}

/// The rows of the tree `id` alone.
fn rows(repository: &Repository, id: ObjectId) -> Result<Vec<TreeRow>, GitError> {
    let trees = repository.trees(id, &mut |other| other != id)?;
    Ok(trees.into_iter().next().map_or_default(|tree| tree.rows))
}
