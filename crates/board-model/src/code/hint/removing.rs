//! The hints for an rm that a code refuses.

use crate::command::word;
use crate::{Code, LogicalPath};

/// The hint for an rm of `path` that `code` refuses, or `None` when the path
/// cannot print as one word.
pub(super) fn removing(code: Code, path: &LogicalPath) -> Option<String> {
    let path = word(path.as_str())?;
    Some(if code == Code::RmDirectory {
        format!(
            "rm removes one file; `board ls {path}` lists the files to remove, one at a time or as remove lines of one put --batch"
        )
    } else {
        format!(
            "`board refs {path}` lists every record that names it; put each without the reference or with a new target and run rm again, or run rm again with `--leave-dangling` to remove it anyway, after which board check reports each reference as `board::ref::dangling`"
        )
    })
}

/// The hint for an rm that `code` refuses or warns of, with no values
/// filled in.
pub(super) fn generic(code: Code) -> &'static str {
    match code {
        Code::RmDirectory => {
            "rm removes one file; `board ls <path>` lists the files to remove, one at a time or as remove lines of one put --batch"
        }
        Code::RmReferenced => {
            "`board refs <path>` lists every record that names the path; put each without the reference or with a new target and run rm again, or run rm again with `--leave-dangling` to remove it anyway, after which board check reports each reference as `board::ref::dangling`"
        }
        Code::RmChanged => {
            "other writers changed the files under the path while rm searched for their referrers; run rm again, or run rm again with `--leave-dangling` to remove without looking for referrers"
        }
        _ => {
            "rm removed the record, and a change's `surfaced` list or a Markdown link still names it; edit that referrer if the reference matters, since board check reports it as `board::ref::dangling`"
        }
    }
}
