//! `board put`: checking a record and writing it in canonical form, or
//! writing a file as given (docs/architecture.md, Writes).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::convert::Infallible;
use std::time::Duration;

use board_model::{
    BINARY_NAME, Classified, Code, Fields, Found, Lined, Location, LogicalPath, MAX_PATH_BYTES,
    MAX_RECORD_BYTES, Object, ObjectId, PathError, RecordType, Role, canonical_json, classify,
    parse_json,
};
use board_tree::{
    Directory, GitError, LOCK_WAIT, Lock, PinError, Reader, ResolveError, Resolver, Working,
    WriteError,
};
use board_validate::Schema;

use crate::board::{Board, OpenError};
use crate::check::{CheckError, Detail, Failed, Tally, follow, unresolved};
use crate::guard::{Change, EffectError, Shape};
use crate::refs::RefsError;
use crate::types::TypeError;
use crate::verdict::{self, Admitted, Fault, SchemaFound};

mod bulk;
mod commit;
mod credential;
pub(crate) mod drops;
mod echo;
mod refreshing;
mod report;
mod trailer;
mod warn;
pub use bulk::Bulk;
pub use credential::{Credential, Credentials, shown_output};
pub use drops::Dropped;
pub(crate) use drops::Drops;
pub use echo::Redacted;
pub(crate) use refreshing::Refreshing;
pub use report::{PutReport, Removed, Written};
pub use trailer::PluginTrailer;
pub use warn::{MAX_TASK_PATHS, TASK_TYPE, Warning};

// owed: /rules/board/read-only-dependency-gap - let a put line assert a read path's blob without writing it
/// What a put expects to find where it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// Anything: the put overwrites.
    Any,
    /// No file: the put creates one.
    Absent,
    /// A file holding this blob.
    Blob(ObjectId),
}

/// A record checked and placed, or a file placed, ready to be written.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub(crate) path: LogicalPath,
    pub(crate) expect: Expect,
    /// The record in canonical form, or the file's bytes as given.
    pub(crate) canonical: Vec<u8>,
    pub(crate) target: board_tree::Target,
    pub(crate) admitted: Admitted,
    /// What a command-line put dropped from the record.
    pub(crate) drops: Drops,
    /// What a check found wrong with what is written anyway.
    pub(crate) warnings: Vec<Warning>,
}

/// A working-tree file a put removes, only if it still holds `blob`.
#[derive(Debug)]
pub(crate) struct Removal {
    pub(crate) path: LogicalPath,
    /// The `/`-separated path in the working tree.
    pub(crate) file: String,
    pub(crate) blob: ObjectId,
}

impl Board {
    /// Writes each prepared file, then removes each of `removed`.
    fn apply(
        repository: &board_tree::Repository,
        lock: &Lock,
        prepared: &[Prepared],
        removed: &[Removal],
    ) -> Result<(), WriteError> {
        for item in prepared {
            repository.write_file(lock, &item.target.path, &item.canonical)?;
        }
        for removal in removed {
            repository.store_working(lock, &removal.file)?;
            repository.remove_file(lock, &removal.file)?;
        }
        Ok(())
    }
}

impl Removal {
    /// `Stale` unless the file still holds the blob it held when checked.
    fn stale(&self, repository: &board_tree::Repository) -> Option<PutError> {
        let found = repository.working_blob(&self.file).ok();
        (found != Some(self.blob)).then(|| PutError::Stale {
            path: self.path.clone(),
            found,
        })
    }

    fn removed(&self) -> Removed {
        Removed {
            path: self.path.clone(),
            blob: self.blob,
        }
    }
}

/// Each record type's schema, or what is there instead, read and compiled
/// once while the lock is held, so a batch compiles a schema once per type
/// and not once per line.
#[derive(Debug, Default)]
pub(crate) struct Schemas<'r> {
    held: HashMap<RecordType, Result<Schema, SchemaFound>>,
    /// How many schemas were compiled. Work-count tests assert it.
    pub(crate) compiled: usize,
    /// The working tree's reader, made by the first read, so the schemas
    /// a command reads through symlinks share one snapshot.
    reader: Option<Reader<'r>>,
    /// The refresh of a built-in plugin's schemas that a put makes, when
    /// its records have a type the plugin ships.
    refresh: Option<Refreshing>,
}

