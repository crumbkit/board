//! Walking the commits a `board sync` push would send (`fetched..new`, or
//! every commit reachable from `new` when the remote has no branch yet),
//! collecting each commit's raw message and added or modified blobs so the
//! pre-push credential scan reads them directly through `gix`.

use std::collections::HashMap;

use board_model::{MAX_RECORD_BYTES, ObjectId};
use gix::bstr::BString;
use gix::object::tree::EntryKind;

use super::{Pushing, SyncError};
use crate::git::{Repository, model_id};

/// One outgoing commit that a push would send.
#[derive(Debug)]
pub struct OutgoingCommit {
    pub commit: ObjectId,
    /// The commit object's raw message bytes, untouched by `i18n.logOutputEncoding`.
    pub message: Vec<u8>,
    /// Every file, symlink, or gitlink added or modified by this commit
    /// (differing from every parent's entry at the same path).
    pub files: Vec<OutgoingFile>,
}

/// One added or modified file, symlink, or gitlink in an outgoing commit.
#[derive(Debug)]
pub struct OutgoingFile {
    /// The `/`-separated path in the repository tree.
    pub path: String,
    pub blob: OutgoingBlob,
}

/// The bytes of an outgoing file, and the bytes held at the same path in
/// each parent commit, or a note that the blob exceeds [`MAX_RECORD_BYTES`].
#[derive(Debug)]
pub enum OutgoingBlob {
    Read {
        bytes: Vec<u8>,
        /// Distinct parent blobs at the same path (empty for a new file or
        /// root commit).
        old: Vec<Vec<u8>>,
    },
    /// The blob exceeds [`MAX_RECORD_BYTES`], so callers fail closed rather
    /// than skipping it silently.
    TooLarge { size: u64 },
}

fn is_content_entry(kind: EntryKind) -> bool {
    matches!(
        kind,
        EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link
    )
}

impl Repository {
    /// Every commit reachable from `pushing.new` and not reachable from
    /// `pushing.fetched` (or every commit reachable from `pushing.new` when
    /// `pushing.fetched` is `None`), oldest first, each with its raw message
    /// and every blob, symlink, or gitlink it added or modified.
    pub fn outgoing_commits(&self, pushing: &Pushing) -> Result<Vec<OutgoingCommit>, SyncError> {
        if pushing.fetched == Some(pushing.new) {
            return Ok(Vec::new());
        }
        let git = self.git();
        let new = self.gix_id(pushing.new)?;
        let hidden = pushing.fetched.map(|id| self.gix_id(id)).transpose()?;
        let walk = git
            .rev_walk([new])
            .with_hidden(hidden)
            .all()
            .map_err(|source| self.unreadable(source))?;
        let mut commits = Vec::new();
        for info in walk {
            let info = info.map_err(|source| self.unreadable(source))?;
            let commit = git
                .find_commit(info.id)
                .map_err(|source| self.unreadable(source))?;
            let decoded = commit.decode().map_err(|source| self.unreadable(source))?;
            let message = decoded.message.to_vec();
            let tree = decoded.tree();
            let mut parent_trees = Vec::new();
            for parent_id in decoded.parents() {
                let parent_tree = self.tree_of(parent_id)?;
                if !parent_trees.contains(&parent_tree) {
                    parent_trees.push(parent_tree);
                }
            }
            let mut files = Vec::new();
            self.diff_outgoing_trees(tree, parent_trees, &mut files)?;
            commits.push(OutgoingCommit {
                commit: model_id(&info.id),
                message,
                files,
            });
        }
        // Report the earliest outgoing commit that introduced a finding first.
        commits.reverse();
        Ok(commits)
    }

