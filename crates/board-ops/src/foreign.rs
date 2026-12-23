//! Foreign refs: the record at `/foreign/<slug>` that stands for a target
//! outside the tree of the record referring to it, and whether that target
//! changed since (docs/architecture/records/foreign.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use board_model::command::word;
use board_model::{
    BoardUri, Code, Fields, ForeignRecord, Location, LogicalPath, Object, ObjectId, PathError,
    Refusal, UriError, canonical_json, foreign_path,
};
use board_tree::ResolveError;
use board_types::BatchLine;
use serde_json::Value;

use crate::board::Board;
use crate::known::KnownBoards;
use crate::put::{Expect, PutError};
use crate::query::QueryError;
use crate::read::ReadError;

mod listing;
mod read;
pub use listing::{Listed, Seen};
pub use read::{Reading, TargetState};

/// Foreign refs made and read through one board. A target in another
/// board is found through `known`, then through the board and its mounts,
/// with their index in `cache`.
#[derive(Debug)]
pub struct Foreign<'a> {
    board: &'a Board,
    known: Option<&'a KnownBoards>,
    cache: Option<&'a Path>,
    /// Each other board opened to read a target, by its root, or the code
    /// it could not be opened with.
    opened: HashMap<PathBuf, Result<Board, Code>>,
    /// The start of each URI resolved to another board, before its path,
    /// with that board's root, so the next URI that starts the same way
    /// reads no known boards again.
    resolved: Vec<(String, PathBuf)>,
    /// Each mount of `board`, by its logical path, with the repository it
    /// mounts, read when first needed.
    mounts: Option<Vec<(LogicalPath, PathBuf)>>,
}

impl Board {
    /// Makes and reads foreign refs through this board.
    pub fn foreign<'a>(
        &'a self,
        known: Option<&'a KnownBoards>,
        cache: Option<&'a Path>,
    ) -> Foreign<'a> {
        Foreign {
            board: self,
            known,
            cache,
            opened: HashMap::new(),
            resolved: Vec::new(),
            mounts: None,
        }
    }
}

/// What a referring record stores for a target, and the foreign ref to
/// write so that it resolves.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// The path the referring record stores: a foreign ref's path in its
    /// own tree, or the target's path as that tree names it.
    pub path: LogicalPath,
    /// Whether `path` is a foreign ref's.
    pub foreign: bool,
    /// The foreign ref's path as the board names it, when `path` is one.
    pub at: Option<LogicalPath>,
    /// The foreign ref to write at `at`, when the tree does not hold it yet.
    pub write: Option<ForeignRecord>,
}

impl Planned {
    /// Whether the foreign ref is to be written.
    pub fn written(&self) -> bool {
        self.write.is_some()
    }

    /// The `put --batch` line that writes the foreign ref, expecting
    /// nothing at its path, when it is to be written.
    pub fn line(&self) -> Option<BatchLine<Value>> {
        let (at, record) = self.at.as_ref().zip(self.write.as_ref())?;
        Some(BatchLine::Record {
            path: at.to_string(),
            expect: Some("none".to_owned()),
            record: record.to_value(),
        })
    }
}

/// What `foreign add` stored and wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub planned: Planned,
    /// The commit that wrote the foreign ref, when one did.
    pub commit: Option<ObjectId>,
}