impl<'r> Schemas<'r> {
    /// The reader `reader` holds, made for `board` the first time. It
    /// takes the field, so a caller can borrow the other fields beside it.
    fn reader<'s>(reader: &'s mut Option<Reader<'r>>, board: &'r Board) -> &'s mut Reader<'r> {
        reader.get_or_insert_with(|| board.repository().reader())
    }

    /// The schema of `record_type` in `board`'s working tree, read and
    /// compiled the first time, or what is there instead, or the shipped
    /// schema a refreshing put replaces a stale copy with.
    pub(crate) fn schema(
        &mut self,
        board: &'r Board,
        record_type: &RecordType,
    ) -> Result<&Schema, SchemaFound> {
        self.refresh_for(board, record_type);
        let Self {
            held,
            compiled,
            reader,
            ..
        } = self;
        let schema = match held.entry(record_type.clone()) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(entry) => {
                let reader = Self::reader(reader, board);
                let schema = board.read_schema(reader, entry.key());
                *compiled += usize::from(schema.is_ok());
                entry.insert(schema)
            }
        };
        schema.as_ref().map_err(SchemaFound::clone)
    }
}

impl Board {
    /// Takes the lock, waiting up to [`LOCK_WAIT`], checks `bytes` as a
    /// record, and writes it in canonical form to the file `path` names,
    /// only if the file is what `expect` says.
    pub fn put(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<PutReport, PutError> {
        self.put_waiting(path, expect, bytes, LOCK_WAIT)
    }

    /// [`Board::put`], waiting up to `wait` for the lock, and for a mounted
    /// board's lock.
    pub fn put_waiting(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        (self.put_record(path, expect, bytes, wait)).map_err(|error| self.echoless(error))
    }

    fn put_record(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let mut schemas = Schemas::refreshing();
        let prepared = self.prepare(&lock, &mut view, &mut schemas, path, expect, bytes);
        let prepared = match prepared {
            // `inside` is only set for one mount, so this is `Through::Mounted`.
            Err(PutError::Write(WriteError::ThroughMount {
                mount,
                inside: Some(inside),
                ..
            })) => {
                let crossing = Crossing {
                    number: 1,
                    path: path.clone(),
                    mount,
                    inside: *inside,
                };
                return self.put_through(lock, &[crossing], Sent::Record(expect, bytes), wait);
            }
            prepared => prepared?,
        };
        let message = format!("{BINARY_NAME} put {path}");
        let prepared = self.file_tasks(&lock, &mut view, &mut schemas, vec![prepared]);
        let prepared = schemas.beside(&lock, &mut view, prepared)?;
        self.write_all(lock, &prepared, &[], &message)
            .map_err(Failure::one)
    }

    /// Checks one record and finds where it lands in `view`, under the lock
    /// that the write will hold, so that what is checked is what is written.
    /// A refusal never prints a path gitleaks finds a credential in.
    pub(crate) fn prepare<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<Prepared, PutError> {
        (self.prepare_record(lock, view, schemas, path, expect, bytes))
            .map_err(|error| self.unechoed(path, error))
    }

    fn prepare_record<'b>(
        &'b self,
        _lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<Prepared, PutError> {
        let _timed = self.timed("put.validate");
        let applied = self.dropped(schemas, bytes);
        let admitted = (self.check_record(schemas, &applied.bytes))
            .map_err(|refused| applied.refused(refused));
        let pointer = admitted.as_ref().is_ok_and(|admitted| admitted.pointer);
        let mut warnings = Vec::new();
        // A record through a mount is checked against the mounted board's
        // schemas, so the mount is named before this board's verdict.
        let target = match view.target(path, pointer) {
            Err(error @ WriteError::ThroughMount { .. }) => return Err(error.into()),
            target => target,
        };
        let refuse = |refused| PutError::Record {
            path: path.clone(),
            refused,
        };
        let target = target?;
        let admitted = match admitted {
            Ok(admitted) => admitted,
            Err(refused) => {
                let error = refuse(refused);
                // A refusal that warns follows a parse, so the bytes parse.
                let Ok(value) = parse_json(&applied.bytes) else {
                    return Err(error);
                };
                let record_type = (value.get("$type").and_then(serde_json::Value::as_str))
                    .and_then(|text| text.parse().ok());
                warnings.push(self.warned(error, &target.path, record_type)?);
                Admitted {
                    value,
                    pointer: false,
                    references: Vec::new(),
                }
            }
        };
        let canonical = canonical_json(&admitted.value).into_bytes();
        let change = Change::Put(&admitted, Shape::Record);
        self.gate(&target, change)?;
        Ok(Prepared {
            path: path.clone(),
            expect,
            canonical,
            target,
            admitted,
            drops: applied.drops,
            warnings,
        })
    }

    /// `bytes` after the drops of a command-line put, or as given when this
    /// board makes none, with each span gitleaks flags in a
    /// dropped or kept key's pointer shown as `*`.
    pub(crate) fn dropped<'a, 'b>(
        &'b self,
        schemas: &mut Schemas<'b>,
        bytes: &'a [u8],
    ) -> drops::Applied<'a> {
        let mut applied = if self.drops_unnamed_fields {
            drops::Applied::dropping(bytes, |record_type| schemas.schema(self, record_type).ok())
        } else {
            drops::Applied::none(bytes)
        };
        self.redacting(&mut |each| applied.pointers(each));
        applied
    }

