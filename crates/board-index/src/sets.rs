//! Which place each kept set of decided rows describes, so that keeping a
//! new set for a place deletes the older ones
//! (docs/architecture/performance/warm/decisions.md).

use board_model::{Digest, LogicalPath};
use rusqlite::params;

use crate::open::IndexError;
use crate::schema::COUNTED;
use crate::store::Writer;

/// What a kept set describes. A mount's key and the working tree's slot both
/// change with the build, and a mount's with its commit, so each upgrade
/// and each mount move writes a new set for the same place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'p> {
    /// The working tree of the index's board.
    WorkingTree,
    /// The mounted source whose route this is.
    Mount(&'p LogicalPath),
}

impl Place<'_> {
    /// How the `sets` table names it: `worktree`, or the route, which starts
    /// with `/`.
    fn name(self) -> String {
        match self {
            Self::WorkingTree => "worktree".to_owned(),
            Self::Mount(route) => route.to_string(),
        }
    }
}

/// How many sets a place keeps: the newest, and the one written before it,
/// because `--checkout` runs and plain runs read a mount at different
/// commits, and an old and a new build alternate during an upgrade.
const KEPT_SETS: i64 = 2;

impl Writer {
    /// Records that `key` is the newest set for `place`, and deletes every
    /// older set of `place` but the one written just before, with its
    /// references and, for a slot, its inputs. Counts a prune when it deletes
    /// one, so a view filled from a deleted set is built again. Returns the
    /// sets it deleted.
    pub(crate) fn supersede(&self, key: &Digest, place: Place<'_>) -> Result<usize, IndexError> {
        let place = place.name();
        let connection = self.connection();
        connection
            .prepare_cached(
                "INSERT OR REPLACE INTO main.sets (key, place, written)
                 SELECT ?1, ?2, coalesce(max(written), 0) + 1 FROM main.sets WHERE place = ?2",
            )?
            .execute(params![key.hex(), place])?;
        let older: Vec<String> = connection
            .prepare_cached(
                "SELECT key FROM main.sets WHERE place = ?1
                 ORDER BY written DESC LIMIT -1 OFFSET ?2",
            )?
            .query_map(params![place, KEPT_SETS], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for key in &older {
            for statement in [
                "DELETE FROM main.decided WHERE key = ?1",
                "DELETE FROM main.resolutions WHERE key = ?1",
                "DELETE FROM main.inputs WHERE slot = ?1",
                "DELETE FROM main.fsmonitor WHERE slot = ?1",
                "DELETE FROM main.slots WHERE slot = ?1",
                "DELETE FROM main.sets WHERE key = ?1",
            ] {
                connection.execute(statement, [key])?;
            }
        }
        if !older.is_empty() {
            connection.execute(COUNTED, [])?;
        }
        Ok(older.len())
    }
}
