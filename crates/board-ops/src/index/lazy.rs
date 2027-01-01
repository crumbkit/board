//! Lazy warm-refresh helpers: loading pointer facts alone on an unchanged
//! working tree and deferring full blob and link scans until needed.

use std::collections::HashMap;

use board_index::{BlobFact, IndexError, Worktree, Writer};
use board_model::{BlobSet, FastState, Kind, ObjectId, RecordType, Role, Source, Types};
use board_tree::{Directories, Entry, ItemType};

use super::{Facts, Indexed, Kept, Refresh, RefreshError, Refreshed, facts};
use crate::board::Board;

/// Blobs of `.json` files sitting beside a same-named directory in
/// `directories` whose index fact says they hold no pointer, so a warm walk
/// need not read them without scanning all of `main.blobs`.
pub(super) fn plain_beside_dirs(
    writer: &Writer,
    worktree: &Worktree,
    directories: &Directories,
) -> Result<BlobSet, IndexError> {
    let mut candidates = worktree.json_beside_dir_blobs();
    let mut path = String::new();
    for (directory, listing) in directories {
        let Some(dir_str) = directory.to_str() else {
            continue;
        };
        for item in &listing.items {
            if item.file_type != Some(ItemType::File) {
                continue;
            }
            let Some(stem) = item.name.strip_suffix(b".json") else {
                continue;
            };
            let has_dir = listing
                .items
                .binary_search_by(|other| other.name.as_slice().cmp(stem))
                .is_ok_and(|at| listing.items[at].file_type == Some(ItemType::Directory));
            if !has_dir {
                continue;
            }
            let Ok(name) = std::str::from_utf8(&item.name) else {
                continue;
            };
            path.clear();
            if !dir_str.is_empty() {
                path.push_str(dir_str);
                path.push('/');
            }
            path.push_str(name);
            if let Some(blob) = worktree.blob_of(&path) {
                candidates.push(blob);
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    let mut plain = BlobSet::default();
    for blob in candidates {
        if writer.blob_holds_no_pointer(blob)? {
            plain.insert(blob);
        }
    }
    Ok(plain)
}

/// Pointer facts alone for `entries`, read through `blobs_type` when the
/// working tree did not change and full facts may not be needed.
fn pointer_facts(writer: &Writer, types: &Types, entries: &[Entry]) -> Result<Facts, IndexError> {
    let pointers = writer.pointer_blobs()?;
    let mut blob_ids = BlobSet::default();
    let mut by_key: HashMap<(ObjectId, Option<RecordType>), Option<RecordType>> =
        HashMap::with_capacity(pointers.len());
    for pointer in pointers {
        blob_ids.insert(pointer.blob);
        by_key.insert((pointer.blob, pointer.typed), pointer.record_type);
    }
    let mut found = Facts::with_capacity_and_hasher(by_key.len(), FastState::default());
    for entry in entries {
        let Some(blob) = entry.blob else {
            continue;
        };
        if !blob_ids.contains(&blob) {
            continue;
        }
        let Some(reading) = types.reading(&entry.path) else {
            continue;
        };
        if reading.role != Role::Json {
            continue;
        }
        if let Some(record_type) = by_key.get(&(blob, reading.typed.clone())) {
            found.insert(
                entry.path.clone(),
                Indexed {
                    blob,
                    reading,
                    fact: BlobFact {
                        kind: Kind::Pointer,
                        record_type: record_type.clone(),
                        code: None,
                        reason: None,
                        links: Vec::new(),
                    },
                    validation: None,
                },
            );
        }
    }
    Ok(found)
}

impl Board {
    /// Walks the working tree and loads full facts only when the tree
    /// changed; on an unchanged tree, loads pointer facts alone so a warm
    /// snapshot can skip scanning `blobs` and `links`.
    pub(crate) fn refresh_lazy(&self, writer: &Writer) -> Result<Refresh, RefreshError> {
        let _timed = self.timed("index.refresh");
        let mut work = Refreshed::default();
        let mut kept = Kept::new(self.built_in_names().to_vec())
            .with_pack_prefixes(self.pack_prefixes(self.repository().path(), &Source::WorkingTree));
        let (entries, listings) = self.walk(writer, &mut work, &mut kept)?;
        let warm = work.hashed == 0 && !writer.wrote()?;
        let (facts, facts_loaded) = if warm {
            let timed = self.timed("index.refresh.facts");
            let found = pointer_facts(writer, &self.config().types, &entries)?;
            drop(timed);
            (found, false)
        } else {
            let timed = self.timed("index.refresh.facts");
            kept.stored = writer.facts_for_entries(&entries)?;
            let source = &Source::WorkingTree;
            let found = facts(
                writer,
                (self.repository(), source, &self.config().types),
                &entries,
                &mut work,
                &mut kept,
            )?;
            drop(timed);
            (found, true)
        };
        let head = self.repository().head_tree()?;
        Ok(Refresh {
            entries,
            listings,
            facts,
            facts_loaded,
            kept,
            head,
            work,
        })
    }

    /// Loads full working-tree facts into `refresh` when [`Board::refresh_lazy`]
    /// loaded pointers alone.
    pub(crate) fn ensure_facts(
        &self,
        writer: &Writer,
        refresh: &mut Refresh,
    ) -> Result<(), RefreshError> {
        if refresh.facts_loaded {
            return Ok(());
        }
        let timed = self.timed("index.refresh.facts");
        refresh.kept.stored = writer.facts_for_entries(&refresh.entries)?;
        let source = &Source::WorkingTree;
        refresh.facts = facts(
            writer,
            (self.repository(), source, &self.config().types),
            &refresh.entries,
            &mut refresh.work,
            &mut refresh.kept,
        )?;
        refresh.facts_loaded = true;
        drop(timed);
        Ok(())
    }
}
