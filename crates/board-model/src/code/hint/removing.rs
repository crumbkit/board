//! The hints for an rm that a code refuses.

use crate::{Code, LogicalPath};

/// The hint for an rm of `path` that `code` refuses.
pub(super) fn removing(code: Code, path: &LogicalPath) -> String {
    if code == Code::RmDirectory {
        format!(
            "rm removes one file; `board ls {path}` lists the files to remove, one at a time or as remove lines of one put --batch"
        )
    } else {
        format!(
            "`board refs {path}` lists every record that names it; put each without the reference or with a new target and run rm again, or run rm again with `--leave-dangling` to remove it anyway, after which board check reports each reference as `board::ref::dangling`"
        )
    }
}
