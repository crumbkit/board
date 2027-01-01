//! `board put --batch`: every line checked and every expect compared before
//! one commit that writes and removes, in this board or through one mount (docs/architecture.md,
//! Writes; docs/architecture/writes.md).

use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read};
use std::time::Duration;

use board_model::{
    BINARY_NAME, Code, Fields, Lined, LogicalPath, MAX_RECORD_BYTES, ObjectId, RecordType,
    parse_json,
};
use board_tree::{LOCK_WAIT, Lock, Resolver, Working, WriteError};
use board_types::BatchLine;
use serde_json::Value;

use super::new::{Draw, REDRAWS, drawn, folder_text, redrawing, taken, under};
use super::through::{Crossing, Sent};
use super::{Expect, Failure, Prepared, PutError, PutReport, Removal, Schemas, Unmatched};
use crate::board::Board;
use crate::guard::{Change, Shape};
use crate::types::TypeError;

/// The most lines one batch may hold.
pub const MAX_BATCH_LINES: usize = 10_000;

/// A batch line read with its number, or why it is refused.
pub(crate) type ReadLine = Result<(usize, Line), Lined>;

/// One batch line, read but not yet checked: `shown` is its path as the
/// caller gave it, and `path` where it is checked. `new` is the folder of a
/// line that `new` names.
#[derive(Clone)]
pub(crate) struct Line {
    path: LogicalPath,
    shown: LogicalPath,
    expect: Expect,
    content: Content,
    new: Option<LogicalPath>,
    /// Whether the line is refused where Board would write it and warn.
    strict: bool,
}

/// What a batch line writes: a record, or a file's bytes as given; or
/// that it removes the file.
#[derive(Clone)]
enum Content {
    Record(Vec<u8>),
    File(Vec<u8>),
    Remove(Unmatched),
}

/// What a checked line does: writes, removes, or finds its path absent.
enum Step {
    Write(Box<Prepared>),
    Remove(Removal),
    Absent(LogicalPath),
}

impl Step {
    /// The file in the working tree the step changes, if any.
    fn file(&self) -> Option<&str> {
        match self {
            Self::Write(prepared) => Some(&prepared.target.path),
            Self::Remove(removal) => Some(&removal.file),
            Self::Absent(_) => None,
        }
    }
}

/// A batch whose every line was checked: prepared, removed and found
/// absent in this board, with each line's number, the writes' first, or
/// leading through one mount, with the lines as the mounted board reads
/// them.
pub(crate) enum Checked {
    Here(Vec<Prepared>, Vec<Removal>, Vec<LogicalPath>, Vec<usize>),
    Through(Vec<Crossing>, Vec<ReadLine>),
}

impl Line {
    /// The type whose schema the line writes, when it is a record line at
    /// a schema's path.
    fn schema_type(&self) -> Option<RecordType> {
        let file = format!("{}.json", self.path.as_str().trim_start_matches('/'));
        match self.content {
            Content::Record(_) => RecordType::of_schema(&file),
            Content::File(_) | Content::Remove(_) => None,
        }
    }
}

impl Board {
    /// Reads JSON Lines of `{path, expect, record}`, `{path, expect, text}`,
    /// `{path, expect, remove: true}` or `{new, record}` from `input`, then
    /// takes the lock, waiting up to [`LOCK_WAIT`], checks every line and
    /// compares every expect, and writes and removes them only if none
    /// refuses, with one commit.
    pub fn put_batch(&self, input: &mut dyn BufRead) -> Result<PutReport, PutError> {
        self.put_batch_waiting(input, LOCK_WAIT)
    }

    /// [`Board::put_batch`], waiting up to `wait` for the lock, and for a
    /// mounted board's lock.
    pub fn put_batch_waiting(
        &self,
        input: &mut dyn BufRead,
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        self.put_batch_named(input, wait, &mut drawn())
    }

