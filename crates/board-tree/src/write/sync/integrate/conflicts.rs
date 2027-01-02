//! Reconciling `conflicts/*.json` receipts during a sync merge: removing
//! superseded and stale conflict records, settling `kept`, and writing new
//! conflict records (docs/architecture/writes/merging/conflicts.md).

use std::collections::BTreeSet;

use board_model::{
    CONFLICT_TYPE, CONFLICTS_DIRECTORY, Conflict, ConflictKind, ObjectId, Side, canonical_json,
    parse_json,
};
use gix::object::tree::{EntryKind, EntryMode};

use super::super::merge::{self, PinResolution};
use super::super::{Conflicted, SyncError};
use crate::git::{Repository, model_id};

/// The commit and tree context of one sync merge needed to build and prune
/// conflict receipts.
pub(super) struct MergeContext {
    pub(super) base: Option<gix::ObjectId>,
    pub(super) base_tree: Option<gix::ObjectId>,
    pub(super) local: gix::ObjectId,
    pub(super) local_tree: gix::ObjectId,
    pub(super) remote: gix::ObjectId,
    pub(super) remote_tree: gix::ObjectId,
}

/// What a tree holds at a path: its object id and mode.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FoundEntry {
    id: gix::ObjectId,
    mode: EntryMode,
}

impl FoundEntry {
    fn blob(self) -> Option<ObjectId> {
        self.mode.is_blob_or_symlink().then(|| model_id(&self.id))
    }
}

impl Repository {
    /// Removes superseded or stale `board/conflict/v1` receipts under
    /// `conflicts/` from `tree`, updates `kept` on surviving receipts, and
    /// writes any new receipts for `conflicts`.
    pub(super) fn reconcile_conflicts(
        &self,
        context: &MergeContext,
        tree: ObjectId,
        conflicts: &[merge::Conflict],
        pins: &[PinResolution],
    ) -> Result<(gix::ObjectId, Vec<Conflicted>), SyncError> {
        let mut pending = Vec::with_capacity(conflicts.len());
        let mut current_records = BTreeSet::new();
        let mut conflicted_paths = BTreeSet::new();
        for found in conflicts {
            let record =
                self.conflict_record(found, context.local, context.remote, context.base)?;
            let path = format!("{CONFLICTS_DIRECTORY}{}.json", self.name_of(&record));
            current_records.insert(path.clone());
            conflicted_paths.insert(found.path.as_str());
            pending.push((path, record));
        }
        let pin_paths: BTreeSet<&str> = pins.iter().map(|pin| pin.path.as_str()).collect();
        let mut tree = self.gix_id(tree)?;
        tree = self.prune_conflicts(
            context,
            tree,
            &current_records,
            &conflicted_paths,
            &pin_paths,
        )?;
        tree = self.gix_id(merge::settle_kept(self, model_id(&tree))?)?;
        let mut recorded = Vec::with_capacity(pending.len());
        if !pending.is_empty() {
            let git = self.git();
            let mut editor = git
                .edit_tree(tree)
                .map_err(|source| self.unreadable(source))?;
            for (path, record) in pending {
                // A record that is already there is about this same
                // conflict, and is not replaced, so it keeps its commits.
                if self.entry_in(tree, &path)?.is_none() {
                    let bytes = canonical_json(&record.to_value()).into_bytes();
                    let blob = git
                        .write_blob(&bytes)
                        .map_err(|source| self.unreadable(source))?
                        .detach();
                    editor
                        .upsert(path.as_str(), EntryKind::Blob, blob)
                        .map_err(|source| self.unreadable(source))?;
                }
                recorded.push(Conflicted {
                    path: record.path,
                    kind: record.kind,
                    kept: record.kept,
                    record: path,
                });
            }
            tree = editor
                .write()
                .map_err(|source| self.unreadable(source))?
                .detach();
        }
        Ok((tree, recorded))
    }

    /// Removes prior `board/conflict/v1` receipts under `conflicts/` that
    /// are superseded by this sync or stale against `tree`. Receipts in
    /// `current_records` and non-conflict or malformed files are left alone.
    fn prune_conflicts(
        &self,
        context: &MergeContext,
        tree: gix::ObjectId,
        current_records: &BTreeSet<String>,
        conflicted_paths: &BTreeSet<&str>,
        pin_paths: &BTreeSet<&str>,
    ) -> Result<gix::ObjectId, SyncError> {
        let dir_name = CONFLICTS_DIRECTORY.trim_end_matches('/');
        let Some(directory) = self.found_in(tree, dir_name)? else {
            return Ok(tree);
        };
        if !directory.mode.is_tree() {
            return Ok(tree);
        }
        let git = self.git();
        let found = git
            .find_tree(directory.id)
            .map_err(|source| self.unreadable(source))?;
        let decoded = found.decode().map_err(|source| self.unreadable(source))?;
        let mut stale = Vec::new();
        for entry in &decoded.entries {
            if !entry.mode.is_blob_or_symlink() {
                continue;
            }
            let Ok(name) = std::str::from_utf8(entry.filename.as_ref()) else {
                continue;
            };
            let entry_path = format!("{CONFLICTS_DIRECTORY}{name}");
            if current_records.contains(&entry_path) {
                continue;
            }
            let Some(bytes) = self.read_blob(model_id(entry.oid))? else {
                continue;
            };
            let Ok(value) = parse_json(&bytes) else {
                continue;
            };
            if value.get("$type").and_then(|tag| tag.as_str()) != Some(CONFLICT_TYPE) {
                continue;
            }
            let Ok(record) = Conflict::from_value(&value) else {
                continue;
            };
            if self.should_prune(
                context,
                tree,
                &entry_path,
                &record,
                conflicted_paths,
                pin_paths,
            )? {
                stale.push(entry_path);
            }
        }
        if stale.is_empty() {
            return Ok(tree);
        }
        let mut editor = git
            .edit_tree(tree)
            .map_err(|source| self.unreadable(source))?;
        for path in stale {
            editor
                .remove(path.as_str())
                .map_err(|source| self.unreadable(source))?;
        }
        Ok(editor
            .write()
            .map_err(|source| self.unreadable(source))?
            .detach())
    }

