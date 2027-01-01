//! `board check`: every entry of the working tree, parsed and validated, with
//! its references and pointers followed (docs/architecture.md, Records;
//! docs/architecture/paths.md; docs/architecture/index.md), as a snapshot
//! decides it.

use std::path::Path;

use board_index::{Fallback, IndexError, KeptRow};
use board_model::{
    Change, Code, Fields, Kind, Location, LogicalPath, MAX_PATH_BYTES, RecordType, Refusal, Source,
};
use board_tree::{ResolveError, Status};
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::index::{RefreshError, Refreshed};
use crate::snapshot::Need;

/// One entry as `check` reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// The working tree, or the mounted commit the entry is in.
    pub source: Source,
    /// The path inside its source.
    pub path: String,
    /// The display path from the root board.
    pub logical: Option<LogicalPath>,
    pub kind: Kind,
    pub status: Status,
    /// Where a degraded entry fails and why, when Board knows.
    pub detail: Option<Detail>,
    pub change: Change,
    /// The schema file of a record whose schema is missing, cannot be read
    /// or does not compile, from its source's root.
    pub schema: Option<String>,
}

impl Checked {
    /// What to try next for a degraded entry, filled in with the path at
    /// fault and, when that is in a mounted board, the board's mount point.
    pub fn hint(&self) -> Option<String> {
        let Status::Degraded(code) = self.status else {
            return None;
        };
        let detail = self.detail.as_ref();
        let fields = Fields {
            path: detail
                .and_then(|detail| detail.at.clone())
                .or_else(|| self.logical.clone()),
            pointer: detail.and_then(|detail| detail.pointer.clone()),
            schema: self.schema.clone(),
            target: detail.and_then(|detail| detail.target.clone()),
            ..Fields::default()
        };
        Some(match detail.and_then(|detail| detail.mount.as_ref()) {
            Some(mount) => code.hint_in_mount(&fields, mount),
            None => code.hint(&fields),
        })
    }
}

/// Where an entry fails, as a JSON pointer when it is a field, why, as a
/// predicate about the entry, and how many failures of that kind the entry
/// has, of which this is the first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    pub pointer: Option<String>,
    pub reason: String,
    pub failures: u64,
    /// The path at fault, from the root, when it is not the entry's own:
    /// the link or mount a pointer fails at.
    pub at: Option<LogicalPath>,
    /// The mount point of the mounted board that holds the file at fault,
    /// which Board cannot write; `None` when the root board holds it.
    pub mount: Option<LogicalPath>,
    /// The text of a symlink that leads to no file, or the path a misfit binding names.
    pub target: Option<String>,
    /// Whether the entry fails on another code too; no report prints it.
    pub mixed: bool,
}

/// What the index keeps of a checked entry beyond its row.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKept {
    detail: Option<Detail>,
    schema: Option<String>,
}

/// The detail and named schema of `checked` as the index keeps them, or
/// `None` when it has neither.
pub(crate) fn to_kept(checked: &Checked) -> Option<String> {
    if checked.detail.is_none() && checked.schema.is_none() {
        return None;
    }
    let detail = checked.detail.clone();
    let schema = checked.schema.clone();
    let kept = serde_json::to_string(&RawKept { detail, schema });
    Some(kept.expect("strings, paths and an integer always serialize"))
}

/// The entry of `source` that a kept `row` holds.
pub(crate) fn from_kept(source: &Source, row: KeptRow) -> Result<Checked, IndexError> {
    let kept = match &row.detail {
        Some(text) => serde_json::from_str(text).map_err(|_| IndexError::Unreadable {
            path: row.path.clone(),
            logical: row.logical.clone(),
            column: "detail",
            value: text.clone(),
        })?,
        None => RawKept {
            detail: None,
            schema: None,
        },
    };
    Ok(Checked {
        source: source.clone(),
        path: row.path,
        logical: row.logical,
        kind: row.kind,
        status: row.code.map_or(Status::Ok, Status::Degraded),
        detail: kept.detail,
        change: row.change,
        schema: kept.schema,
    })
}