    /// [`Board::put_batch_waiting`], naming each `new` line with the names
    /// `draw` gives, and drawing again while only those names are taken.
    pub(crate) fn put_batch_named(
        &self,
        input: &mut dyn BufRead,
        wait: Duration,
        draw: Draw<'_>,
    ) -> Result<PutReport, PutError> {
        let lines = Self::read_lines(input)?;
        self.put_lines(lines, wait, draw)
    }

    /// Writes `values` in one commit as [`Board::put_batch`] does, without
    /// serialising each JSON value to text and parsing it back.
    pub(crate) fn put_batch_values(&self, values: &[Value]) -> Result<PutReport, PutError> {
        let lines = Self::read_values(values)?;
        self.put_lines(lines, LOCK_WAIT, &mut drawn())
    }

    /// Writes `lines` in one commit as [`Board::put_batch_named`] says.
    fn put_lines(
        &self,
        lines: Vec<ReadLine>,
        wait: Duration,
        draw: Draw<'_>,
    ) -> Result<PutReport, PutError> {
        if lines.is_empty() {
            return Ok(PutReport::new(Vec::new(), None));
        }
        if lines.iter().all(Result::is_err) {
            return Err(PutError::Batch {
                code: Code::PutInvalid,
                refusals: lines.into_iter().filter_map(Result::err).collect(),
            });
        }
        let new: HashMap<usize, LogicalPath> = (lines.iter().flatten())
            .filter_map(|(number, line)| Some((*number, line.new.clone()?)))
            .collect();
        if new.is_empty() {
            return self.write_lines(lines, wait);
        }
        let taken_only = |error: &PutError| match error {
            PutError::Batch { code, refusals } => {
                *code == Code::PutStale && refusals.iter().all(|line| new.contains_key(&line.line))
            }
            _ => false,
        };
        let put = || self.write_lines(named(&lines, &mut *draw)?, wait);
        // A new line found stale after the redraws is a taken name,
        // whatever the other lines did.
        match redrawing(put, taken_only) {
            Err(PutError::Batch { mut refusals, .. }) => {
                for refused in &mut refusals {
                    if let (Code::PutStale, Some(folder)) = (refused.code, new.get(&refused.line)) {
                        let error = taken(folder);
                        *refused = Lined::new(refused.line, error.code(), &error, error.fields());
                    }
                }
                let stale = refusals
                    .iter()
                    .all(|refused| refused.code == Code::PutStale);
                let code = if stale {
                    Code::PutStale
                } else {
                    Code::PutInvalid
                };
                Err(PutError::Batch { code, refusals })
            }
            put => put,
        }
    }

    /// Checks `values` as [`Board::put_batch_values`] does before it
    /// writes: every line, and every expect and removed blob against the
    /// working tree, with the same refusals; and writes nothing. It takes
    /// the board's lock for the check, and must run as a plugin, as
    /// [`Board::put_batch`] must. A
    /// batch that crosses a mount is refused, since it would be checked in
    /// the mounted board.
    pub(crate) fn check_batch_values(&self, values: &[Value]) -> Result<(), PutError> {
        let lines = Self::read_values(values)?;
        let lock = self.repositories().lock(LOCK_WAIT)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let checked = self.check_lines(&lock, &mut view, lines, &mut Schemas::default())?;
        let Checked::Here(prepared, removals, _, numbers) = checked else {
            return Err(PutError::Line {
                code: Code::PutInvalid,
                reason: "the batch writes through a mount, which a check does not follow"
                    .to_owned(),
            });
        };
        let mut stale = Vec::new();
        for (at, item) in prepared.iter().enumerate() {
            let (_, mismatch) = self.compared(item).map_err(|failure| match failure {
                Failure::Lines(mut stale) => stale.remove(0).1,
                Failure::Error(error) => error,
            })?;
            stale.extend(mismatch.map(|error| (at, error)));
        }
        let repository = self.repository();
        stale.extend(
            (removals.iter().enumerate()).filter_map(|(at, removal)| {
                Some((prepared.len() + at, removal.stale(repository)?))
            }),
        );
        if stale.is_empty() {
            Ok(())
        } else {
            // The line numbers the apply names, not indexes into the writes.
            let numbered: Vec<_> = (stale.into_iter())
                .map(|(at, error)| (numbers[at], error))
                .collect();
            Err(refused_lines(&numbered))
        }
    }