    /// Whether an existing `board/conflict/v1` receipt at `entry_path` is
    /// superseded by this sync or stale against the merged `tree`.
    fn should_prune(
        &self,
        context: &MergeContext,
        tree: gix::ObjectId,
        entry_path: &str,
        record: &Conflict,
        conflicted_paths: &BTreeSet<&str>,
        pin_paths: &BTreeSet<&str>,
    ) -> Result<bool, SyncError> {
        let target = record.path.as_str();
        if conflicted_paths.contains(target) || pin_paths.contains(target) {
            return Ok(true);
        }
        // Stale against the resulting tree: missing (cleanly deleted), or
        // holding content that no longer matches either conflicted side.
        match self.found_in(tree, target)? {
            None => return Ok(true),
            Some(found) if found.mode.is_tree() => {
                if record.kind != ConflictKind::FileDirectory {
                    return Ok(true);
                }
            }
            Some(found) => {
                let held = found.blob();
                let matches_side =
                    held.is_some() && (held == record.local.blob || held == record.remote.blob);
                if !matches_side {
                    return Ok(true);
                }
            }
        }
        // Cleanly resolved during this sync: both sides changed the target
        // cleanly, or one side changed it after the receipt was already in
        // the common ancestor (leaving newly-arrived swapped-merge receipts
        // for `settle_kept` to update).
        let base_entry = context
            .base_tree
            .map(|base| self.found_in(base, target))
            .transpose()?
            .flatten();
        let local_entry = self.found_in(context.local_tree, target)?;
        let remote_entry = self.found_in(context.remote_tree, target)?;
        let local_changed = local_entry != base_entry;
        let remote_changed = remote_entry != base_entry;
        if local_changed && remote_changed {
            return Ok(true);
        }
        if (local_changed || remote_changed)
            && let Some(base_tree) = context.base_tree
            && self.entry_in(base_tree, entry_path)?.is_some()
        {
            return Ok(true);
        }
        Ok(false)
    }

    /// The object id and mode the tree `tree` holds at `path`, if any.
    fn found_in(
        &self,
        mut tree: gix::ObjectId,
        path: &str,
    ) -> Result<Option<FoundEntry>, SyncError> {
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            let found = self
                .git()
                .find_tree(tree)
                .map_err(|source| self.unreadable(source))?;
            let decoded = found.decode().map_err(|source| self.unreadable(source))?;
            let Some(entry) = decoded.entries.iter().find(|entry| entry.filename == part) else {
                return Ok(None);
            };
            if parts.peek().is_none() {
                return Ok(Some(FoundEntry {
                    id: entry.oid.to_owned(),
                    mode: entry.mode,
                }));
            }
            if !entry.mode.is_tree() {
                return Ok(None);
            }
            tree = entry.oid.to_owned();
        }
        Ok(None)
    }

    /// A name for the record of a conflict: the hash of its path and the
    /// three blobs in dispute (the ancestor's and each side's, or `-` for
    /// none), the sides in order of id. The same conflict always has the
    /// same name, and a later conflict at the same path, over other content,
    /// has another.
    fn name_of(&self, record: &Conflict) -> String {
        let blob =
            |blob: Option<ObjectId>| blob.map_or_else(|| "-".to_owned(), |id| id.to_string());
        // The two sides in order of id, so the same pair merged with the
        // sides swapped, by two clones each the other's remote, is one name.
        let mut sides = [blob(record.local.blob), blob(record.remote.blob)];
        sides.sort();
        let key = format!(
            "{}\n{}\n{}\n{}",
            record.path,
            blob(record.base),
            sides[0],
            sides[1]
        );
        self.blob_id(key.as_bytes()).to_string()
    }

    /// The record of `found`, a conflict between `local` and `remote`
    /// whose common ancestor is `base`.
    fn conflict_record(
        &self,
        found: &merge::Conflict,
        local: gix::ObjectId,
        remote: gix::ObjectId,
        base: Option<gix::ObjectId>,
    ) -> Result<Conflict, SyncError> {
        let (kind, kept, held) = match found.kind {
            merge::ConflictKind::BothChanged { local, remote } => (
                ConflictKind::BothChanged,
                Side::Remote,
                (Some(local), Some(remote)),
            ),
            merge::ConflictKind::EditDelete {
                edited,
                by: Side::Local,
            } => (ConflictKind::EditDelete, Side::Local, (Some(edited), None)),
            merge::ConflictKind::EditDelete {
                edited,
                by: Side::Remote,
            } => (ConflictKind::EditDelete, Side::Remote, (None, Some(edited))),
            merge::ConflictKind::FileDirectory {
                file,
                by: Side::Local,
            } => (
                ConflictKind::FileDirectory,
                Side::Remote,
                (Some(file), None),
            ),
            merge::ConflictKind::FileDirectory {
                file,
                by: Side::Remote,
            } => (
                ConflictKind::FileDirectory,
                Side::Remote,
                (None, Some(file)),
            ),
        };
        Ok(Conflict {
            path: found.path.clone(),
            kind,
            kept,
            base: found.base,
            local: self.last_change(local, base, &found.path, held.0)?,
            remote: self.last_change(remote, base, &found.path, held.1)?,
        })
    }
}
