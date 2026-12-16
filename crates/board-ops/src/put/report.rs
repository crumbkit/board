//! What a put wrote and removed, and the commit it made.

use board_model::{Code, Location, LogicalPath, ObjectId};

use super::{Dropped, Named, Warning};
use crate::check::Detail;

/// One file a put wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    /// Where the record now is, with every pointer followed to reach it.
    pub location: Location,
    pub display: LogicalPath,
    /// The blob the file held before, or `None` for a new file.
    pub previous: Option<ObjectId>,
    pub blob: ObjectId,
    /// What `check` finds wrong with the written record: a pointer or
    /// reference that does not resolve, or reaches the wrong type, or a
    /// binding that does not fit its view.
    pub degraded: Option<(Code, Detail)>,
    /// What a check found wrong with the record or file, which the put
    /// wrote anyway, each with the task it filed.
    pub warnings: Vec<Warning>,
    /// The `repo` of a mount written under a temporary directory.
    pub temporary: Option<String>,
}

/// One file a put removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub path: LogicalPath,
    /// The blob the file held.
    pub blob: ObjectId,
}

/// What a put wrote and removed, and the commit it made.
#[derive(Clone, Debug, PartialEq)]
pub struct PutReport {
    pub writes: Vec<Written>,
    pub removed: Vec<Removed>,
    /// The paths a removal that ignores what names nothing found absent.
    pub absent: Vec<LogicalPath>,
    pub commit: Option<ObjectId>,
    /// Each field a command-line put dropped because the record's type does
    /// not name it, in the order written.
    pub dropped: Vec<Dropped>,
    /// Each path rm removed that only a change's `surfaced` list or a
    /// Markdown link still names, with those referrers, which rm warns of.
    pub referenced_softly: Vec<Named>,
}

impl PutReport {
    /// What a put wrote, and its commit.
    pub(crate) const fn new(writes: Vec<Written>, commit: Option<ObjectId>) -> Self {
        Self {
            writes,
            removed: Vec::new(),
            absent: Vec::new(),
            commit,
            dropped: Vec::new(),
            referenced_softly: Vec::new(),
        }
    }

    /// A removal that found `path` absent and removed nothing.
    pub(crate) fn absent(path: LogicalPath) -> Self {
        Self {
            absent: vec![path],
            ..Self::new(Vec::new(), None)
        }
    }
}