    /// The blob the file `item` writes holds now, and the stale refusal
    /// when it is not what `item` expects.
    pub(crate) fn compared(
        &self,
        item: &Prepared,
    ) -> Result<(Option<ObjectId>, Option<PutError>), Failure> {
        let repository = self.repository();
        let path = &item.target.path;
        let found = (repository.read_working(path)).map_err(|error| WriteError::from(error).into());
        let found = found.map_err(Failure::Error)?;
        let previous = match &found {
            Working::Missing => None,
            Working::Read(contents) => Some(contents.blob),
            Working::TooLarge => Some(
                (repository.working_blob(path))
                    .map_err(|error| Failure::Error(WriteError::from(error).into()))?,
            ),
        };
        let mismatch = match item.expect {
            Expect::Any => false,
            Expect::Absent => found != Working::Missing,
            Expect::Blob(blob) => previous != Some(blob),
        }
        .then(|| PutError::Stale {
            path: item.path.clone(),
            found: previous,
        });
        Ok((previous, mismatch))
    }

    /// Writes `lines` as [`Board::put_batch_waiting`] says.
    fn write_lines(&self, lines: Vec<ReadLine>, wait: Duration) -> Result<PutReport, PutError> {
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let mut schemas = Schemas::refreshing();
        let (prepared, removals, absent, mut numbers) =
            match self.check_lines(&lock, &mut view, lines, &mut schemas)? {
                Checked::Here(prepared, removals, absent, numbers) => {
                    (prepared, removals, absent, numbers)
                }
                Checked::Through(crossings, lines) => {
                    return self.put_through(lock, &crossings, Sent::Batch(lines), wait);
                }
            };
        let message = message(&prepared, &removals);
        // The refreshed schemas follow the batch's writes, numbered 0, which
        // no failure names, so a removal keeps its line number.
        let written = prepared.len();
        let prepared = schemas.beside(&lock, &mut view, prepared)?;
        numbers.splice(
            written..written,
            std::iter::repeat_n(0, prepared.len() - written),
        );
        let report = self.write_all(lock, &prepared, &removals, &message);
        report
            .map(|report| PutReport { absent, ..report })
            .map_err(|failure| match failure {
                Failure::Lines(stale) => refused_lines(
                    &stale
                        .into_iter()
                        .map(|(at, error)| (numbers[at], error))
                        .collect::<Vec<_>>(),
                ),
                Failure::Error(error) => error,
            })
    }

    /// Reads every line of a batch, each with its number or why it is
    /// refused.
    pub(crate) fn read_lines(input: &mut dyn BufRead) -> Result<Vec<ReadLine>, PutError> {
        let mut lines = Vec::new();
        let mut line = Vec::new();
        for number in 1.. {
            line.clear();
            let read = input
                .take(MAX_RECORD_BYTES as u64 + 2)
                .read_until(b'\n', &mut line)
                .map_err(|source| PutError::Input { source })?;
            if read == 0 {
                break;
            }
            if number > MAX_BATCH_LINES {
                return Err(PutError::TooManyLines);
            }
            let text = line.strip_suffix(b"\n").unwrap_or(&line);
            if text.len() > MAX_RECORD_BYTES {
                // The rest of the line has not been read, so no later line
                // can be found.
                lines.push(Err(Lined::new(
                    number,
                    Code::JsonTooLarge,
                    format!("the line is over {MAX_RECORD_BYTES} bytes"),
                    Fields::default(),
                )));
                break;
            }
            if text.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            lines.push(match Self::parse_line(text) {
                Ok(parsed) => Ok((number, parsed)),
                Err(error) => Err(Lined::new(number, error.code(), &error, error.fields())),
            });
        }
        Ok(lines)
    }