    /// Compares every expect under `lock`, the lock the records were
    /// prepared under, and writes every prepared record in order, then
    /// removes each of `removed`, with one commit when `commit_on_put` is
    /// set. Writes nothing unless every expect holds and every file to
    /// remove holds its blob.
    pub(crate) fn write_all(
        &self,
        lock: Lock,
        prepared: &[Prepared],
        removed: &[Removal],
        message: &str,
    ) -> Result<PutReport, Failure> {
        let _timed = self.timed("put.write");
        let repository = self.repository();
        // The HEAD every --expect below is checked against.
        let seen = repository
            .head()
            .map_err(|error| Failure::Error(WriteError::from(error).into()))?;
        let mut writes = Vec::with_capacity(prepared.len());
        let mut stale = Vec::new();
        let mut previous = Vec::with_capacity(prepared.len());
        for (at, item) in prepared.iter().enumerate() {
            let (held, mismatch) = self.compared(item)?;
            previous.push(held);
            if let Some(error) = mismatch {
                stale.push((at, error));
            }
        }
        stale.extend(
            removed.iter().enumerate().filter_map(|(at, removal)| {
                Some((prepared.len() + at, removal.stale(repository)?))
            }),
        );
        stale.extend(Self::unreadable_floors(prepared));
        if !stale.is_empty() {
            let stale = (stale.into_iter())
                .map(|(at, error)| match prepared.get(at) {
                    Some(item) => (at, self.unechoed(&item.path, error)),
                    None => (at, error),
                })
                .collect();
            return Err(Failure::Lines(stale));
        }
        self.keep_board_id(prepared, removed)
            .map_err(Failure::Lines)?;
        let scan = self
            .scan_credentials(prepared, &self.marked(message))
            .map_err(Failure::Error)?;
        Self::refuse_found(scan)?;
        for (item, previous) in prepared.iter().zip(previous) {
            let blob = repository.blob_id(&item.canonical);
            let location = Location {
                path: item.target.path.clone(),
                object: Object::Blob(blob),
                ..item.target.location.clone()
            };
            writes.push(Written {
                display: location.display_path().unwrap_or_else(|| item.path.clone()),
                location,
                previous,
                blob,
                degraded: None,
                warnings: item.warnings.clone(),
                temporary: temporary_repo(&item.admitted),
            });
        }
        // The commit is made ready before anything is renamed, so a put
        // with no identity to commit as writes nothing.
        let message = &self.marked(message);
        let files: Vec<_> = (prepared.iter())
            .map(|item| (item.target.path.as_str(), Some(item.canonical.as_slice())))
            .chain(removed.iter().map(|removal| (removal.file.as_str(), None)))
            .collect();
        let staged = if self.config().commit_on_put {
            repository
                .stage_commit(&lock, &files, message)
                .map_err(|error| Failure::Error(error.into()))?
        } else {
            None
        };
        Self::apply(repository, &lock, prepared, removed)
            .map_err(|error| Failure::Error(error.into()))?;
        let commit = self.finish_put(&lock, staged, seen, &files, message, writes.clone())?;
        drop(lock);
        let mut view = self.repositories().snapshot().map_err(ResolveError::Git);
        let root = &mut self.repositories().root().reader();
        for (written, item) in writes.iter_mut().zip(prepared) {
            written.degraded = match &mut view {
                Ok(view) => {
                    let resolve = &mut |path: &LogicalPath| view.resolve(path);
                    self.degraded((resolve, root), item, &written.display)
                }
                Err(error) => Self::unresolvable(item, error),
            };
        }
        let removed = removed.iter().map(Removal::removed).collect();
        let dropped = (prepared.iter().zip(&writes))
            .flat_map(|(item, written)| item.drops.at(&written.display))
            .collect();
        Ok(PutReport {
            removed,
            dropped,
            ..PutReport::new(writes, commit)
        })
    }

