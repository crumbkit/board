//! The id Board draws for a board.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A board's own id, which `min_board` in its settings holds: 26
    /// lowercase Crockford base32 characters that spell 128 random bits,
    /// such as `01h8xgjwbwbkphmq0aqfj1kzy6`
    /// (docs/architecture/records/board-id.md).
    BoardId = "^[0-7][0-9a-hjkmnp-tv-z]{25}$";
}