    /// Checks every line of a batch under `lock` against the one snapshot
    /// `view`, schema lines first so that a record can use a schema the
    /// batch adds, and returns what it checked, or every refusal.
    pub(crate) fn check_lines<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        lines: Vec<ReadLine>,
        schemas: &mut Schemas<'b>,
    ) -> Result<Checked, PutError> {
        let mut steps: Vec<(usize, Step)> = Vec::new();
        let mut refusals: Vec<Lined> = Vec::new();
        let (mut crossings, mut through) = (Vec::new(), Vec::new());
        // Each line checked and the mount it writes through, if any.
        let mut boards: Vec<(usize, Option<LogicalPath>)> = Vec::new();
        // Each target folded as the walk folds names, with the line and the
        // path that wrote it, so two lines that a case-insensitive file
        // system would make one file clash.
        let mut folded: HashMap<String, (usize, String, LogicalPath)> = HashMap::new();
        let (schema_lines, lines): (Vec<_>, Vec<_>) = lines
            .into_iter()
            .partition(|line| matches!(line, Ok((_, line)) if line.schema_type().is_some()));
        for record_type in
            (schema_lines.iter().flatten()).filter_map(|(_, line)| line.schema_type())
        {
            schemas.hold_back(self, &record_type);
        }
        for parsed in schema_lines.into_iter().chain(lines) {
            let (number, line) = match parsed {
                Ok(parsed) => parsed,
                Err(refused) => {
                    refusals.push(refused);
                    continue;
                }
            };
            let shown = line.shown.clone();
            let (item, board) = match self.check_line(lock, view, schemas, &line) {
                Ok(Some(Step::Write(prepared))) if line.strict && !prepared.warnings.is_empty() => {
                    let error = PutError::Strict(Box::new(prepared.warnings[0].clone()));
                    refusals.push(Lined::new(number, error.code(), &error, error.fields()));
                    continue;
                }
                Ok(item) => (item, None),
                // `inside` is only set for one mount.
                Err(PutError::Write(WriteError::ThroughMount {
                    mount,
                    inside: Some(inside),
                    ..
                })) => {
                    let path = inside.path.clone();
                    crossings.push(Crossing {
                        number,
                        path: line.path,
                        mount: mount.clone(),
                        inside: *inside,
                    });
                    through.push(Ok((number, Line { path, ..line })));
                    (None, Some(mount))
                }
                Err(error) => {
                    refusals.push(Lined::new(number, error.code(), &error, error.fields()));
                    continue;
                }
            };
            boards.push((number, board));
            let Some(mut item) = item else { continue };
            if let Step::Write(prepared) = &mut item {
                prepared.drops.line = Some(number);
            }
            let Some(written) = item.file().map(str::to_owned) else {
                steps.push((number, item));
                continue;
            };
            match folded.entry(written.to_ascii_lowercase()) {
                Entry::Occupied(first) => {
                    let (first, file, earlier) = first.get();
                    let (code, message) = if *file == written {
                        (Code::PutInvalid, "the same file as")
                    } else {
                        (Code::PathCaseCollision, "differing only in case from")
                    };
                    let message = format!("it writes {shown}, {message} line {first}'s {earlier}");
                    refusals.push(Lined::new(number, code, message, Fields::at(&shown)));
                }
                Entry::Vacant(entry) => {
                    entry.insert((number, written, shown));
                }
            }
            steps.push((number, item));
        }
        refusals.extend(spanning(boards));
        if !refusals.is_empty() {
            refusals.sort_by_key(|refused| refused.line);
            return Err(PutError::Batch {
                code: Code::PutInvalid,
                refusals,
            });
        }
        // Schema lines were checked first; writes, removals and the report
        // go in input order.
        steps.sort_by_key(|(number, _)| *number);
        let (mut prepared, mut removals, mut absent) = (Vec::new(), Vec::new(), Vec::new());
        let (mut numbers, mut removed) = (Vec::new(), Vec::new());
        for (number, step) in steps {
            match step {
                Step::Write(item) => (prepared.push(*item), numbers.push(number)),
                Step::Remove(removal) => (removals.push(removal), removed.push(number)),
                Step::Absent(path) => (absent.push(path), ()),
            };
        }
        numbers.extend(removed);
        Ok(if crossings.is_empty() {
            Checked::Here(prepared, removals, absent, numbers)
        } else {
            Checked::Through(crossings, through)
        })
    }

    /// Checks one line: a record, a schema, a file or a removal. A schema
    /// the board holds through a symlink, and equal, is not written.
    fn check_line<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        line: &Line,
    ) -> Result<Option<Step>, PutError> {
        let Line {
            path,
            shown,
            expect,
            content,
            ..
        } = line;
        let bytes = match content {
            Content::File(bytes) => {
                return self
                    .prepare_file(lock, view, schemas, path, *expect, bytes)
                    .map(|item| Some(Step::Write(Box::new(item))))
                    .map_err(|error| shown_as(error, shown));
            }
            Content::Remove(unmatched) => {
                // A line that expects none never removes a file, so it may
                // lead through a mount and be checked in the mounted board.
                if (*unmatched, *expect) == (Unmatched::Ignore, Expect::Absent)
                    && let Err(error @ WriteError::ThroughMount { .. }) = view.target(path, false)
                {
                    return Err(error.into());
                }
                return match self.prepare_removal(lock, view, path, *expect) {
                    Err(error) if unmatched.ignores(&error) => Ok(Some(Step::Absent(path.clone()))),
                    removal => (removal.map(|removal| Some(Step::Remove(removal))))
                        .map_err(|error| shown_as(error, shown)),
                };
            }
            Content::Record(bytes) => bytes,
        };
        let Some(record_type) = line.schema_type() else {
            return self
                .prepare(lock, view, schemas, path, *expect, bytes)
                .map(|item| Some(Step::Write(Box::new(item))))
                .map_err(|error| shown_as(error, shown));
        };
        if *expect != Expect::Any {
            return Err(PutError::Line {
                code: Code::PutInvalid,
                reason: format!(
                    "{shown} is a schema, which a batch writes when the board lacks it and leaves when it holds it, so its line takes no expect"
                ),
            });
        }
        let (prepared, compiled, differs) = Self::prepare_type(
            lock,
            (view, Schemas::reader(&mut schemas.reader, self)),
            &record_type,
            bytes,
            &self.running.version,
        )
        .map_err(|error| match error {
            TypeError::Put(error) => shown_as(error, shown),
            error => PutError::Type(Box::new(error)),
        })?;
        // A schema that differs from the board's is refused, as it was
        // before warnings: whoever sends the line, a plugin included,
        // cannot replace a schema the board holds.
        if differs {
            return Err(PutError::Type(Box::new(TypeError::Differs { record_type })));
        }
        if let Some(prepared) = &prepared {
            let change = Change::Put(&prepared.admitted, Shape::Schema);
            self.gate(&prepared.target, change)?;
        }
        schemas.held.insert(record_type, Ok(compiled));
        schemas.compiled += 1;
        // Through a mount, an expect is compared with the pin, which may hold
        // a schema the working tree lacks; that is a moved file, not a stale
        // expect.
        Ok(prepared.map(|prepared| {
            Step::Write(Box::new(Prepared {
                expect: Expect::Any,
                ..prepared
            }))
        }))
    }

    /// Converts already-parsed JSON batch `values` into numbered batch lines.
    fn read_values(values: &[Value]) -> Result<Vec<ReadLine>, PutError> {
        if values.len() > MAX_BATCH_LINES {
            return Err(PutError::TooManyLines);
        }
        let mut lines = Vec::with_capacity(values.len());
        for (index, value) in values.iter().enumerate() {
            let number = index + 1;
            lines.push(match Self::parse_value(value.clone()) {
                Ok(parsed) => Ok((number, parsed)),
                Err(error) => Err(Lined::new(number, error.code(), &error, error.fields())),
            });
        }
        Ok(lines)
    }

    /// Reads one batch line from JSON bytes.
    fn parse_line(line: &[u8]) -> Result<Line, PutError> {
        let value = parse_json(line).map_err(|error| PutError::Line {
            code: error.code(),
            reason: error.to_string(),
        })?;
        Self::parse_value(value)
    }

    /// Parses one batch line from a JSON [`Value`].
    fn parse_value(mut value: Value) -> Result<Line, PutError> {
        let invalid = |reason: String| PutError::Line {
            code: Code::PutInvalid,
            reason: format!(
                "the line is not {{path, expect, record}}, {{path, expect, text}}, {{path, expect, remove}} or {{new, record}}: {reason}"
            ),
        };
        let strict = match value.as_object_mut().and_then(|line| line.remove("strict")) {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return Err(invalid("strict is not true or false".to_owned())),
        };
        let line: BatchLine<board_model::StrictValue> =
            serde_json::from_value(value).map_err(|error| invalid(error.to_string()))?;
        let record = |record: &Value| {
            let bytes = serde_json::to_vec(record).map_err(|error| invalid(error.to_string()));
            bytes.map(Content::Record)
        };
        let (given, new, expect, content) = match line {
            BatchLine::Record {
                path,
                expect,
                record: written,
            } => (path, false, expect, record(&written.0)?),
            BatchLine::Text { path, expect, text } => {
                (path, false, expect, Content::File(text.into_bytes()))
            }
            BatchLine::Remove {
                path,
                expect,
                ignore_unmatch,
            } => {
                let unmatched = if ignore_unmatch {
                    Unmatched::Ignore
                } else {
                    Unmatched::Refuse
                };
                (path, false, expect, Content::Remove(unmatched))
            }
            BatchLine::New {
                new,
                record: written,
            } => (new, true, None, record(&written.0)?),
        };
        let text = if new { folder_text(&given) } else { &given };
        let path: LogicalPath = text
            .parse()
            .map_err(|_| invalid(format!("{given:?} is not a logical path")))?;
        if new && !given.ends_with('/') {
            return Err(PutError::NotAFolder { folder: path });
        }
        let expect = match expect.as_deref() {
            None => Expect::Any,
            Some("none") => Expect::Absent,
            Some(hex) => ObjectId::from_hex(hex)
                .map(Expect::Blob)
                .ok_or_else(|| invalid(format!("expect {hex:?} is not `none` or a blob id")))?,
        };
        Ok(Line {
            shown: path.clone(),
            new: new.then(|| path.clone()),
            path,
            expect: if new { Expect::Absent } else { expect },
            content,
            strict,
        })
    }
}

