//! The schemas a put reads while it holds the lock, each read and compiled
//! once.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use board_model::RecordType;
use board_tree::Reader;
use board_validate::Schema;

use super::Refreshing;
use crate::board::Board;
use crate::verdict::SchemaFound;

/// Each record type's schema, or what is there instead, read and compiled
/// once while the lock is held, so a batch compiles a schema once per type
/// and not once per line.
#[derive(Debug, Default)]
pub(crate) struct Schemas<'r> {
    pub(super) held: HashMap<RecordType, Result<Schema, SchemaFound>>,
    /// How many schemas were compiled. Work-count tests assert it.
    pub(crate) compiled: usize,
    /// The working tree's reader, made by the first read, so the schemas
    /// a command reads through symlinks share one snapshot.
    pub(super) reader: Option<Reader<'r>>,
    /// The refresh of a built-in plugin's schemas that a put makes, when
    /// its records have a type the plugin ships.
    pub(super) refresh: Option<Refreshing>,
}

impl<'r> Schemas<'r> {
    /// The reader `reader` holds, made for `board` the first time. It
    /// takes the field, so a caller can borrow the other fields beside it.
    pub(super) fn reader<'s>(
        reader: &'s mut Option<Reader<'r>>,
        board: &'r Board,
    ) -> &'s mut Reader<'r> {
        reader.get_or_insert_with(|| board.repository().reader())
    }

    /// The schema of `record_type` in `board`'s working tree, read and
    /// compiled the first time, or what is there instead, or the shipped
    /// schema a refreshing put replaces a stale copy with.
    pub(crate) fn schema(
        &mut self,
        board: &'r Board,
        record_type: &RecordType,
    ) -> Result<&Schema, SchemaFound> {
        self.refresh_for(board, record_type);
        let Self {
            held,
            compiled,
            reader,
            ..
        } = self;
        let schema = match held.entry(record_type.clone()) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(entry) => {
                let reader = Self::reader(reader, board);
                let schema = board.read_schema(reader, entry.key());
                *compiled += usize::from(schema.is_ok());
                entry.insert(schema)
            }
        };
        schema.as_ref().map_err(SchemaFound::clone)
    }
}
