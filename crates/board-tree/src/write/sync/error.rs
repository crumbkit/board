//! Errors from `board sync` (docs/architecture/writes.md, Sync).

use std::io;
use std::time::Duration;

use board_model::{Code, Fields, LogicalPath, ObjectId};

use super::WriteError;
use crate::git::GitError;

/// Fields naming the logical path of the file at `path`.
pub(super) fn fields_at(path: &str) -> Fields {
    LogicalPath::of_physical(path).map_or_else(|_| Fields::default(), |path| Fields::at(&path))
}

/// `duration` in seconds for a message, to a tenth: `1 second`,
/// `0.4 seconds`, `60 seconds`.
fn seconds(duration: Duration) -> String {
    let tenths = (duration.as_millis() + 50) / 100;
    let text = if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    let unit = if text == "1" { "second" } else { "seconds" };
    format!("{text} {unit}")
}

/// A sync that stopped. The local commits stay where they are.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("{} follows no remote branch", branch.as_deref().unwrap_or("HEAD is detached, so it"))]
    NoRemote { branch: Option<String> },
    #[error("git could not be started")]
    NotStarted {
        #[source]
        source: io::Error,
    },
    #[error("git could not {operation} {remote} ({status})")]
    Failed {
        operation: &'static str,
        remote: String,
        status: String,
        stderr: Vec<u8>,
    },
    #[error(
        "git did not {operation} {remote} in the {} the sync had left of its {}, so Board stopped it",
        seconds(*left),
        seconds(*deadline)
    )]
    TimedOut {
        operation: &'static str,
        remote: String,
        /// What was left of the deadline when this git run started.
        left: Duration,
        deadline: Duration,
    },
    #[error(
        "{path} {} here and changed on the remote",
        if *staged { "has a change staged in git's index" } else { "is edited" }
    )]
    Edited {
        path: String,
        /// Whether the edit is in git's index, not in the file on disk.
        staged: bool,
    },
    #[error("{path} cannot be written: {symlink} is a symlink")]
    Symlink { path: String, symlink: String },
    /// `path` is the physical path from the board's root.
    #[error(
        "{path} names git's own directory or leaves the working tree, so the sync did not move HEAD, the index or the working tree"
    )]
    InGit { path: String },
    #[error("another sync of this clone is running; {} is held", lock.display())]
    Busy { lock: std::path::PathBuf },
    #[error("a git {operation} is in progress in this clone{}", unrestored_note(*unrestored))]
    Merging {
        operation: &'static str,
        unrestored: bool,
    },
    #[error("this clone is {kind}, so the history a merge needs may be missing{}", unrestored_note(*unrestored))]
    Shallow {
        kind: &'static str,
        unrestored: bool,
    },
    #[error(
        "{remote}/{branch} is at {fetched}, which does not contain {previous}, the commit this clone fetched last time{}",
        unrestored_note(*unrestored)
    )]
    Rewound {
        remote: String,
        branch: String,
        previous: ObjectId,
        fetched: ObjectId,
        unrestored: bool,
    },
    #[error("{remote} has no branch {branch}{}", absent_note(*previous, *push))]
    NoBranch {
        remote: String,
        branch: String,
        /// The commit this clone fetched last, when the branch was deleted.
        previous: Option<ObjectId>,
        /// Whether the sync could push.
        push: bool,
    },
    #[error("the remote refused the push {attempts} times, the last time with {reason}")]
    GaveUp { attempts: u32, reason: String },
    #[error("HEAD is on {}, not {expected}, so the guarded sync did not fetch", found.as_deref().unwrap_or("no branch"))]
    OtherBranch {
        expected: String,
        found: Option<String>,
    },
    #[error("the index differs from HEAD at {}, so the guarded sync did not fetch", paths.join(", "))]
    Staged { paths: Vec<String> },
    #[error("the merge with {remote}/{branch} conflicts at {}, so HEAD, the index and the working tree did not move{}", paths.join(", "), unrestored_note(*unrestored))]
    Conflicted {
        remote: String,
        branch: String,
        paths: Vec<String>,
        unrestored: bool,
    },
    #[error(
        "the merge with {remote}/{branch} would change this board's id from {held} to {}, so HEAD, the index and the working tree did not move{}",
        fetched.as_deref().unwrap_or("none"),
        unrestored_note(*unrestored)
    )]
    BoardIdChanged {
        remote: String,
        branch: String,
        /// The id this clone holds.
        held: String,
        /// The id the fetched commit holds, if any.
        fetched: Option<String>,
        unrestored: bool,
    },
    #[error("the push of {new} was held before it was sent; HEAD holds it unpushed")]
    Held { new: ObjectId },
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(transparent)]
    Git(#[from] GitError),
}

/// Why a sync does not create a branch the remote lacks: this clone
/// fetched it at `previous`, so it was deleted; the sync may not push; or
/// HEAD has no commit.
fn absent_note(previous: Option<ObjectId>, push: bool) -> String {
    match previous {
        Some(previous) => format!(
            ", though this clone fetched it at {previous}, so it was deleted on the remote and Board does not create it again"
        ),
        None if !push => {
            " yet, and a sync without push (`--no-push`) does not create it".to_owned()
        }
        None => " yet, and HEAD has no commit to start it with".to_owned(),
    }
}

/// The sentence a refusal adds when the remote-tracking ref could not be
/// put back where it was before the fetch.
fn unrestored_note(unrestored: bool) -> &'static str {
    if unrestored {
        "; the remote-tracking ref could not be put back to its earlier commit, so a plain rerun will not refuse a rewritten remote, and a person who expected no rewrite should check the remote before syncing"
    } else {
        ""
    }
}

impl SyncError {
    pub fn code(&self) -> Code {
        match self {
            Self::NoRemote { .. } => Code::SyncNoRemote,
            Self::NotStarted { .. } | Self::Failed { .. } => Code::SyncFailed,
            Self::Edited { .. } => Code::SyncEdited,
            Self::Symlink { .. } => Code::PutSymlink,
            Self::InGit { .. } => Code::PathMalformed,
            Self::Busy { .. } => Code::SyncBusy,
            Self::GaveUp { .. } => Code::SyncGaveUp,
            Self::Merging { .. } => Code::SyncMerging,
            Self::Shallow { .. } => Code::SyncShallow,
            Self::Rewound { .. } => Code::SyncRewound,
            Self::NoBranch { .. } => Code::SyncNoBranch,
            Self::OtherBranch { .. } => Code::SyncOtherBranch,
            Self::Staged { .. } => Code::SyncStaged,
            Self::Conflicted { .. } => Code::SyncConflicted,
            Self::BoardIdChanged { .. } => Code::ConfigBoardIdChanged,
            Self::Held { .. } => Code::SyncHeld,
            Self::TimedOut { .. } => Code::SyncTimeout,
            Self::Write(error) => error.code(),
            Self::Git(error) => error.code(),
        }
    }

    /// The logical path of the file at fault, when it has one.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Edited { path, .. } | Self::Symlink { path, .. } | Self::InGit { path } => {
                fields_at(path)
            }
            Self::Write(error) => error.fields(),
            _ => Fields::default(),
        }
    }

    /// The end of git's stderr, for a run git refused.
    pub fn stderr(&self) -> &[u8] {
        match self {
            Self::Failed { stderr, .. } => stderr,
            _ => &[],
        }
    }
}