/// `lines`, each `new` line with a path drawn under its folder, drawn
/// again up to [`REDRAWS`] times when an earlier line has it.
fn named(lines: &[ReadLine], draw: Draw<'_>) -> Result<Vec<ReadLine>, PutError> {
    let mut held = HashSet::new();
    let mut named = lines.to_vec();
    for (number, line) in named.iter_mut().flatten() {
        let Some(folder) = &line.new else { continue };
        let refused = |error| refused_lines(&[(*number, error)]);
        line.path = under(folder, &mut *draw).map_err(refused)?;
        for _ in 0..REDRAWS {
            if held.insert(line.path.clone()) {
                break;
            }
            line.path = under(folder, &mut *draw).map_err(refused)?;
        }
        line.shown = line.path.clone();
    }
    Ok(named)
}

/// A refusal for each line in another board than the batch's lowest-numbered
/// line, each given with the mount it writes through, if any.
fn spanning(mut boards: Vec<(usize, Option<LogicalPath>)>) -> Vec<Lined> {
    boards.sort_by_key(|(number, _)| *number);
    let Some((first, there)) = boards.first().cloned() else {
        return Vec::new();
    };
    let name = |board: &Option<LogicalPath>| {
        board.as_ref().map_or_else(
            || "this board".to_owned(),
            |mount| format!("the board mounted at {mount}"),
        )
    };
    let elsewhere = boards.into_iter().filter(|(_, board)| *board != there);
    elsewhere
        .map(|(number, board)| {
            let message = format!(
                "it writes in {}, and line {first} writes in {}; a batch writes in one board",
                name(&board),
                name(&there)
            );
            let fields = board.as_ref().or(there.as_ref()).map(Fields::at);
            Lined::new(
                number,
                Code::PutThroughMount,
                message,
                fields.unwrap_or_default(),
            )
        })
        .collect()
}