    /// Checks `bytes` as `check` checks a record, with its codes, and
    /// returns what it admits. Input that is not one JSON object with a
    /// `$type` is `put::invalid`.
    pub(crate) fn check_record<'b>(
        &'b self,
        schemas: &mut Schemas<'b>,
        bytes: &[u8],
    ) -> Result<Admitted, Refused> {
        Ok(self.admit(schemas, checked(bytes)?)?)
    }

    /// Judges `classified` as a record, against the schema of its type that
    /// `schemas` reads once.
    pub(crate) fn admit<'b>(
        &'b self,
        schemas: &mut Schemas<'b>,
        classified: Classified,
    ) -> Result<Admitted, Fault> {
        // Moving the borrow in makes this `FnOnce`, so it can lend the schema.
        let find = move |record_type: &RecordType| { schemas }.schema(self, record_type);
        verdict::record(classified, find)
    }

    /// Reads and compiles the schema of `record_type` from the working tree.
    fn read_schema(
        &self,
        reader: &mut Reader<'_>,
        record_type: &RecordType,
    ) -> Result<Schema, SchemaFound> {
        let schema_path = record_type.schema_path();
        match self.repository().working_directory(&schema_path) {
            Ok(None) => {}
            Ok(Some(Directory::Entries | Directory::Ignored)) => return Err(SchemaFound::Missing),
            Ok(Some(Directory::Submodule)) | Err(_) => return Err(SchemaFound::Unreadable),
        }
        let schema_bytes = match reader.read_through(&schema_path) {
            Ok((Working::Read(contents), _)) => Some(contents.bytes),
            Ok((Working::TooLarge, _)) => None,
            Ok((Working::Missing, _)) => return Err(SchemaFound::Missing),
            Err(GitError::Symlink { refused, .. }) if refused.code != Code::RepoUnreadable => {
                return Err(SchemaFound::Symlink(refused));
            }
            Err(_) => return Err(SchemaFound::Unreadable),
        };
        verdict::judge(&classify(&schema_path, schema_bytes.as_deref()))
            .ok()
            .flatten()
            .ok_or(SchemaFound::Unusable)
    }

    /// What `check` finds wrong with `item`, just written at `display`,
    /// with `resolve` and `root`, the root repository's reader, reading the
    /// working tree as written.
    fn degraded(
        &self,
        (resolve, root): (
            &mut impl FnMut(&LogicalPath) -> Result<Location, ResolveError>,
            &mut Reader<'_>,
        ),
        item: &Prepared,
        display: &LogicalPath,
    ) -> Option<(Code, Detail)> {
        if item.admitted.pointer {
            return resolve(display).err().map(|error| unresolved(&error));
        }
        let mut tally = Tally::default();
        for reference in &item.admitted.references {
            let Ok((_, failure)) = follow::<Infallible>(
                &reference.path,
                (reference.accepts.as_deref(), reference.local),
                resolve(&reference.path),
                |location| match location.object {
                    Object::Blob(blob) => Ok(self.read_type(root, location, blob)),
                    Object::Directory => Ok(None),
                },
            );
            tally.add(&reference.pointer, failure.as_ref());
        }
        tally.first()
    }

    /// What `check` finds wrong with `item` when nothing can be resolved
    /// because of `error`: its pointer, or each of its references, fails.
    pub(crate) fn unresolvable(item: &Prepared, error: &ResolveError) -> Option<(Code, Detail)> {
        if item.admitted.pointer {
            return Some(unresolved(error));
        }
        let failed = Failed::unfollowed(error);
        let mut tally = Tally::default();
        for reference in &item.admitted.references {
            tally.add(&reference.pointer, Some(&failed));
        }
        tally.first()
    }
}

