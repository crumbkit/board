//! What a put wrote and removed, and the commit it made.

use board_model::{Code, Location, LogicalPath, ObjectId};

use super::{Credential, Mended, Named};
use crate::check::Detail;
use crate::verdict::Admitted;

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
    /// What a command-line put filled and dropped in each record it wrote
    /// that it changed, in the order written.
    pub mended: Vec<Mended>,
    /// Each path rm removed that only a change's `surfaced` list or a
    /// Markdown link still names, with those referrers, which rm warns of.
    pub referenced_softly: Vec<Named>,
    /// The credentials the owner approved this write storing, each of
    /// which autosync refuses to push until its fingerprint is listed.
    pub allowed: Vec<Credential>,
    /// The ask record of each approved credential this write stored that
    /// Board could not remove from the personal board afterwards.
    pub kept_asks: Vec<LogicalPath>,
}

impl PutReport {
    /// What a put wrote, and its commit.
    pub(crate) const fn new(writes: Vec<Written>, commit: Option<ObjectId>) -> Self {
        Self {
            writes,
            removed: Vec::new(),
            absent: Vec::new(),
            commit,
            mended: Vec::new(),
            referenced_softly: Vec::new(),
            allowed: Vec::new(),
            kept_asks: Vec::new(),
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

impl Credential {
    /// Each of `found`, a write's findings by prepared file, as the put
    /// report lists it once `commit` stores it.
    pub(crate) fn stored(found: Vec<(usize, Self)>, commit: Option<ObjectId>) -> Vec<Self> {
        (found.into_iter())
            .map(|(_, found)| Self { commit, ..found })
            .collect()
    }
}

/// The `repo` of `admitted` when it is a mount under a directory the system
/// empties. It names the usual places on Linux and macOS; a `TMPDIR`
/// elsewhere, or a relative `repo`, is missed, which costs only the warning.
pub(super) fn temporary_repo(admitted: &Admitted) -> Option<String> {
    const TEMPORARY: [&str; 6] = [
        "/tmp",
        "/private/tmp",
        "/var/tmp",
        "/private/var/tmp",
        "/var/folders",
        "/private/var/folders",
    ];
    let repo = admitted.value.get("repo")?.as_str()?;
    let path = std::path::Path::new(repo);
    (admitted.pointer && TEMPORARY.iter().any(|root| path.starts_with(root)))
        .then(|| repo.to_owned())
}