    /// Iteratively collects every blob, symlink, or gitlink beneath `root`
    /// whose `(oid, kind)` is not present at the same path in any tree of
    /// `parent_trees`. Subtrees whose OID matches any parent's tree OID at
    /// the same path are skipped without decoding.
    fn diff_outgoing_trees(
        &self,
        root: gix::ObjectId,
        parent_trees: Vec<gix::ObjectId>,
        out: &mut Vec<OutgoingFile>,
    ) -> Result<(), SyncError> {
        let git = self.git();
        let mut stack: Vec<(String, gix::ObjectId, Vec<gix::ObjectId>)> =
            vec![(String::new(), root, parent_trees)];
        while let Some((prefix, new_tree, parent_trees)) = stack.pop() {
            if parent_trees.contains(&new_tree) {
                continue;
            }
            let mut parent_maps: Vec<HashMap<BString, (gix::ObjectId, EntryKind)>> =
                Vec::with_capacity(parent_trees.len());
            for parent_tree in parent_trees {
                let tree = git
                    .find_tree(parent_tree)
                    .map_err(|source| self.unreadable(source))?;
                let decoded = tree.decode().map_err(|source| self.unreadable(source))?;
                let map = decoded
                    .entries
                    .into_iter()
                    .map(|entry| {
                        (
                            BString::from(entry.filename),
                            (entry.oid.to_owned(), entry.mode.kind()),
                        )
                    })
                    .collect();
                parent_maps.push(map);
            }
            let tree = git
                .find_tree(new_tree)
                .map_err(|source| self.unreadable(source))?;
            let decoded = tree.decode().map_err(|source| self.unreadable(source))?;
            let mut subtrees = Vec::new();
            for entry in decoded.entries {
                let name = String::from_utf8_lossy(entry.filename);
                let path = if prefix.is_empty() {
                    name.into_owned()
                } else {
                    format!("{prefix}/{name}")
                };
                let kind = entry.mode.kind();
                let oid = entry.oid.to_owned();
                if kind == EntryKind::Tree {
                    let mut child_parents = Vec::new();
                    for map in &parent_maps {
                        if let Some(&(parent_oid, EntryKind::Tree)) = map.get(entry.filename)
                            && !child_parents.contains(&parent_oid)
                        {
                            child_parents.push(parent_oid);
                        }
                    }
                    subtrees.push((path, oid, child_parents));
                } else if kind == EntryKind::Commit {
                    let unchanged = parent_maps
                        .iter()
                        .any(|map| map.get(entry.filename) == Some(&(oid, kind)));
                    if !unchanged {
                        out.push(OutgoingFile {
                            path,
                            blob: OutgoingBlob::Read {
                                bytes: Vec::new(),
                                old: Vec::new(),
                            },
                        });
                    }
                } else if is_content_entry(kind) {
                    let unchanged = parent_maps
                        .iter()
                        .any(|map| map.get(entry.filename) == Some(&(oid, kind)));
                    if unchanged {
                        continue;
                    }
                    let mut old_oids = Vec::new();
                    for map in &parent_maps {
                        if let Some(&(parent_oid, parent_kind)) = map.get(entry.filename)
                            && is_content_entry(parent_kind)
                            && !old_oids.contains(&parent_oid)
                        {
                            old_oids.push(parent_oid);
                        }
                    }
                    let blob = self.read_outgoing_blob(oid, &old_oids)?;
                    out.push(OutgoingFile { path, blob });
                }
            }
            stack.extend(subtrees.into_iter().rev());
        }
        Ok(())
    }

    /// Reads `oid` for scanning (failing closed as `TooLarge` past
    /// [`MAX_RECORD_BYTES`]), along with every parent blob in `old_oids`
    /// that fits within [`MAX_RECORD_BYTES`].
    fn read_outgoing_blob(
        &self,
        oid: gix::ObjectId,
        old_oids: &[gix::ObjectId],
    ) -> Result<OutgoingBlob, SyncError> {
        let git = self.git();
        let header = git
            .find_header(oid)
            .map_err(|source| self.unreadable(source))?;
        if header.size() > MAX_RECORD_BYTES as u64 {
            return Ok(OutgoingBlob::TooLarge {
                size: header.size(),
            });
        }
        let bytes = git
            .find_blob(oid)
            .map_err(|source| self.unreadable(source))?
            .data
            .clone();
        let mut old = Vec::with_capacity(old_oids.len());
        for &old_oid in old_oids {
            let old_header = git
                .find_header(old_oid)
                .map_err(|source| self.unreadable(source))?;
            if old_header.size() <= MAX_RECORD_BYTES as u64 {
                let old_bytes = git
                    .find_blob(old_oid)
                    .map_err(|source| self.unreadable(source))?
                    .data
                    .clone();
                old.push(old_bytes);
            }
        }
        Ok(OutgoingBlob::Read { bytes, old })
    }
}
