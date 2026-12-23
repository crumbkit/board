//! Reading a foreign ref's target where its URI points, as that board
//! reads it now, and naming the target as this board does.

use std::path::{Path, PathBuf};

use board_model::{
    BoardUri, Code, ForeignRecord, Location, LogicalPath, Object, ObjectId, RefusalCode,
    URI_SCHEME, github_remote,
};
use board_tree::ResolveError;
use serde_json::Value;

use super::{Foreign, kept};
use crate::board::Board;
use crate::known::KnownBoards;
use crate::query::{INNER_QUERY_TIME, retried};
use crate::read::{ReadError, read_at};
use crate::starlark::MOUNTS;

/// A target now, against the blob its foreign ref keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    /// The target holds the blob the ref keeps.
    Same,
    /// The target holds another blob.
    Changed,
    /// Its board was read and nothing is at the path, as after a move.
    Missing,
    /// No board read is the one the URI names, two are, or the target
    /// could not be read.
    Unreachable,
}

impl TargetState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Changed => "changed",
            Self::Missing => "missing",
            Self::Unreachable => "unreachable",
        }
    }
}

/// What reading a foreign ref's target found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub state: TargetState,
    /// The target's path as this board names it, when this board reaches
    /// the target's board: itself, or a board it mounts.
    pub at: Option<LogicalPath>,
    /// The target's blob now, when it has one.
    pub now: Option<ObjectId>,
    /// Board's code for why the target is unreachable.
    pub why: Option<Code>,
}

/// Where a URI's target is read: through this board, or in another board
/// whose root is given.
enum Place {
    Here(LogicalPath),
    There(PathBuf, LogicalPath),
}