/// Why `write_all` wrote nothing: stale expects or a refused board id, by
/// their index among the prepared records then the removals, or any other
/// error.
#[derive(Debug)]
pub(crate) enum Failure {
    Lines(Vec<(usize, PutError)>),
    Error(PutError),
}

impl Failure {
    /// The error of a put of one record or file.
    pub(crate) fn one(self) -> PutError {
        match self {
            Self::Lines(mut stale) => stale.remove(0).1,
            Self::Error(error) => error,
        }
    }
}

/// A put that wrote nothing, or for `head_moved`, wrote but did not commit.
#[derive(Debug, thiserror::Error)]
pub enum PutError {
    #[error("the record for {path} {}", said(refused))]
    Record { path: LogicalPath, refused: Refused },
    /// A record refused before `put --new` found its folder.
    #[error("the record {}", said(refused))]
    Unplaced { refused: Refused },
    #[error("{path} is not what --expect says: it holds {}", found.map_or_else(|| "nothing".to_owned(), |blob| blob.to_string()))]
    Stale {
        path: LogicalPath,
        found: Option<ObjectId>,
    },
    #[error(
        "HEAD moved while the put ran, so {} written but not committed",
        writes.iter().map(|written| written.display.to_string()).collect::<Vec<_>>().join(", ") + if writes.len() == 1 { " is" } else { " are" }
    )]
    HeadMoved { writes: Vec<Written> },
    #[error("the batch is refused")]
    Batch { code: Code, refusals: Vec<Lined> },
    #[error("{reason}")]
    Line { code: Code, reason: String },
    /// A removal that would leave a typed reference field naming a path it
    /// removes.
    #[error("rm removed nothing: {}", remove::listed(named))]
    Referenced { named: Vec<Named> },
    /// A removal that, under the lock, found a file beneath `asked` that
    /// no search for referrers saw, after rm searched 3 times.
    #[error("rm removed nothing: {}", remove::changed(asked, path))]
    Changed {
        asked: LogicalPath,
        path: LogicalPath,
    },
    /// The referrers of a removal could not be found.
    #[error(transparent)]
    Refs(Box<RefsError>),
    #[error("a strict batch holds more than {MAX_BATCH_LINES} lines, which one commit takes")]
    TooManyLines,
    #[error("{path} cannot be written: {bytes} bytes is over {MAX_RECORD_BYTES}")]
    TooLarge { path: LogicalPath, bytes: usize },
    #[error("{path} cannot be written: its text holds NUL at byte offset {offset}")]
    Nul { path: LogicalPath, offset: usize },
    #[error("the batch cannot be read: {source}")]
    Input { source: std::io::Error },
    #[error("{path} cannot be uploaded to {location}: {source}")]
    Upload {
        path: LogicalPath,
        location: String,
        source: std::io::Error,
    },
    #[error("--new takes a folder, and {folder} does not end in /")]
    NotAFolder { folder: LogicalPath },
    #[error("a new name under {folder} would take its path over {MAX_PATH_BYTES} bytes")]
    TooDeep { folder: LogicalPath },
    #[error("every name drawn under {folder} is taken, after {tries} tries")]
    NameTaken { folder: LogicalPath, tries: usize },
    #[error("{record_type} declares no folder, so `put --new` needs one")]
    NoFolder { record_type: RecordType },
    #[error("{record_type} files records under {folder}, and no --var gives {{{var}}}")]
    FolderUnfilled {
        record_type: RecordType,
        folder: String,
        var: String,
    },
    #[error("--var {var} names no placeholder of the folder {folder}")]
    VarUnused { var: String, folder: String },
    #[error(
        "--bulk {reason:?} is not a reason a trailer can hold: it must be one line of 1 to {} characters",
        Bulk::MAX_CHARS
    )]
    BulkReason { reason: String },
    #[error(transparent)]
    Path(#[from] PathError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(transparent)]
    Mount(#[from] PinError),
    /// A schema line of a batch refused: a reserved type, a schema that is
    /// not JSON or does not compile, or one that differs from the board's.
    #[error(transparent)]
    Type(Box<TypeError>),
    /// The index that a refresh of a built-in plugin's schemas reads to
    /// find the records that need the board's copies could not be read.
    #[error(transparent)]
    Records(Box<CheckError>),
    #[error(transparent)]
    Effect(Box<EffectError>),
    /// A built-in plugin's put under a `BOARD_PLUGIN` that is not a
    /// plugin's name.
    #[error("BOARD_PLUGIN is {text:?}, which is not a plugin's name")]
    BadPlugin { text: std::ffi::OsString },
    /// The board a built-in plugin's put opens again cannot be opened.
    #[error(transparent)]
    Open(Box<OpenError>),
    /// A line the write adds holds what gitleaks finds as a credential.
    #[error("{} holds a credential that gitleaks's {} rule finds, on line {}{}, so nothing is written", .0.path, .0.rule, .0.line, .0.pointer.as_ref().map_or_else(String::new, |pointer| format!(" at `{pointer}`")))]
    Credential(Box<Credential>),
    /// A new path or the commit message holds what gitleaks finds as a
    /// credential; the refusal names neither.
    #[error(
        "a new path or the commit message of this write holds a credential that gitleaks's {rule} rule finds, so nothing is written"
    )]
    NamedCredential { rule: String },
    /// The credential scan could not finish.
    #[error("the credential scan could not finish, so nothing is written: {why}")]
    Unscanned { why: String },
    /// A line of a batch that asks to be strict, refused for what Board
    /// would otherwise write with this warning.
    #[error("{}", .0.message)]
    Strict(Box<Warning>),
    /// Another refusal whose text held a span gitleaks flags, shown with
    /// `*` in its place (`Board::echoless`).
    #[error("{}", .0.message)]
    Redacted(Box<Redacted>),
}