/// `error` naming `shown`, the path the caller gave, in place of the path
/// it was checked at, which differs through a mount.
pub(super) fn shown_as(mut error: PutError, shown: &LogicalPath) -> PutError {
    if let PutError::Record { path, .. }
    | PutError::Stale { path, .. }
    | PutError::Write(
        WriteError::Unresolved { path, .. }
        | WriteError::ThroughMount { path, .. }
        | WriteError::NotARecord { path, .. }
        | WriteError::InGit { path, .. }
        | WriteError::NotAFile { path, .. }
        | WriteError::Degraded { path, .. }
        | WriteError::Beneath { path, .. }
        | WriteError::Symlink { path, .. },
    ) = &mut error
    {
        path.clone_from(shown);
    }
    error
}

/// The most record types the commit message of a batch names.
const MAX_NAMED_TYPES: usize = 3;

/// The commit message of a batch that writes `prepared` and removes
/// `removals`: the path of its one change, or its records counted by type,
/// most first, then its files, whose bytes are admitted as no value, and its
/// removals. A schema, a record whose type the board has no schema for and
/// each type past [`MAX_NAMED_TYPES`] count as other records: only the input
/// vouches for the name of a type with no schema, and a credential in it
/// would refuse the whole batch in place of its line.
pub(super) fn message(prepared: &[Prepared], removals: &[Removal]) -> String {
    match (prepared, removals) {
        ([item], []) => return naming(&item.path),
        ([], [removal]) => {
            return format!("{BINARY_NAME} put --batch (removes {})", removal.path);
        }
        _ => {}
    }
    let (mut files, mut others) = (0, 0);
    let mut types: BTreeMap<RecordType, usize> = BTreeMap::new();
    for item in prepared {
        let value = &item.admitted.value;
        let named = value.get("$type").and_then(Value::as_str);
        let unknown = (item.warnings.iter()).any(|warning| warning.code == Code::RecordUnknownType);
        match named.and_then(|text| text.parse().ok()) {
            Some(record_type) if !unknown => *types.entry(record_type).or_default() += 1,
            _ if value.is_null() => files += 1,
            _ => others += 1,
        }
    }
    // The sort is stable, so types of one count stay in order of name.
    let mut types: Vec<_> = types.into_iter().collect();
    types.sort_by_key(|(_, count)| Reverse(*count));
    let unnamed = types.split_off(types.len().min(MAX_NAMED_TYPES));
    others += unnamed.iter().map(|(_, count)| count).sum::<usize>();
    let rest = if types.is_empty() {
        "records"
    } else {
        "other records"
    };
    let counted = (types.iter().map(|(named, count)| (*count, named.as_str())))
        .chain([
            (others, rest),
            (files, "files"),
            (removals.len(), "removals"),
        ])
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect::<Vec<_>>();
    let counted = if counted.is_empty() {
        "0 records".to_owned()
    } else {
        counted.join(", ")
    };
    format!("{BINARY_NAME} put --batch ({counted})")
}

/// The commit message of a batch that writes only `path`.
pub(super) fn naming(path: &LogicalPath) -> String {
    format!("{BINARY_NAME} put --batch {path}")
}

/// A batch refused for `failures`, each with its line number: stale when
/// every one is.
pub(super) fn refused_lines(failures: &[(usize, PutError)]) -> PutError {
    let stale = failures
        .iter()
        .all(|(_, error)| matches!(error, PutError::Stale { .. }));
    PutError::Batch {
        code: if stale {
            Code::PutStale
        } else {
            Code::PutInvalid
        },
        refusals: failures
            .iter()
            .map(|(number, error)| Lined::new(*number, error.code(), error, error.fields()))
            .collect(),
    }
}
