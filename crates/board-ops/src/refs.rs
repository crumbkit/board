//! `board refs`: the references a record makes and the records that make
//! references to it (docs/architecture/index.md). Both come from what a
//! snapshot decides, so each reference is resolved once, as the tree is now,
//! and one snapshot answers every path a run asks about.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use board_index::Fallback;
use board_model::{Code, Location, LogicalPath, Object, Refusal, RefusalCode, Source};
use board_tree::{GitError, ResolveError, Resolver, Status};
use serde_json::Value;

use crate::board::Board;
use crate::check::CheckError;
use crate::read::{ReadError, display, join, read_at};
use crate::snapshot::{Need, Referenced, Snapshot};

mod lookup;
pub(crate) use lookup::Lookup;

/// One reference the record or Markdown file makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    /// Where it is in the record, as a JSON pointer, or a Markdown link's
    /// destination as written.
    pub pointer: String,
    /// Whether it is a Markdown link.
    pub link: bool,
    pub target: LogicalPath,
    /// Where it resolved, or `None` when it dangles.
    pub location: Option<Location>,
    pub status: Status,
    /// What the target holds at the fields the run asked for. `None` when
    /// the run asked for none, when the reference resolves to nothing, and
    /// past the run's limit.
    pub fields: Option<Fielded>,
    /// The state of the target's own target, when the target is a foreign
    /// ref and the run asked for it ([`crate::foreign::Foreign::mark`]).
    pub foreign: Option<crate::foreign::Reading>,
}

/// One record or Markdown file that makes references to the object,
/// however it names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    pub source: Source,
    pub path: String,
    pub logical: Option<LogicalPath>,
    /// The JSON pointers in that record, or the destinations of that
    /// file's links, whose references reach the object.
    pub pointers: Vec<String>,
}

/// Where a path that names nothing yet would be, beneath the deepest
/// ancestor that resolves: the physical path a file there would have, by
/// put's resolution. Put may still refuse it, for instance through a mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The segments past the ancestor.
    pub segments: Vec<String>,
    /// The physical path, in the ancestor's board.
    pub path: String,
    pub display: LogicalPath,
}

/// References from and to the object at one path. For a path that names
/// nothing, with [`Absent::Locate`], `location` and `display` are the
/// deepest ancestor's, and there are no references.
#[derive(Clone, Debug, PartialEq)]
pub struct RefsReport {
    pub location: Location,
    pub display: LogicalPath,
    pub from: Vec<Outgoing>,
    pub to: Vec<Incoming>,
    pub memory: Option<Fallback>,
    pub missing: Option<Missing>,
}

/// What `refs` answers for a path that names nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    /// Refuse it, as `board::path::not_found`.
    Refuse,
    /// Report its deepest ancestor that resolves and, in `missing`, the
    /// physical path a file there would have by put's resolution. A path
    /// ending `.json` whose stem names something is still not found, since
    /// it names that entry by its file.
    Locate,
}

/// Where one asked path leads: an object, or nothing yet.
enum Found {
    At(Location),
    Missing(RefsReport),
}

/// What a reference's target holds at the pointers a run asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Fielded {
    /// Each pointer asked, in order, with the target record's value there,
    /// or `None` where the record has nothing. `None` as a whole when the
    /// target is not a record that could be read.
    pub values: Option<Vec<(String, Option<Value>)>>,
    /// Why the target could not be read, or the code check gives it.
    pub code: Option<Code>,
}

/// A run's state as it answers each path in turn.
struct Answering<'a> {
    board: &'a Board,
    view: Resolver<'a, 'static>,
    absent: Absent,
    fields: &'a [String],
    limit: usize,
    cache: Option<&'a Path>,
    snapshot: Option<Snapshot>,
    /// Where each object's references sit in `snapshot`, built when the
    /// first path that resolves is answered.
    lookup: Option<Lookup>,
}

