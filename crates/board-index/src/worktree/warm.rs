//! Warm working-tree queries against the index: loading stored rows without
//! scanning `blobs` or `links`, reading pointer blobs alone, and loading facts
//! for walked entries on demand.

use std::time::{SystemTime, UNIX_EPOCH};

use board_model::{ObjectId, RecordType, Role};
use board_tree::Entry;
use rusqlite::OptionalExtension;

use super::{StoredFacts, Worktree, order_role, worktree_row};
use crate::open::IndexError;
use crate::store::Writer;

/// A valid pointer blob stored in `main.blobs`, with its `typed` override and
/// record type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerBlob {
    pub blob: ObjectId,
    pub typed: Option<RecordType>,
    pub record_type: Option<RecordType>,
}

impl Worktree {
    /// The stored blob for `path`, if the index held one, without moving the
    /// walk cursor.
    pub fn blob_of(&self, path: &str) -> Option<ObjectId> {
        let paths = &self.paths;
        let at = self
            .rows
            .binary_search_by(|row| paths[row.path.clone()].cmp(path))
            .ok()?;
        self.rows[at].blob
    }

    /// The stored blobs of `.json` rows whose stem is a directory prefix of
    /// another row (e.g. `tasks/a.json` beside `tasks/a/...`), in one linear
    /// pass over the sorted paths.
    pub fn json_beside_dir_blobs(&self) -> Vec<ObjectId> {
        let mut blobs = Vec::new();
        let paths = &self.paths;
        for (at, row) in self.rows.iter().enumerate() {
            let Some(blob) = row.blob else {
                continue;
            };
            let path = &paths[row.path.clone()];
            let Some(stem) = path.strip_suffix(".json") else {
                continue;
            };
            let prefix = stem.as_bytes();
            for other in &self.rows[at + 1..] {
                let bytes = paths[other.path.clone()].as_bytes();
                if !bytes.starts_with(prefix) {
                    break;
                }
                match bytes.get(prefix.len()).copied() {
                    Some(b'/') => {
                        blobs.push(blob);
                        break;
                    }
                    Some(byte) if byte > b'/' => break,
                    _ => {}
                }
            }
        }
        blobs
    }
}

impl Writer {
    /// The working tree's stored rows alone, without scanning `blobs` or
    /// `links`, for a warm walk that loads full facts only when needed.
    pub fn worktree_rows(&self) -> Result<Worktree, IndexError> {
        let refreshed_ns: Option<String> = self
            .connection()
            .prepare_cached("SELECT value FROM main.state WHERE key = 'refreshed_ns'")?
            .query_row([], |row| row.get(0))
            .optional()?;
        let mut statement = self.connection().prepare_cached(
            "SELECT path, logical, code, blob, size, modified_ns, changed_ns, inode, mode
             FROM main.worktree ORDER BY path",
        )?;
        let (mut paths, mut rows) = (String::new(), Vec::new());
        let mut query = statement.query([])?;
        while let Some(row) = query.next()? {
            let path = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            let stored = worktree_row(row, paths.len()..paths.len() + path.len(), path)?;
            paths.push_str(path);
            rows.push(stored);
        }
        Ok(Worktree {
            paths,
            rows,
            next: 0,
            facts: StoredFacts::default(),
            refreshed_ns: refreshed_ns.and_then(|value| value.parse().ok()),
            started_ns: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| {
                    i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
                }),
            hashed: 0,
        })
    }

    /// Whether the index holds any blob fact at all.
    pub fn has_blobs(&self) -> Result<bool, IndexError> {
        let exists: bool = self
            .connection()
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM main.blobs LIMIT 1)")?
            .query_row([], |row| row.get(0))?;
        Ok(exists)
    }

    /// Whether the index holds a JSON fact for `blob` saying it holds no
    /// pointer ([`board_model::holds_no_pointer`]).
    pub fn blob_holds_no_pointer(&self, blob: ObjectId) -> Result<bool, IndexError> {
        let exists: bool = self
            .connection()
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM main.blobs \
                 WHERE blob = ?1 AND role = 'json' AND code IS NULL \
                 AND kind IN ('json', 'record') LIMIT 1)",
            )?
            .query_row([blob.to_string()], |row| row.get(0))?;
        Ok(exists)
    }

    /// Each valid pointer blob in the index, with its `typed` override and
    /// record type, read through the `blobs_type` index.
    pub fn pointer_blobs(&self) -> Result<Vec<PointerBlob>, IndexError> {
        let mut statement = self.connection().prepare_cached(
            "SELECT blob, typed, type FROM main.blobs \
             WHERE type IN ('board/mount/v1', 'board/repo/v1') \
             AND role = 'json' AND kind = 'pointer' AND code IS NULL",
        )?;
        let mut rows = Vec::new();
        let mut query = statement.query([])?;
        while let Some(row) = query.next()? {
            let text = |at| row.get_ref(at)?.as_str().map_err(rusqlite::Error::from);
            let Some(blob) = ObjectId::from_hex(text(0)?) else {
                continue;
            };
            let typed = match text(1)? {
                "" => None,
                typed => match RecordType::try_from(typed.to_owned()) {
                    Ok(typed) => Some(typed),
                    Err(_) => continue,
                },
            };
            let record_type = row
                .get_ref(2)?
                .as_str_or_null()
                .map_err(rusqlite::Error::from)?
                .and_then(|value| RecordType::try_from(value.to_owned()).ok());
            rows.push(PointerBlob {
                blob,
                typed,
                record_type,
            });
        }
        Ok(rows)
    }

    /// The facts the index holds for each entry's blob in the role its path
    /// gives it, with its Markdown links, in one scan of `blobs` and `links`.
    pub fn facts_for_entries(&self, entries: &[Entry]) -> Result<StoredFacts, IndexError> {
        let mut wanted: Vec<(ObjectId, Role)> = entries
            .iter()
            .filter_map(|entry| Some((entry.blob?, Role::of(&entry.path)?)))
            .collect();
        wanted.sort_unstable_by(|(blob, role), (other, other_role)| {
            order_role((blob, *role), (other, *other_role))
        });
        wanted.dedup();
        let mut facts = self.facts_of(&wanted)?;
        self.links_into(&mut facts)?;
        Ok(facts)
    }
}
