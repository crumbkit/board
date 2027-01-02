//! Listing and clearing `board/conflict/v1` receipts under `/conflicts/`
//! (docs/architecture/writes/merging/conflicts.md).

use std::collections::HashSet;
use std::time::Duration;

use board_model::command::word;
use board_model::{
    BINARY_NAME, CONFLICT_TYPE, Code, Conflict, Fields, LogicalPath, Object, ObjectId, Refusal,
    is_json_file,
};
use board_tree::{ResolveError, Resolver, WriteError};

use crate::board::Board;
use crate::put::{Expect, PutError, Removal};
use crate::read::ReadError;

/// One `board/conflict/v1` receipt stored under `/conflicts/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedConflict {
    /// The conflict record's logical path, such as `/conflicts/<sha>`.
    pub record: LogicalPath,
    /// The parsed conflict record.
    pub conflict: Conflict,
    /// The blob id of the conflict record file itself.
    pub blob: ObjectId,
}

/// Which conflict receipts `conflicts clear` removes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Specific conflict record paths, such as `/conflicts/<sha>`.
    Records(Vec<LogicalPath>),
    /// Every conflict receipt whose target `path` matches this path.
    Target(String),
    /// Every valid `board/conflict/v1` receipt under `/conflicts/`.
    All,
}

/// What `conflicts clear` removed, and the commit that removed them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    pub cleared: Vec<ListedConflict>,
    pub commit: Option<ObjectId>,
}

/// Why listing or clearing conflict receipts failed.
#[derive(Debug, thiserror::Error)]
pub enum ConflictError {
    #[error("{path} is not a board/conflict/v1 record")]
    NotConflict { path: LogicalPath },
    #[error(transparent)]
    Read(ReadError),
    #[error(transparent)]
    Put(PutError),
}

impl ConflictError {
    pub fn code(&self) -> Code {
        match self {
            Self::NotConflict { .. } => Code::RefWrongType,
            Self::Read(error) => error.code(),
            Self::Put(error) => error.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        let plain = || Refusal::new(self.code(), self, &Fields::default());
        match self {
            Self::NotConflict { path } => match word(path.as_str()) {
                Some(path) => plain().with_hint(format!(
                    "name a conflict record, such as one `board conflicts list` lists; `board get {path}` shows what is there"
                )),
                None => plain(),
            },
            Self::Read(error) => error.refusal("conflicts"),
            Self::Put(error) => error.refusal(),
        }
    }
}

impl Board {
    /// Lists every valid `board/conflict/v1` receipt under `/conflicts/`,
    /// optionally filtered to those targeting `target`, sorted by target path
    /// then record path. Non-conflict or malformed files are skipped.
    pub fn conflicts_list(
        &self,
        target: Option<&str>,
    ) -> Result<Vec<ListedConflict>, ConflictError> {
        let mut view = self.repositories().snapshot().map_err(|source| {
            ConflictError::Read(ReadError::Resolve {
                source: source.into(),
            })
        })?;
        self.scan_conflicts(&mut view, target)
    }

    /// Removes the conflict receipts selected by `selection` in one atomic
    /// commit through Board's normal write/commit path, expecting each file's
    /// blob as read under the board lock.
    pub fn conflicts_clear(
        &self,
        selection: &Selection,
        message: Option<&str>,
        wait: Duration,
    ) -> Result<Cleared, ConflictError> {
        let lock = self
            .repositories()
            .lock(wait)
            .map_err(|error| ConflictError::Put(error.into()))?;
        let mut view = self
            .repositories()
            .snapshot()
            .map_err(|source| ConflictError::Put(WriteError::from(source).into()))?;
        let matched = match selection {
            Selection::Records(paths) => self.read_conflict_records(&mut view, paths)?,
            Selection::Target(target) => self.scan_conflicts(&mut view, Some(target))?,
            Selection::All => self.scan_conflicts(&mut view, None)?,
        };
        if matched.is_empty() {
            return Ok(Cleared::default());
        }
        let mut removals: Vec<Removal> = Vec::with_capacity(matched.len());
        for item in &matched {
            let removal = self
                .prepare_removal(&lock, &mut view, &item.record, Expect::Blob(item.blob))
                .map_err(ConflictError::Put)?;
            removals.push(removal);
        }
        let default = default_clear_message(selection, &matched);
        let report = self
            .write_all(lock, &[], &removals, message.unwrap_or(&default))
            .map_err(|failure| ConflictError::Put(failure.one()))?;
        Ok(Cleared {
            cleared: matched,
            commit: report.commit,
        })
    }