impl Board {
    /// Each of `paths`, answered in order as the iterator is advanced: the
    /// references the object there makes and those that reach it, or why
    /// there is no answer. Two references reach it when they resolve to its
    /// identity, its board and physical path, whatever path they name. Every
    /// path resolves in one snapshot of the working tree, and the board is
    /// checked once, against the index kept under `cache`, when the first
    /// path that resolves needs it. A check that cannot run is
    /// [`RefsError::Check`] for that path, which every path after it needs
    /// too. For each of the first `limit` references a path makes that
    /// resolve, the target's values at each of `fields`, JSON pointers, are
    /// read as the answer is made. The outer error is a snapshot that cannot
    /// be taken.
    pub fn refs<'a>(
        &'a self,
        paths: &'a [LogicalPath],
        absent: Absent,
        fields: &'a [String],
        limit: Option<usize>,
        cache: Option<&'a Path>,
    ) -> Result<impl Iterator<Item = Result<RefsReport, RefsError>> + 'a, RefsError> {
        let mut answering = self.answering(absent, fields, limit, cache, None)?;
        Ok(paths.iter().map(move |path| answering.answer(path)))
    }

    /// Each of `paths` answered as [`Board::refs`] answers it, resolved in
    /// `view` and through `kept` when it holds a snapshot and the Lookup
    /// built from it, and the snapshot and Lookup the answers used, if any,
    /// so a caller can answer through them again without building the
    /// Lookup again.
    pub(crate) fn refs_kept<'a>(
        &'a self,
        view: Resolver<'a, 'static>,
        (paths, absent, fields): (&[LogicalPath], Absent, &'a [String]),
        cache: Option<&'a Path>,
        kept: Option<(Snapshot, Lookup)>,
    ) -> RefsKept<'a> {
        let (snapshot, lookup) = kept.unzip();
        let mut answering = self.answering_in(view, absent, fields, None, cache, snapshot);
        answering.lookup = lookup;
        let answers = paths.iter().map(|path| answering.answer(path)).collect();
        let kept = answering.snapshot.zip(answering.lookup);
        (answers, kept, answering.view)
    }

    /// Each reference that reaches each of `targets`, matched by identity
    /// as `refs` matches the records in `to`, so one through a link or a
    /// mount counts too. A target marked as a pointer is a link or mount
    /// record, which a reference through it never reaches, so each
    /// reference whose resolution followed it, directly or through other
    /// links, counts as well; one that dangles followed nothing and does
    /// not. One snapshot, checked against the index under `cache`, answers
    /// every target.
    pub(crate) fn reaching(
        &self,
        targets: &[(&Location, bool)],
        cache: Option<&Path>,
    ) -> Result<Vec<Vec<Referenced>>, RefsError> {
        let index = self.index(cache).map_err(CheckError::from)?;
        let snapshot = self.snapshot(index, None, Need::Refs)?;
        let lookup = self.lookup(&snapshot);
        let reaching = |(target, pointer): &(&Location, bool)| {
            let (source, physical) = (&target.board.source, target.path.as_str());
            let mut found: BTreeSet<usize> = lookup.to(source, physical).iter().copied().collect();
            if *pointer {
                found.extend(lookup.through(&snapshot, source, physical));
            }
            (found.into_iter())
                .map(|n| snapshot.references[n].clone())
                .collect()
        };
        Ok(targets.iter().map(reaching).collect())
    }

    /// Where each object's references sit in `snapshot`, counted as
    /// `refs.lookup` in the trace.
    fn lookup(&self, snapshot: &Snapshot) -> Lookup {
        self.trace.borrow_mut().count("refs.lookup", 1);
        Lookup::new(snapshot)
    }

    fn answering<'a>(
        &'a self,
        absent: Absent,
        fields: &'a [String],
        limit: Option<usize>,
        cache: Option<&'a Path>,
        snapshot: Option<Snapshot>,
    ) -> Result<Answering<'a>, RefsError> {
        let view = self
            .repositories()
            .snapshot()
            .map_err(|source| refused(ResolveError::Git(source)))?;
        Ok(self.answering_in(view, absent, fields, limit, cache, snapshot))
    }

    fn answering_in<'a>(
        &'a self,
        view: Resolver<'a, 'static>,
        absent: Absent,
        fields: &'a [String],
        limit: Option<usize>,
        cache: Option<&'a Path>,
        snapshot: Option<Snapshot>,
    ) -> Answering<'a> {
        Answering {
            board: self,
            view,
            absent,
            fields,
            limit: limit.unwrap_or(usize::MAX),
            cache,
            snapshot,
            lookup: None,
        }
    }
}

