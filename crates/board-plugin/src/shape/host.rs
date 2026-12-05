//! A path on this computer, as the owner's signed-rounds file names a
//! board's root.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A path on this computer that is absolute and normalised, such as
    /// `/Users/owner/Code/board`: no empty, `.` or `..` segment and no
    /// trailing `/`, so two spellings of one path never both pass.
    HostPath = "^(/|(/([^/.][^/]*|\\.[^/.][^/]*|\\.\\.[^/]+))+)$";
}

/// Whether `text` is a [`HostPath`], as its pattern says.
#[must_use]
pub fn host_path(text: &str) -> bool {
    text == "/"
        || text.strip_prefix('/').is_some_and(|rest| {
            rest.split('/')
                .all(|segment| !matches!(segment, "" | "." | ".."))
        })
}