    /// Scans `/conflicts/` in `view` for valid `board/conflict/v1` receipts.
    fn scan_conflicts(
        &self,
        view: &mut Resolver<'_, '_>,
        target: Option<&str>,
    ) -> Result<Vec<ListedConflict>, ConflictError> {
        let dir: LogicalPath = "/conflicts"
            .parse()
            .expect("/conflicts is a valid logical path");
        let location = match view.resolve(&dir) {
            Ok(location) => location,
            Err(ResolveError::NotFound { .. }) => return Ok(Vec::new()),
            Err(source) => return Err(ConflictError::Read(ReadError::Resolve { source })),
        };
        if location.object != Object::Directory {
            return Ok(Vec::new());
        }
        let names = self
            .repositories()
            .repository(&location.board)
            .map_err(|source| {
                ConflictError::Read(ReadError::Resolve {
                    source: source.into(),
                })
            })?
            .names(&location.board.source, &location.path)
            .map_err(|source| {
                ConflictError::Read(ReadError::Resolve {
                    source: source.into(),
                })
            })?;
        let mut listed = Vec::new();
        for name in names {
            if name.directory {
                continue;
            }
            let Ok(path) = format!("/conflicts/{}", name.segment).parse::<LogicalPath>() else {
                continue;
            };
            let Ok(item) = self.read_one_conflict(view, &path) else {
                continue;
            };
            if target.is_none_or(|filter| matches_target(&item.conflict.path, filter)) {
                listed.push(item);
            }
        }
        listed.sort_by(|a, b| {
            a.conflict
                .path
                .cmp(&b.conflict.path)
                .then_with(|| a.record.as_str().cmp(b.record.as_str()))
        });
        Ok(listed)
    }

    /// Reads each explicitly requested conflict record path, deduplicating
    /// repeated paths while preserving order.
    fn read_conflict_records(
        &self,
        view: &mut Resolver<'_, '_>,
        paths: &[LogicalPath],
    ) -> Result<Vec<ListedConflict>, ConflictError> {
        let mut seen = HashSet::new();
        let mut items = Vec::with_capacity(paths.len());
        for path in paths {
            let item = self.read_one_conflict(view, path)?;
            if seen.insert(item.record.clone()) {
                items.push(item);
            }
        }
        Ok(items)
    }

    /// Reads and validates one `board/conflict/v1` record at `path`.
    fn read_one_conflict(
        &self,
        view: &mut Resolver<'_, '_>,
        path: &LogicalPath,
    ) -> Result<ListedConflict, ConflictError> {
        let report = self.get_typed(view, path).map_err(ConflictError::Read)?;
        let not_conflict = || ConflictError::NotConflict {
            path: report.display.clone(),
        };
        let Object::Blob(blob) = report.location.object else {
            return Err(not_conflict());
        };
        let value = report.record.map_err(|_| not_conflict())?;
        if value.get("$type").and_then(|tag| tag.as_str()) != Some(CONFLICT_TYPE) {
            return Err(not_conflict());
        }
        let conflict = Conflict::from_value(&value).map_err(|_| not_conflict())?;
        Ok(ListedConflict {
            record: report.display,
            conflict,
            blob,
        })
    }
}

/// Whether a conflict receipt's target `conflict_path` (repo-relative, such
/// as `repos/notes-personal.json`) matches user filter `filter` (which may
/// omit `.json` or include a leading `/`).
fn matches_target(conflict_path: &str, filter: &str) -> bool {
    let bare = filter.trim_start_matches('/');
    if bare.is_empty() {
        return false;
    }
    conflict_path == bare || (!is_json_file(bare) && conflict_path == format!("{bare}.json"))
}

fn default_clear_message(selection: &Selection, matched: &[ListedConflict]) -> String {
    match selection {
        Selection::Records(_) if matched.len() == 1 => {
            format!("{BINARY_NAME} conflicts clear {}", matched[0].record)
        }
        Selection::Records(_) => {
            format!("{BINARY_NAME} conflicts clear ({} records)", matched.len())
        }
        Selection::Target(target) => format!("{BINARY_NAME} conflicts clear --path {target}"),
        Selection::All => format!("{BINARY_NAME} conflicts clear --all"),
    }
}