impl From<EffectError> for PutError {
    fn from(error: EffectError) -> Self {
        Self::Effect(Box::new(error))
    }
}

impl PutError {
    pub fn code(&self) -> Code {
        match self {
            Self::Stale { .. } => Code::PutStale,
            Self::HeadMoved { .. } => Code::PutHeadMoved,
            Self::Record { refused, .. } | Self::Unplaced { refused } => refused.code(),
            Self::Batch { code, .. } | Self::Line { code, .. } => *code,
            Self::Referenced { .. } => Code::RmReferenced,
            Self::Changed { .. } => Code::RmChanged,
            Self::Refs(error) => error.code(),
            Self::TooManyLines => Code::PutInvalid,
            Self::TooLarge { .. } => Code::JsonTooLarge,
            Self::Nul { .. } => Code::PutNul,
            Self::Input { .. } => Code::RepoUnreadable,
            Self::Upload { .. } => Code::PutFailed,
            Self::NotAFolder { .. } => Code::PutNotAFolder,
            Self::NameTaken { .. } => Code::PutNameTaken,
            Self::TooDeep { .. } => Code::PathMalformed,
            Self::NoFolder { .. } => Code::PutNoFolder,
            Self::FolderUnfilled { .. } => Code::PutFolderUnfilled,
            Self::VarUnused { .. } => Code::PutVarUnused,
            Self::BulkReason { .. } => Code::PutBulkReason,
            Self::Path(error) => error.code(),
            Self::Write(error) => error.code(),
            Self::Mount(error) => error.code(),
            Self::Type(error) => error.code(),
            Self::Records(error) => error.code(),
            Self::Effect(error) => error.code(),
            Self::Open(error) => error.code(),
            Self::BadPlugin { .. } => Code::ConfigInvalid,
            Self::Credential(_) | Self::NamedCredential { .. } => Code::PutCredential,
            Self::Unscanned { .. } => Code::PutUnscanned,
            Self::Redacted(shown) => shown.code,
            Self::Strict(warning) => warning.code,
        }
    }

