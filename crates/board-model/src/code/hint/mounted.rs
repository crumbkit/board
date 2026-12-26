//! The hints for a code whose file at fault is in a mounted board, which
//! Board cannot write, so the fix goes to that board's repository.

use super::symlink;
use crate::command::word;
use crate::{Code, Fields, LogicalPath};

/// The hint for `code` with the values in `fields` when the file at fault
/// is in the board mounted at `mount`, if it differs from the root board's.
pub(super) fn mounted(code: Code, fields: &Fields, mount: &LogicalPath) -> Option<String> {
    let repository = format!("in the repository of the board mounted at {mount}");
    // A mount path that cannot print as one word is named in words, since
    // the root board's hint would send the fix to the wrong repository.
    let (update, types) = match word(mount.as_str()) {
        Some(mount) => (
            format!("run `board mount update {mount}`"),
            format!("`board check {mount}/.board/types`"),
        ),
        None => (
            "run `board mount update` with the mount's path".to_owned(),
            "`board check` of the mount's `.board/types`".to_owned(),
        ),
    };
    let schema = fields.schema.as_ref();
    Some(match code {
        Code::MountCommitMissing => format!(
            "the mount at {} is {repository}, which Board cannot write; fetch the commit \
             into the repository the mount names, or update the mount there",
            fields.path.as_ref()?
        ),
        Code::MountCycle => format!(
            "the mount at {} is {repository}, which Board cannot write; remove the mount \
             there, or mount a board that does not mount this one",
            fields.path.as_ref()?
        ),
        Code::RecordUnknownType => format!(
            "add the type's schema at `{}` {repository}, or fix `$type` there",
            schema?
        ),
        Code::SchemaInvalid => format!(
            "fix the schema at `{}` {repository}; {types} says what failed",
            schema?
        ),
        Code::RefDangling => format!(
            "{} is {repository}, which Board cannot write; there, {}, then {update}",
            fields.path.as_ref()?,
            match fields.pointer.as_ref() {
                Some(pointer) => format!(
                    "create what the reference at `{pointer}` names, or change the reference"
                ),
                None => "create the file the link names, or change the link's `path`".to_owned(),
            }
        ),
        Code::JsonParse
        | Code::JsonMergeConflict
        | Code::JsonDuplicateKey
        | Code::JsonNotUtf8
        | Code::JsonLossyNumber
        | Code::FrontmatterParse
        | Code::FrontmatterUnsupported
        | Code::MarkdownMergeConflict => format!(
            "{} is {repository}, which Board cannot write; fix the file there as the message says, then {update}",
            fields.path.as_ref()?
        ),
        Code::SymlinkOutside | Code::SymlinkLoop | Code::SymlinkDangling => format!(
            "{} is {repository}, which Board cannot write; there, {}, then {update}",
            fields.path.as_ref()?,
            symlink(code, fields)?
        ),
        _ => return None,
    })
}