impl Foreign<'_> {
    /// The state of `record`'s target, read where its URI points: through
    /// this board when the URI names it, a mount's pinned commit included,
    /// or else in the board the known boards, this board or its mounts
    /// have with that id or origin, as that board reads it.
    pub fn read(&mut self, record: &ForeignRecord) -> Reading {
        let unreachable = |at, why| Reading {
            state: TargetState::Unreachable,
            at,
            now: None,
            why: Some(why),
        };
        let (at, found) = match self.place(record.target()) {
            Err(why) => return unreachable(None, why),
            Ok(Place::Here(path)) => {
                let found = blob(self.board.locate(&path));
                (Some(path), found)
            }
            Ok(Place::There(root, path)) => {
                let at = self.mounted_at(&root, &path);
                let found = match self.opened(&root) {
                    Ok(board) => blob(board.locate(&path)),
                    Err(code) => Err(code),
                };
                (at, found)
            }
        };
        match found {
            Err(why) => unreachable(at, why),
            Ok(None) => Reading {
                state: TargetState::Missing,
                at,
                now: None,
                why: None,
            },
            Ok(Some(now)) => Reading {
                state: if now == record.blob() {
                    TargetState::Same
                } else {
                    TargetState::Changed
                },
                at,
                now: Some(now),
                why: None,
            },
        }
    }

    /// The reading of `value`'s target when it is a foreign ref.
    pub fn of_value(&mut self, value: &Value) -> Option<Reading> {
        let record = ForeignRecord::from_value(value).ok()?;
        Some(self.read(&record))
    }

    /// The reading of the record at `location` when it is a foreign ref:
    /// a file at `foreign/<name>.json` in its tree's root.
    pub fn at_location(&mut self, location: &Location) -> Option<Reading> {
        let name = location.path.strip_prefix("foreign/")?;
        let candidate = matches!(location.object, Object::Blob(_))
            && std::path::Path::new(name)
                .extension()
                .is_some_and(|extension| extension == "json")
            && !name.contains('/');
        if !candidate {
            return None;
        }
        // A reference made in a mount resolves in that mount's board, so
        // the location may name no path in this board: read it where it is.
        let shown = (location.display_path()).unwrap_or_else(LogicalPath::root);
        let mut view = self.board.working_view().ok()?;
        let types = self.board.types_of(&location.board);
        let report = read_at(&mut view, (location.clone(), &types), &shown, true).ok()?;
        self.of_value(&report.record.ok()?)
    }

    fn place(&mut self, uri: &BoardUri) -> Result<Place, Code> {
        if let Some(id) = self.board.board_id()
            && let Some(path) = uri.path_in(id)
        {
            return Ok(Place::Here(path));
        }
        if uri.board_id().is_none()
            && let Some(remote) = self.board.repository().remote()
            && let Some(path) = after(uri.as_str(), &remote)
        {
            return Ok(Place::Here(path));
        }
        let (root, path) = self.resolve(uri)?;
        let here = self.board.repository().path().to_path_buf();
        let board = self.opened(&root)?;
        if board.repository().path() == here {
            return Ok(Place::Here(path));
        }
        Ok(Place::There(root, path))
    }

    /// The root of the board `uri` names and the path in it, by a start
    /// another URI resolved already, or else by the known boards.
    fn resolve(&mut self, uri: &BoardUri) -> Result<(PathBuf, LogicalPath), Code> {
        let text = uri.as_str();
        let cached = (self.resolved.iter())
            .filter(|(start, _)| {
                text.strip_prefix(start.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
            .max_by_key(|(start, _)| start.len());
        if let Some((start, root)) = cached
            && let Ok(path) = text[start.len()..].parse()
        {
            return Ok((root.clone(), path));
        }
        let fallback = KnownBoards::default();
        let known = self.known.unwrap_or(&fallback);
        let home = self.board.repositories().home();
        let start = Some(self.board.repository().path());
        let opening = (home, self.board.built_in);
        let (root, path) = (known.by_uri_from(text, opening, start, self.cache)).map_err(
            |refusal| match refusal.code {
                RefusalCode::Board(code) => code,
                RefusalCode::Plugin(_) => Code::UriNotFound,
            },
        )?;
        if let Some(start) = text.strip_suffix(path.as_str()) {
            self.resolved.push((start.to_owned(), root.clone()));
        }
        Ok((root, path))
    }

    /// The board at `root`, opened once.
    fn opened(&mut self, root: &Path) -> Result<&Board, Code> {
        let (home, built_in) = (self.board.repositories().home(), self.board.built_in);
        let opened = (self.opened.entry(root.to_path_buf())).or_insert_with(|| {
            crate::known::open_built(root, home, built_in).map_err(|e| e.code())
        });
        opened.as_ref().map_err(|code| *code)
    }

    /// `path` in the board at `root` as this board names it, when this
    /// board mounts that board's repository.
    fn mounted_at(&mut self, root: &Path, path: &LogicalPath) -> Option<LogicalPath> {
        let repository = self.opened(root).ok()?.repository().path().to_path_buf();
        let mounts = match &self.mounts {
            Some(mounts) => mounts,
            None => self.mounts.insert(self.read_mounts()),
        };
        let (mount, _) = mounts.iter().find(|(_, held)| *held == repository)?;
        mount.beneath(path).ok()
    }

    /// Each mount of the board, by its logical path, with the repository
    /// it mounts. A mount that cannot be read is left out.
    fn read_mounts(&self) -> Vec<(LogicalPath, PathBuf)> {
        let rows = retried(|| {
            let (view, memory) = self.board.decided(self.cache)?;
            (self.board).run_within(&view, memory, MOUNTS, usize::MAX, None, INNER_QUERY_TIME)
        })
        .map_or_default(|report| report.rows);
        (rows.iter())
            .filter_map(|row| row.first()?.as_str()?.parse::<LogicalPath>().ok())
            .filter_map(|mount| {
                let location = self.board.locate(&mount).ok()?;
                Some((mount, location.board.repository))
            })
            .collect()
    }
}

/// The path after `remote` in `uri`, when `uri` names the board whose
/// origin's stored form is `remote`. A GitHub remote matches in any case,
/// as the known boards match it.
fn after(uri: &str, remote: &str) -> Option<LogicalPath> {
    let rest = uri.strip_prefix(URI_SCHEME)?;
    let head = rest.get(..remote.len())?;
    let same = if github_remote(remote).is_some() {
        head.eq_ignore_ascii_case(remote)
    } else {
        head == remote
    };
    let tail = &rest[remote.len()..];
    (same && tail.starts_with('/'))
        .then(|| tail.parse().ok())
        .flatten()
}

/// The blob a foreign ref keeps at a location found, none when the board
/// was read and nothing is there or a folder is, or the code when it could
/// not be read.
fn blob(found: Result<Location, ReadError>) -> Result<Option<ObjectId>, Code> {
    match found {
        Ok(location) => Ok(kept(&location)),
        Err(
            ReadError::Resolve {
                source: ResolveError::NotFound { .. } | ResolveError::Dangling { .. },
            }
            | ReadError::ByFile { .. },
        ) => Ok(None),
        Err(error) => Err(error.code()),
    }
}
