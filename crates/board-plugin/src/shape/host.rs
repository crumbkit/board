//! A path on this computer, such as a board's root.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A path on this computer that is absolute and normalised, such as
    /// `/Users/owner/Code/board`: no empty, `.` or `..` segment and no
    /// trailing `/`, so two spellings of one path never both pass.
    HostPath = "^(/|(/([^/.][^/]*|\\.[^/.][^/]*|\\.\\.[^/]+))+)$";
}