impl Foreign<'_> {
    /// What a record at `into` stores to name `target`, a path in this
    /// board, and the foreign ref, recorded at `seen`, that it needs. A record in a mount names a target outside that mount
    /// through a foreign ref in the mount's own tree; any other record
    /// names it by its path as the record's tree names it.
    pub fn plan(
        &mut self,
        target: &LogicalPath,
        into: &LogicalPath,
        seen: SystemTime,
    ) -> Result<Planned, ForeignError> {
        let location = (self.board.locate(target)).map_err(|error| refused(target, error))?;
        let Some(blob) = kept(&location) else {
            return Err(ForeignError::Folder {
                target: target.clone(),
                mount: location.mounts().pop(),
            });
        };
        let shown = location.display_path().unwrap_or_else(|| target.clone());
        let plain = |path| Planned {
            path,
            foreign: false,
            at: None,
            write: None,
        };
        let Some(tree) = self.tree_of(into)? else {
            return Ok(plain(shown));
        };
        if let Some(inside) = within(&shown, &tree) {
            return Ok(plain(inside));
        }
        let uri = self.uri(&shown)?;
        let stored = foreign_path(&uri).map_err(ForeignError::Path)?;
        let at = tree.beneath(&stored).map_err(ForeignError::Path)?;
        let held = match self.board.get(&at) {
            Err(error) if error.code() == Code::PathNotFound => None,
            Err(error) => return Err(ForeignError::Read(error)),
            Ok(report) => Some(report.record.ok()),
        };
        let write = match held {
            None => Some(ForeignRecord::new(uri, blob, seen)),
            Some(value) => {
                let found = value.and_then(|value| ForeignRecord::from_value(&value).ok());
                match found {
                    Some(found) if *found.target() == uri => None,
                    found => {
                        let found = found.map(|found| found.target().clone());
                        return Err(ForeignError::Taken {
                            path: at.clone(),
                            uri,
                            found,
                        });
                    }
                }
            }
        };
        Ok(Planned {
            path: stored,
            foreign: true,
            at: Some(at),
            write,
        })
    }

    /// [`Foreign::plan`], then the foreign ref written through put with
    /// `--expect none` when it is not there yet.
    pub fn add(
        &mut self,
        target: &LogicalPath,
        into: &LogicalPath,
        seen: SystemTime,
    ) -> Result<Added, ForeignError> {
        let planned = self.plan(target, into, seen)?;
        let commit = match planned.at.as_ref().zip(planned.write.as_ref()) {
            Some((at, record)) => {
                let bytes = canonical_json(&record.to_value());
                (self.board.put(at, Expect::Absent, bytes.as_bytes()))
                    .map_err(ForeignError::Put)?
                    .commit
            }
            None => None,
        };
        Ok(Added { planned, commit })
    }

    /// The deepest mount that holds `into`, or none when it is in the
    /// board's own tree.
    fn tree_of(&self, into: &LogicalPath) -> Result<Option<LogicalPath>, ForeignError> {
        let ancestor = (self.board.repositories().ancestor(into))
            .map_err(|source| ForeignError::Read(ReadError::Resolve { source }))?;
        Ok(ancestor.location.mounts().pop())
    }

    /// The URI of `path` in this board, which names the board by its id,
    /// or else by its origin.
    fn uri(&self, path: &LogicalPath) -> Result<BoardUri, ForeignError> {
        let made = if let Some(id) = self.board.board_id() {
            BoardUri::of_id(id, path)
        } else if let Some(remote) = self.board.repository().remote() {
            BoardUri::of_remote(&remote, path)
        } else {
            return Err(ForeignError::UnnamedBoard {
                target: path.clone(),
            });
        };
        made.map_err(ForeignError::Uri)
    }
}

/// The blob a foreign ref to `location` keeps: a file's own, or, for the
/// root of a mounted board, the blob of the mount's pointer record, which
/// changes when the mount is updated. Any other folder keeps none.
pub(crate) fn kept(location: &Location) -> Option<ObjectId> {
    if let Object::Blob(blob) = location.object {
        return Some(blob);
    }
    let pointer = location.pointers.last()?;
    let root = location.path.is_empty() && pointer.board != location.board;
    match pointer.object {
        Object::Blob(blob) if root => Some(blob),
        _ => None,
    }
}

/// `path` as the tree mounted at `tree` names it, when it is in that tree.
fn within(path: &LogicalPath, tree: &LogicalPath) -> Option<LogicalPath> {
    let rest = path.as_str().strip_prefix(tree.as_str())?;
    rest.starts_with('/').then(|| rest.parse().ok()).flatten()
}

/// Why a target could not be read: not there, or another read failure.
fn refused(target: &LogicalPath, error: ReadError) -> ForeignError {
    let absent = matches!(
        &error,
        ReadError::Resolve {
            source: ResolveError::NotFound { .. }
        } | ReadError::ByFile { .. }
    );
    if absent {
        let hint = error.refusal("foreign add").hint;
        ForeignError::NotFound {
            target: target.clone(),
            hint,
        }
    } else {
        ForeignError::Read(error)
    }
}