/// Each path's answer, the snapshot they used with its Lookup, and the
/// view of the working tree they resolved in.
pub(crate) type RefsKept<'a> = (
    Vec<Result<RefsReport, RefsError>>,
    Option<(Snapshot, Lookup)>,
    Resolver<'a, 'static>,
);

impl Answering<'_> {
    fn answer(&mut self, path: &LogicalPath) -> Result<RefsReport, RefsError> {
        let location = match self.found(path)? {
            Found::At(location) => location,
            Found::Missing(report) => return Ok(report),
        };
        let snapshot = if let Some(snapshot) = self.snapshot.take() {
            snapshot
        } else {
            let index = self.board.index(self.cache).map_err(CheckError::from)?;
            self.board.snapshot(index, None, Need::Refs)?
        };
        let lookup = (self.lookup.take()).unwrap_or_else(|| self.board.lookup(&snapshot));
        let mut report = answer(&snapshot, &lookup, location, path);
        if !self.fields.is_empty() {
            for outgoing in report.from.iter_mut().take(self.limit) {
                if let Some(location) = &outgoing.location {
                    let fielded = self.fielded(&snapshot, &lookup, location, &outgoing.target);
                    outgoing.fields = Some(fielded);
                }
            }
        }
        self.snapshot = Some(snapshot);
        self.lookup = Some(lookup);
        Ok(report)
    }

    /// Where `path` leads or, when `absent` says to locate it, where a file
    /// there would be.
    fn found(&mut self, path: &LogicalPath) -> Result<Found, RefsError> {
        let (found, beside) = match self.board.locate_in(&mut self.view, path) {
            Ok(location) => return Ok(Found::At(location)),
            Err(ReadError::Resolve {
                source:
                    ResolveError::NotFound {
                        ancestor, beside, ..
                    },
            }) if self.absent == Absent::Locate => (ancestor, beside),
            Err(source) => return Err(RefsError::Read { source }),
        };
        let not_found = || {
            refused(ResolveError::NotFound {
                path: path.clone(),
                ancestor: found.clone(),
                beside: beside.clone(),
            })
        };
        let ancestor = self.view.ancestor(path).map_err(refused)?;
        let physical = ancestor.path().ok_or_else(not_found)?;
        let display = display(&ancestor.location, path);
        let named = ancestor
            .rest
            .iter()
            .try_fold(display.clone(), |parent, segment| join(&parent, segment))
            .ok_or_else(not_found)?;
        Ok(Found::Missing(RefsReport {
            missing: Some(Missing {
                display: named,
                segments: ancestor.rest,
                path: physical,
            }),
            location: ancestor.location,
            display,
            from: Vec::new(),
            to: Vec::new(),
            memory: None,
        }))
    }

    /// What the record at `location`, which `target` resolved to, holds at
    /// the run's fields, with the code `snapshot` gives it. It reads only
    /// the blob the walk listed, or the kept decision holds for a source
    /// not walked, and `snapshot` decided that code for: a file that
    /// resolved or reads as another blob changed after the walk, and is
    /// `refs::target_changed`, counted as `target_changed` in the trace, as
    /// is a target whose kept row cannot be read or another process pruned.
    fn fielded(
        &mut self,
        snapshot: &Snapshot,
        lookup: &Lookup,
        location: &Location,
        target: &LogicalPath,
    ) -> Fielded {
        let (source, physical) = (&location.board.source, location.path.as_str());
        let degraded = lookup.degraded(snapshot, source, physical);
        let walked = (lookup.walked(snapshot, source, physical))
            .map(|entry| entry.blob)
            .or_else(|| {
                let (_, key, _) = (snapshot.kept.iter())
                    .find(|(source, _, _)| *source == location.board.source)?;
                let kept = snapshot.decided.kept_blob(key, &location.path);
                kept.ok().flatten()
            });
        let changed = || {
            self.board.trace.borrow_mut().count("target_changed", 1);
            Code::RefsTargetChanged
        };
        let record = match location.object {
            Object::Blob(blob) if walked != Some(Some(blob)) => Err(changed()),
            _ => {
                let types = self.board.types_for(location);
                let read = (location.clone(), &*types);
                read_at(&mut self.view, read, target, false)
            }
            .map_err(|error| match error {
                ReadError::Git {
                    source: GitError::Changed { .. },
                } => changed(),
                error => error.code(),
            }),
        }
        .and_then(|report| {
            report.record.map_err(|refusal| match refusal.code {
                RefusalCode::Board(code) => code,
                RefusalCode::Plugin(_) => Code::RecordNotARecord,
            })
        });
        match record {
            Ok(record) => Fielded {
                values: Some(
                    (self.fields.iter())
                        .map(|field| (field.clone(), record.pointer(field).cloned()))
                        .collect(),
                ),
                code: degraded,
            },
            Err(code) => Fielded {
                values: None,
                code: Some(code),
            },
        }
    }
}

