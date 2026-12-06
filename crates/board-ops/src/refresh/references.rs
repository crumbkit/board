//! Whether a record that a board's copy of a schema and the shipped schema
//! both admit still needs the copy for its references, judged as `board
//! check` follows a reference (docs/plugins/lifecycle/updating.md).

use std::convert::Infallible;

use board_model::{Location, LogicalPath, Object, RecordType};
use board_tree::{Reader, ResolveError};
use board_validate::{Reference, Schema};
use serde_json::Value;

use crate::Board;
use crate::check::follow;

/// What a needs check follows a record's references with: the board, a
/// resolver of the working tree and the root repository's reader.
pub(super) struct Following<'f, 'r, R> {
    pub(super) board: &'f Board,
    pub(super) resolve: &'f mut R,
    pub(super) root: &'f mut Reader<'r>,
}

impl<R: FnMut(&LogicalPath) -> Result<Location, ResolveError>> Following<'_, '_, R> {
    /// Whether `record`, which `copy` and `shipped` both admit, has a
    /// reference that fails under `shipped` and did not under `copy`: one
    /// the shipped schema adds, or whose accepted types or locality it
    /// changes, to a target that no longer passes.
    pub(super) fn narrowed(&mut self, copy: &Schema, shipped: &Schema, record: &Value) -> bool {
        let before = copy.references(record);
        let after = shipped.references(record);
        if before == after {
            return false;
        }
        for reference in after.iter().filter(|after| !before.contains(after)) {
            if !self.fails(reference) {
                continue;
            }
            let held = before.iter().find(|held| held.pointer == reference.pointer);
            if !held.is_some_and(|held| self.fails(held)) {
                return true;
            }
        }
        false
    }

    /// Whether `board check` fails `reference`.
    fn fails(&mut self, reference: &Reference) -> bool {
        let resolved = (self.resolve)(&reference.path);
        let followed = follow::<Infallible>(
            &reference.path,
            (reference.accepts.as_deref(), reference.local),
            resolved,
            |location| Ok(self.type_at(location)),
        );
        let Ok((_, failure)) = followed;
        failure.is_some()
    }

    /// The `$type` of the record at `location`, read with the `types` of
    /// the board that holds it. A mounted board's root is reached through
    /// its mount, whose record is what a reference to `/repos/<name>`
    /// names, as `board check` reads it.
    fn type_at(&mut self, location: &Location) -> Option<RecordType> {
        if let (true, Some(mount)) = (location.path.is_empty(), location.pointers.last()) {
            return self.type_at(mount);
        }
        match location.object {
            Object::Blob(blob) => self.board.read_type(self.root, location, blob),
            Object::Directory => None,
        }
    }
}
