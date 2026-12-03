//! A file in a repository, named from the repository's root.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A file in a repository as git and GitHub name it from the
    /// repository's root, such as `src/main.rs`: `/`-separated segments,
    /// none empty, `.` or `..`, so it never leaves the repository.
    RepoFile = "^(\\.\\.[^/]+|\\.[^./][^/]*|[^./][^/]*)(/(\\.\\.[^/]+|\\.[^./][^/]*|[^./][^/]*))*$";
}

/// Whether `text` is a [`RepoFile`]: one or more `/`-separated segments,
/// none empty, `.` or `..`, as its pattern says.
#[must_use]
pub fn repo_file(text: &str) -> bool {
    text.split('/')
        .all(|segment| !matches!(segment, "" | "." | ".."))
}