    /// The path and what is wrong at it; for a stale put, what the path
    /// holds; for a batch, each line it refuses.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Record { path, refused } => Fields {
                path: Some(path.clone()),
                ..refused.fields()
            },
            Self::Unplaced { refused } => refused.fields(),
            Self::NoFolder { record_type } => Fields {
                record_type: Some(record_type.clone()),
                ..Fields::default()
            },
            Self::FolderUnfilled {
                record_type, var, ..
            } => Fields {
                record_type: Some(record_type.clone()),
                var: Some(var.clone()),
                ..Fields::default()
            },
            Self::VarUnused { var, .. } => Fields {
                var: Some(var.clone()),
                ..Fields::default()
            },
            Self::Stale { path, found } => Fields {
                blob: *found,
                found: Some(found.map_or(Found::Nothing, Found::Blob)),
                ..Fields::at(path)
            },
            Self::Batch { refusals, .. } => Fields {
                refusals: refusals.clone(),
                ..Fields::default()
            },
            Self::TooLarge { path, .. }
            | Self::Upload { path, .. }
            | Self::Changed { path, .. } => Fields::at(path),
            Self::NotAFolder { folder } | Self::NameTaken { folder, .. } => Fields::at(folder),
            Self::TooDeep { folder } => Fields {
                directory: Some(folder.as_str().trim_start_matches('/').to_owned()),
                ..Fields::at(folder)
            },
            Self::Nul { path, offset } => Fields {
                offset: Some(*offset),
                ..Fields::at(path)
            },
            Self::Referenced { named } => {
                (named.first()).map_or_else(Fields::default, |named| Fields::at(&named.path))
            }
            Self::Write(error) => error.fields(),
            Self::Mount(error) => error.fields(),
            Self::Type(error) => error.fields(),
            Self::Effect(error) => error.fields(),
            Self::Open(error) => error.fields(),
            Self::Credential(found) => Fields {
                pointer: found.pointer.clone(),
                ..Fields::at(&found.path)
            },
            Self::Redacted(shown) => shown.fields.clone(),
            Self::Strict(warning) => warning.fields.clone(),
            Self::HeadMoved { .. }
            | Self::Unscanned { .. }
            | Self::NamedCredential { .. }
            | Self::Line { .. }
            | Self::TooManyLines
            | Self::Path(_)
            | Self::BadPlugin { .. }
            | Self::BulkReason { .. }
            | Self::Refs(_)
            | Self::Records(_)
            | Self::Input { .. } => Fields::default(),
        }
    }
}

/// The `repo` of `admitted` when it is a mount under a directory the system
/// empties. It names the usual places on Linux and macOS; a `TMPDIR`
/// elsewhere, or a relative `repo`, is missed, which costs only the warning.
fn temporary_repo(admitted: &Admitted) -> Option<String> {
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

/// `bytes` classified as a record, once they are one JSON object with a
/// `$type`; any other input is `put::invalid`.
pub(crate) fn checked(bytes: &[u8]) -> Result<Classified, Refused> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(Refused::Empty);
    }
    let value = parse_json(bytes)?;
    let Some(object) = value.as_object() else {
        return Err(Refused::NotAnObject);
    };
    if !object.contains_key("$type") {
        return Err(Refused::NoType);
    }
    Ok(Role::Json.classify(Some(bytes)))
}

mod batch;
mod file;
mod folder;
mod new;
mod refused;
mod remove;
mod through;

pub use batch::MAX_BATCH_LINES;
pub(crate) use batch::{Checked, ReadLine};
pub use folder::Vars;
pub use new::folder_text;
pub use refused::Refused;
use refused::said;
pub use remove::{MAX_LISTED, Named, Referrer, Referrers, Removing, Unmatched};
use through::{Crossing, Sent};

#[cfg(test)]
pub(crate) mod tests;
