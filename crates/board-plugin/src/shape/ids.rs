//! The two ids Board draws: a record's and a board's. Each is 26 lowercase
//! Crockford base32 characters that spell 128 random bits.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A record's stable id, its `$id`: 26 lowercase Crockford base32
    /// characters that spell 128 random bits, such as
    /// `01h8xgjwbwbkphmq0aqfj1kzy6` (docs/architecture/records/ids.md).
    RecordId = "^[0-7][0-9a-hjkmnp-tv-z]{25}$";
    /// A board's own id, which `min_board` in its settings holds, spelled
    /// as a [`RecordId`] is (docs/architecture/records/ids/board.md).
    BoardId = "^[0-7][0-9a-hjkmnp-tv-z]{25}$";
}