/// An entry's code, with its detail when Board knows one.
pub(crate) type Failure = (Code, Option<Detail>);

/// Why a mounted board's file is malformed when its path fits in its own
/// board but not from the root. The decider adds the mount it is in.
pub(crate) fn too_long() -> Detail {
    Detail {
        reason: format!("is over {MAX_PATH_BYTES} bytes as a path from the root"),
        failures: 1,
        ..Detail::default()
    }
}

/// The first failing reference of a record, and how many fail.
#[derive(Default)]
pub(crate) struct Tally {
    first: Option<(Code, Detail)>,
    failures: u64,
    mixed: bool,
}

impl Tally {
    /// Counts the reference at `pointer` when it fails, and keeps the first
    /// failure as a predicate that names the pointer, as a schema failure's
    /// does. A failure Board is sure of replaces a kept
    /// `board::ref::unreadable`, which only says a target could not be read.
    pub(crate) fn add(&mut self, pointer: &str, failure: Option<&Failed>) {
        let Some(Failed { code, reason, at }) = failure else {
            return;
        };
        self.failures += 1;
        self.mixed |= (self.first.as_ref()).is_some_and(|(kept, _)| kept != code);
        let surer = *code != Code::RefUnreadable;
        if (self.first.as_ref()).is_some_and(|(kept, _)| *kept == Code::RefUnreadable && surer) {
            self.first = None;
        }
        self.first.get_or_insert_with(|| {
            let detail = Detail {
                pointer: Some(pointer.to_owned()),
                reason: format!("holds a reference at {pointer:?}: {reason}"),
                at: at.clone(),
                ..Detail::default()
            };
            (*code, detail)
        });
    }

    pub(crate) fn first(self) -> Option<(Code, Detail)> {
        let (code, mut detail) = self.first?;
        (detail.failures, detail.mixed) = (self.failures, self.mixed);
        Some((code, detail))
    }
}

/// The code of a reference that `error` stopped: `board::ref::dangling`
/// when Board read where the target would be and found nothing there, and
/// `board::ref::unreadable` when a mounted repository or commit could not
/// be read, so Board does not know whether the target exists. Any other
/// error is a fault Board read, and dangles.
pub(crate) fn unfollowed(error: &ResolveError) -> Code {
    match error {
        ResolveError::Unreadable { .. }
        | ResolveError::RepoMissing { .. }
        | ResolveError::CommitMissing { .. }
        | ResolveError::Git(_) => Code::RefUnreadable,
        ResolveError::NotFound { .. }
        | ResolveError::Dangling { .. }
        | ResolveError::Shadowed { .. }
        | ResolveError::Submodule { .. }
        | ResolveError::InvalidPointer { .. }
        | ResolveError::Cycle { .. }
        | ResolveError::TooManyHops { .. }
        | ResolveError::Symlink { .. } => Code::RefDangling,
    }
}

/// Why a reference fails: its code, the reason, and, for a reference Board
/// could not read, the path it could not read, such as a mount whose
/// commit is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failed {
    pub(crate) code: Code,
    pub(crate) reason: String,
    pub(crate) at: Option<LogicalPath>,
}

impl Failed {
    pub(crate) fn new(code: Code, reason: String) -> Self {
        Self {
            code,
            reason,
            at: None,
        }
    }

    /// The failure of a reference that `error` stopped.
    pub(crate) fn unfollowed(error: &ResolveError) -> Self {
        let code = unfollowed(error);
        Self {
            code,
            reason: error.to_string(),
            at: (code == Code::RefUnreadable)
                .then(|| error.fields().path)
                .flatten(),
        }
    }
}

/// Where a reference led, and why it fails when it does.
pub(crate) type Followed = (Option<Location>, Option<Failed>);