/// Why a foreign ref was not made or listed, or why no ref was marked
/// seen.
#[derive(Debug, thiserror::Error)]
pub enum ForeignError {
    #[error("the target {target} is not there")]
    NotFound {
        target: LogicalPath,
        hint: Option<String>,
    },
    #[error(
        "the target {target} is a folder; a foreign ref's target is a record, a file or a mounted repository such as /repos/<name>"
    )]
    Folder {
        target: LogicalPath,
        /// The deepest mount the folder is in, when it is in one.
        mount: Option<LogicalPath>,
    },
    #[error(
        "the board has no board id and its repository has no origin remote, so no URI names {target}"
    )]
    UnnamedBoard { target: LogicalPath },
    #[error("{path} holds a foreign ref to {}, not to {uri}", found.as_ref().map_or("something else".to_owned(), ToString::to_string))]
    Taken {
        path: LogicalPath,
        uri: BoardUri,
        found: Option<BoardUri>,
    },
    #[error("{path} is not a board/foreign/v1 record")]
    NotForeign { path: LogicalPath },
    #[error("the target of {path}, {target}, is {}, so there is no blob to record", state.as_str())]
    Unread {
        path: LogicalPath,
        target: BoardUri,
        state: TargetState,
        /// Board's code for why the target could not be read, or none when
        /// its board was read and nothing is there.
        why: Option<Code>,
    },
    #[error("the foreign ref's path is not a board path: {0}")]
    Path(PathError),
    #[error(transparent)]
    Uri(UriError),
    #[error(transparent)]
    Read(ReadError),
    #[error(transparent)]
    Put(PutError),
    #[error(transparent)]
    Query(QueryError),
}

impl ForeignError {
    pub fn code(&self) -> Code {
        match self {
            Self::NotFound { .. } => Code::ForeignNotFound,
            Self::Folder { .. } => Code::ForeignFolder,
            Self::UnnamedBoard { .. } => Code::ForeignUnnamedBoard,
            Self::Taken { .. } => Code::ForeignTaken,
            Self::NotForeign { .. } => Code::RefWrongType,
            Self::Unread { why, .. } => why.unwrap_or(Code::ForeignNotFound),
            Self::Path(error) => error.code(),
            Self::Uri(_) => Code::UriInvalid,
            Self::Read(error) => error.code(),
            Self::Put(error) => error.code(),
            Self::Query(error) => error.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        let plain = || Refusal::new(self.code(), self, &Fields::default());
        // A hint that names a command needs its path as one word; without one
        // the refusal keeps its code's hint.
        let hinted = |path: &LogicalPath, hint: &dyn Fn(&str) -> String| match word(path.as_str()) {
            Some(path) => plain().with_hint(hint(&path)),
            None => plain(),
        };
        match self {
            Self::NotFound {
                hint: Some(hint), ..
            } => plain().with_hint(hint.clone()),
            Self::Taken { path, .. } => hinted(path, &|path| {
                format!(
                    "look at the record with `board get {path}`; if it is not needed, remove it with `board rm {path}` and run foreign add again"
                )
            }),
            Self::Folder { target, mount } => hinted(target, &|target| {
                let repository =
                    (mount.as_ref()).map_or_default(|mount| format!(", or the repository {mount}"));
                format!(
                    "name a record or a file inside the folder{repository}; `board ls {target}` lists it"
                )
            }),
            Self::NotForeign { path } => hinted(path, &|path| {
                format!(
                    "name a foreign ref, such as one `board foreign list` lists; `board get {path}` shows what is there"
                )
            }),
            Self::Unread { path, .. } => hinted(path, &|path| {
                format!(
                    "fix the target, or add a foreign ref to where it is now with `board foreign add`, then mark the others seen again; `board get {path}` shows the ref"
                )
            }),
            Self::Read(error) => error.refusal("foreign"),
            Self::Put(error) => error.refusal(),
            Self::Query(error) => error.refusal(),
            _ => plain(),
        }
    }
}

#[cfg(test)]
mod tests;