/// The references from and to the object at `location`, which `path`
/// resolved to, as `snapshot` decided them and `lookup` finds them.
fn answer(
    snapshot: &Snapshot,
    lookup: &Lookup,
    location: Location,
    path: &LogicalPath,
) -> RefsReport {
    let (source, physical) = (&location.board.source, location.path.as_str());
    let from = (lookup.from(source, physical).iter())
        .map(|n| &snapshot.references[*n])
        .map(|referenced| Outgoing {
            pointer: referenced.reached.pointer.clone(),
            link: referenced.reached.link,
            target: referenced.reached.target.clone(),
            location: referenced.reached.location.clone(),
            status: referenced.reached.code.map_or(Status::Ok, Status::Degraded),
            fields: None,
            foreign: None,
        })
        .collect();
    let mut to: BTreeMap<(String, String), Incoming> = BTreeMap::new();
    for n in lookup.to(source, physical) {
        let referenced = &snapshot.references[*n];
        let Referenced {
            source,
            path,
            logical,
            reached,
        } = referenced;
        to.entry((board_index::source_name(source), path.clone()))
            .or_insert_with(|| Incoming {
                source: source.clone(),
                path: path.clone(),
                logical: logical.clone(),
                pointers: Vec::new(),
            })
            .pointers
            .push(reached.pointer.clone());
    }
    RefsReport {
        display: display(&location, path),
        location,
        from,
        to: to.into_values().collect(),
        memory: snapshot.report.memory,
        missing: None,
    }
}

pub(crate) fn refused(source: ResolveError) -> RefsError {
    RefsError::Read {
        source: ReadError::Resolve { source },
    }
}

/// A `refs` that could not run.
#[derive(Debug, thiserror::Error)]
pub enum RefsError {
    #[error(transparent)]
    Read { source: ReadError },
    #[error(transparent)]
    Check {
        #[from]
        source: CheckError,
    },
}

impl RefsError {
    pub fn code(&self) -> Code {
        match self {
            Self::Read { source } => source.code(),
            Self::Check { source } => source.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Read { source } => source.refusal("refs"),
            Self::Check { source } => source.refusal(),
        }
    }
}

#[cfg(test)]
mod tests;