/// Follows a reference to `target`, and says why it fails, if it does: it
/// leads nowhere; it is `local` and leads through a mount; or, when it
/// `accepts` only some record types, to anything else. `type_of` gives the
/// record type at a location.
pub(crate) fn follow<E>(
    target: &LogicalPath,
    (accepts, local): (Option<&[RecordType]>, bool),
    resolved: Result<Location, ResolveError>,
    type_of: impl FnOnce(&Location) -> Result<Option<RecordType>, E>,
) -> Result<Followed, E> {
    let location = match resolved {
        Err(error) => return Ok((None, Some(Failed::unfollowed(&error)))),
        Ok(location) => location,
    };
    if local && let Some(mount) = location.mount() {
        let reason = format!(
            "{target} is in the board mounted at {mount}, and this field names only files in \
             the record's own board"
        );
        return Ok((
            Some(location),
            Some(Failed::new(Code::RefThroughMount, reason)),
        ));
    }
    let failure = match accepts {
        Some(accepts) if !type_of(&location)?.is_some_and(|found| accepts.contains(&found)) => {
            let types: Vec<&str> = accepts.iter().map(RecordType::as_str).collect();
            let reason = format!("{target} is not a record of type {}", types.join(" or "));
            Some(Failed::new(Code::RefWrongType, reason))
        }
        _ => None,
    };
    Ok((Some(location), failure))
}

/// Every entry `check` looked at: the root's sorted by path, then each
/// mounted source's, by route. And why the index was in memory if it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckReport {
    pub entries: Vec<Checked>,
    pub memory: Option<Fallback>,
    /// The work the check did; `hashed` counts files hashed to resolve
    /// references and pointers too.
    pub work: Refreshed,
    /// Each enabled plugin's findings, and why each check that failed gave
    /// none, by plugin name.
    pub findings: Vec<Finding>,
    /// Each plugin whose check returned more than [`MAX_FINDINGS`], and how
    /// many it returned past them.
    pub dropped: Vec<(String, usize)>,
    /// One warning for each schema that an enabled installed plugin with a
    /// check ships and the board lacks or holds a different copy of, and one
    /// for each enabled built-in plugin with a check whose code the board
    /// holds its own copy of. `check` also warns for each enabled installed
    /// plugin with a check that it did not run and has no current findings of.
    pub warnings: Vec<String>,
    /// The physical path and code of each entry `leave_out` took out.
    pub left_out: Vec<(String, Code)>,
}

impl CheckReport {
    /// Whether any entry is degraded.
    pub fn degraded(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry.status, Status::Degraded(_)))
    }

    /// How many plugins' checks failed.
    pub fn plugins_failed(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.failed)
            .count()
    }

    /// Whether any entry is degraded or any finding is listed, which makes
    /// `check` fail.
    pub fn problems(&self) -> bool {
        self.degraded() || !self.findings.is_empty()
    }
}

impl Board {
    /// Checks the working tree against the index kept under `cache`, or one
    /// in memory when there is none.
    pub fn check(
        &self,
        scope: Option<&LogicalPath>,
        cache: Option<&Path>,
    ) -> Result<CheckReport, CheckError> {
        let index = self.index(cache)?;
        Ok(self.snapshot(index, scope, Need::Check)?.report)
    }
}

/// A pointer that does not resolve, for the reason `error` gives.
pub(crate) fn unresolved(error: &ResolveError) -> (Code, Detail) {
    let detail = Detail {
        reason: format!("does not resolve: {error}"),
        failures: 1,
        at: error.fields().path,
        ..Detail::default()
    };
    (error.code(), detail)
}

/// A check that could not run.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error(transparent)]
    Scope { source: ResolveError },
    #[error(transparent)]
    Refresh {
        #[from]
        source: RefreshError,
    },
    #[error(transparent)]
    Index {
        #[from]
        source: IndexError,
    },
}

impl CheckError {
    pub fn code(&self) -> Code {
        match self {
            Self::Scope { source } => source.code(),
            Self::Refresh { source } => source.code(),
            Self::Index { source } => source.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        let fields = match self {
            Self::Scope { source } => source.fields(),
            Self::Refresh { .. } | Self::Index { .. } => Fields::default(),
        };
        Refusal::new(self.code(), self, &fields)
    }
}

mod findings;
pub(crate) mod left_out;
mod plugins;
pub use findings::{Finding, MAX_FINDINGS};

#[cfg(test)]
mod tests;
