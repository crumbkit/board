//! Deciding each entry of one source: its path, then parsing, then its
//! schema, validation and references, or for a pointer its target.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::convert::Infallible;

use board_index::{IndexError, Reached, Resolved, ValidationFact, Writer};
use board_model::{
    Board, Change, Classified, Code, Content, Digest, Kind, Location, LogicalPath, Object,
    ObjectId, REPO_TYPE, REPOSITORY_TYPE, RecordType, Repo, RepositoryRecord, Role, Source, Types,
};
use board_tree::{
    Contents, Entry, GitError, Mounted, Reader, Refused, Repositories, ResolveError, Status, latest,
};

use super::{Facts, Need};
use crate::check::{Checked, Detail, Failure, Tally, follow, too_long, unresolved};
use crate::index::{Indexed, schema_of, schema_type};
use crate::verdict::{Fault, SchemaFound};

/// Why the symlink `entry` leads to no file, when `code` says it does not.
fn symlink(entry: &Entry, code: Code) -> Option<Detail> {
    let link = entry.link.as_ref()?;
    matches!(
        code,
        Code::SymlinkOutside | Code::SymlinkLoop | Code::SymlinkDangling
    )
    .then(|| Detail {
        reason: format!(
            "is {}",
            Refused {
                code,
                target: link.target.clone()
            }
        ),
        failures: 1,
        target: Some(link.target.clone()),
        ..Detail::default()
    })
}

/// The key each source not walked keeps its decision under, together with the
/// expected `slots.key` when that source is the working-tree slot.
pub(crate) type Keys = Vec<(Source, Digest, Option<String>)>;

/// Which of a source's rows a scoped run reports, by an entry's physical
/// path and its logical path from the root; `None` reports every row.
pub(super) type Keep<'k> = Option<&'k dyn Fn(&str, Option<&LogicalPath>) -> bool>;

/// What a run decided: the report's entries and the rows of `resolved`,
/// built together so they cannot disagree.
#[derive(Default)]
pub(super) struct Decisions {
    pub(super) checked: Vec<Checked>,
    pub(super) resolved: Vec<Resolved>,
    pub(super) references: Vec<Referenced>,
    /// The key of each mounted source read from kept rows.
    pub(super) keys: Keys,
    /// How many entries were decided, as against read from kept rows.
    pub(super) decided: usize,
}

/// A reference, with the record that makes it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Referenced {
    pub(crate) source: Source,
    pub(crate) path: String,
    pub(crate) logical: Option<LogicalPath>,
    pub(crate) reached: Reached,
}

impl Decisions {
    /// Puts the entries decided from `start` on in path order, as a run
    /// that decides every entry in order leaves them.
    pub(super) fn sort_from(&mut self, start: usize) {
        self.resolved[start..].sort_by(|a, b| a.path.cmp(&b.path));
        self.checked[start..].sort_by(|a, b| a.path.cmp(&b.path));
    }

    /// Reads what the index keeps under `key` of the board `own`, as `need`
    /// reports it: each row of the report that `keep` admits and, for refs,
    /// each reference such a row makes, named by its entry's logical path
    /// from the kept row, and the key of a mounted source.
    pub(super) fn read_kept(
        &mut self,
        writer: &Writer,
        (own, key): (&Board, &Digest),
        need: Need,
        keep: Keep<'_>,
    ) -> Result<(), IndexError> {
        if !need.reports_kept() {
            return Ok(());
        }
        let source = &own.source;
        let refs = need.refs_kept();
        let mut logical = HashMap::new();
        for row in writer.decision(key)? {
            if keep.is_some_and(|keep| !keep(&row.path, row.logical.as_ref())) {
                continue;
            }
            if refs {
                logical.insert(row.path.clone(), row.logical.clone());
            }
            self.checked.push(crate::check::from_kept(source, row)?);
        }
        if !refs {
            return Ok(());
        }
        if *source != Source::WorkingTree {
            self.keys.push((source.clone(), *key, None));
        }
        for (path, reached) in writer.references(key, own)? {
            // Each row `keep` admits is named in `logical`.
            if keep.is_some() && !logical.contains_key(&path) {
                continue;
            }
            let logical = logical.get(&path).cloned().flatten();
            self.references
                .extend(reached.into_iter().map(|reached| Referenced {
                    source: source.clone(),
                    path: path.clone(),
                    logical: logical.clone(),
                    reached,
                }));
        }
        Ok(())
    }

    /// Decides `entry` of `source`, named `logical` from the root.
    pub(super) fn push(
        &mut self,
        decide: &Decide<'_>,
        source: &Source,
        entry: &Entry,
        logical: Option<LogicalPath>,
        change: Change,
    ) -> Result<(), IndexError> {
        self.decided += 1;
        let fact = decide.facts.get(&entry.path);
        let role = Role::of(&entry.path);
        let typed = fact.and_then(|indexed| indexed.reading.typed.clone());
        let plain = decide.plain() && typed.is_none();
        let kind = match (role, fact) {
            (None, _) | (Some(Role::Markdown), None) => Kind::File,
            // A typed file of a repository that is no board is no record
            // unless the root board's `under` overlay typed it.
            (Some(role), Some(fact)) if plain && fact.fact.kind == Kind::Record => match role {
                Role::Markdown => Kind::File,
                _ => Kind::Json,
            },
            (Some(_), Some(fact)) => fact.fact.kind,
            (Some(_), None) => Kind::Json,
        };
        let wanted = fact.filter(|_| !plain).and_then(schema_type);
        let schema =
            wanted.map(|record_type| (record_type, decide.schema_for(&entry.path, record_type)));
        let judged = match entry.status {
            Status::Degraded(code) => Ok(Some((code, symlink(entry, code)))),
            // Only a path too long under its mount point fails here.
            Status::Ok if logical.is_none() => Ok(Some((Code::PathMalformed, Some(too_long())))),
            Status::Ok => {
                let mut reached = Vec::new();
                let judged = decide.code(entry, &mut reached, role, fact, schema.clone())?;
                self.references
                    .extend(reached.into_iter().map(|reached| Referenced {
                        source: source.clone(),
                        path: entry.path.clone(),
                        logical: logical.clone(),
                        reached,
                    }));
                judged
            }
        };
        let (failure, named) = match judged {
            Ok(failure) => (failure, None),
            Err(fault) => {
                let fields = fault.fields();
                let reason = match (&fields.pointer, &fault) {
                    (Some(pointer), _) => format!("names a type at {pointer:?}: {fault}"),
                    (
                        None,
                        Fault::NoSchema {
                            found: SchemaFound::Missing,
                            ..
                        },
                    ) => format!("names an unknown type: {fault}"),
                    (None, _) => format!("cannot be checked: {fault}"),
                };
                let detail = Detail {
                    pointer: fields.pointer,
                    target: fields.target,
                    reason,
                    failures: 1,
                    ..Detail::default()
                };
                (Some((fault.code(), Some(detail))), fields.schema)
            }
        };
        let (code, detail) = failure.map_or((None, None), |(code, detail)| (Some(code), detail));
        // The file at fault is the entry itself unless the detail names
        // another, which says its own mount.
        let detail = detail.map(|detail| match detail.at {
            None => Detail {
                mount: decide.route(),
                ..detail
            },
            Some(_) => detail,
        });
        self.resolved.push(Resolved {
            source: source.clone(),
            path: entry.path.clone(),
            logical: logical.clone(),
            blob: entry.blob,
            size: entry.size,
            role,
            typed,
            schema: schema.and_then(|(_, found)| found.ok()),
            kind,
            code,
            change,
        });
        self.checked.push(Checked {
            source: source.clone(),
            path: entry.path.clone(),
            logical,
            kind,
            status: code.map_or(Status::Ok, Status::Degraded),
            detail,
            change,
            schema: named,
        });
        Ok(())
    }
}

/// An entry's failure, or the fault of a record with no usable schema.
type Judged = Result<Option<Failure>, Fault>;

/// A record's type, and the blob of the usable schema at the path it names
/// from its source's root, or what is there instead.
type Wanted<'a> = Option<(&'a RecordType, Result<ObjectId, SchemaFound>)>;

/// Resolves a path in the source being checked.
type Resolve<'a> = Box<dyn FnMut(&LogicalPath) -> Result<Location, ResolveError> + 'a>;

/// Why an entry the walk listed has no fact.
const READ_AGAIN: &str = "changed or could not be read; run the command again";

/// What deciding the status of a source's entries reads.
pub(super) struct Decide<'a> {
    /// The board deciding, which knows each board's `types`.
    pub(super) board: &'a crate::Board,
    /// The mounted source being decided; `None` for the root's.
    pub(super) mounted: Option<&'a Mounted<Facts>>,
    pub(super) writer: &'a Writer,
    /// Every entry the walk listed, with a fact or not, sorted by path.
    pub(super) listed: &'a [Entry],
    /// What the index holds about the source's entries, by physical path.
    pub(super) facts: &'a Facts,
    pub(super) resolve: RefCell<Resolve<'a>>,
    /// The root repository's reader, for a reference into the working tree.
    pub(super) reader: RefCell<Reader<'a>>,
    /// Whether a read or resolution failed for a reason that may pass, so
    /// that what was decided must not be kept.
    pub(super) failed: Cell<bool>,
    /// The `remote` of each valid repo record of the source, by physical
    /// path, with its path from the root; read once, when first needed.
    pub(super) remotes: OnceCell<HashMap<String, (String, String)>>,
    /// Each mount pointer the walk did not descend into because it would
    /// repeat a board above it, by source and physical path, with that
    /// board's route.
    pub(super) cycles: &'a HashMap<(Source, String), LogicalPath>,
}

impl Decide<'_> {
    /// The failure of an entry whose path is fine.
    fn code(
        &self,
        entry: &Entry,
        reached: &mut Vec<Reached>,
        role: Option<Role>,
        fact: Option<&Indexed>,
        schema: Wanted<'_>,
    ) -> Result<Judged, IndexError> {
        if role.is_none() {
            return Ok(Ok(None));
        }
        // A file that changed after the walk, was removed or could not be
        // read has no fact.
        let Some(fact) = fact else {
            let detail = Detail {
                reason: READ_AGAIN.to_owned(),
                failures: 1,
                ..Detail::default()
            };
            return Ok(Ok(Some((Code::RepoUnreadable, Some(detail)))));
        };
        if self.plain() && fact.reading.typed.is_none() && fact.fact.kind != Kind::Pointer {
            // Follows the links for `refs`, which reports each one.
            self.links(entry, &fact.fact.links, reached);
            return Ok(Ok(None));
        }
        if let Some(code) = fact.fact.code {
            let detail = fact.fact.reason.clone().map(|reason| Detail {
                reason,
                failures: 1,
                ..Detail::default()
            });
            return Ok(Ok(Some((code, detail))));
        }
        if let Some(failure) = self.duplicate(entry, fact) {
            return Ok(Ok(Some(failure)));
        }
        if let Some(failure) = self.misplaced(entry, fact) {
            return Ok(Ok(Some(failure)));
        }
        if let Some(repeats) = self.cycles.get(&(self.source(), entry.path.clone())) {
            let detail = Detail {
                reason: format!(
                    "mounts the repository of the board at {repeats}, which already holds \
                     this mount, so the board is not walked again"
                ),
                failures: 1,
                ..Detail::default()
            };
            return Ok(Ok(Some((Code::MountCycle, Some(detail)))));
        }
        match fact.fact.kind {
            Kind::Pointer => Ok(Ok(entry
                .logical
                .as_ref()
                .and_then(|logical| self.resolve(logical).err())
                .map(|error| {
                    let (code, detail) = unresolved(&error);
                    let mount = detail.at.as_ref().and_then(|at| self.mount(at));
                    let at = detail.at.as_ref().and_then(|at| self.display(at));
                    (
                        code,
                        Some(Detail {
                            at,
                            mount,
                            ..detail
                        }),
                    )
                }))),
            // A Markdown record's links are followed after its references,
            // so its first failure is in its frontmatter; a JSON record has
            // no links.
            Kind::Record => {
                let judged = self.record(fact, schema, reached)?;
                let links = self.links(entry, &fact.fact.links, reached);
                Ok(judged.map(|failure| crate::check::left_out::joined(failure, links)))
            }
            Kind::File => Ok(Ok(self.links(entry, &fact.fact.links, reached))),
            Kind::Schema | Kind::Json => Ok(Ok(None)),
        }
    }

    /// The failure of a repo record whose `remote` another repo record of
    /// the source holds too.
    fn duplicate(&self, entry: &Entry, fact: &Indexed) -> Option<Failure> {
        (fact.fact.record_type.as_ref()?.as_str() == REPO_TYPE).then_some(())?;
        let remotes = self.remotes.get_or_init(|| self.read_remotes());
        let (remote, _) = remotes.get(&entry.path)?;
        let mut others: Vec<&str> = (remotes.iter())
            .filter(|(path, (other, _))| other == remote && **path != entry.path)
            .map(|(_, (_, shown))| shown.as_str())
            .collect();
        if others.is_empty() {
            return None;
        }
        others.sort_unstable();
        let detail = Detail {
            reason: format!(
                "names the repository {remote}, which {} also names",
                others.join(", ")
            ),
            failures: 1,
            ..Detail::default()
        };
        Some((Code::RepoDuplicateRemote, Some(detail)))
    }

    /// The `remote` of each valid repo record the walk listed, by physical
    /// path, with its path from the root.
    fn read_remotes(&self) -> HashMap<String, (String, String)> {
        let repo = |entry: &Entry| {
            (entry.status == Status::Ok && super::is_repo(self.facts, &entry.path)).then_some(())?;
            let indexed = self.facts.get(&entry.path)?;
            let remote = Repo::from_value(&self.value(entry, indexed)?).ok()?.remote;
            let shown = self.display(entry.logical.as_ref()?)?.to_string();
            Some((entry.path.clone(), (remote, shown)))
        };
        self.listed.iter().filter_map(repo).collect()
    }

    /// The failure of a repository record whose path is not the one its
    /// `remote` gives, `/repositories/<remote>` in its own board.
    fn misplaced(&self, entry: &Entry, fact: &Indexed) -> Option<Failure> {
        (fact.fact.record_type.as_ref()?.as_str() == REPOSITORY_TYPE).then_some(())?;
        let record = RepositoryRecord::from_value(&self.value(entry, fact)?).ok()?;
        let wanted = record.remote.path();
        (entry.logical.as_ref() != Some(wanted)).then_some(())?;
        let shown = self.display(wanted).unwrap_or_else(|| wanted.clone());
        let detail = Detail {
            reason: format!(
                "names the repository {}, whose record belongs at {shown}",
                record.remote
            ),
            failures: 1,
            ..Detail::default()
        };
        Some((Code::RepoPathMismatch, Some(detail)))
    }

    /// The JSON value the record `entry`, whose fact is `indexed`, holds,
    /// read from the source being decided.
    fn value(&self, entry: &Entry, indexed: &Indexed) -> Option<serde_json::Value> {
        let board = match self.mounted {
            Some(mounted) => Board {
                repository: mounted.repository.clone(),
                source: Source::Commit(mounted.commit),
            },
            None => Board {
                repository: self.board.repository().path().to_path_buf(),
                source: Source::WorkingTree,
            },
        };
        let location = Location {
            board,
            path: entry.path.clone(),
            object: Object::Blob(indexed.blob),
            pointers: Vec::new(),
            follow: None,
        };
        let contents = self.read(&location, indexed.blob).ok()??;
        board_model::parse_json(&contents.bytes).ok()
    }

    /// Follows the links of a Markdown file, each from the file's own path,
    /// as a record's references are followed. A link to nothing degrades
    /// the file as a dangling reference degrades a record. To report it in
    /// `refs` alone, return `None` here and give a Markdown file no
    /// references in put/file.rs.
    fn links(
        &self,
        entry: &Entry,
        links: &[String],
        reached: &mut Vec<Reached>,
    ) -> Option<Failure> {
        let file = entry.logical.as_ref()?;
        let mut tally = Tally::default();
        for link in links {
            let Some(target) = board_model::reached(file, link) else {
                continue;
            };
            let Ok((location, failure)) =
                follow::<Infallible>(&target, (None, false), self.resolve(&target), |_| Ok(None));
            tally.add(link, failure.as_ref());
            reached.push(Reached {
                pointer: link.clone(),
                link: true,
                target,
                location,
                code: failure.map(|failed| failed.code),
            });
        }
        tally.first().map(|(code, detail)| (code, Some(detail)))
    }

    /// Checks a record against its schema and its references.
    pub(super) fn record(
        &self,
        record: &Indexed,
        wanted: Wanted<'_>,
        reached: &mut Vec<Reached>,
    ) -> Result<Judged, IndexError> {
        let Some((record_type, schema)) = wanted else {
            return Ok(Ok(None));
        };
        if let Err(found) = schema {
            return Ok(Err(Fault::NoSchema {
                record_type: record_type.clone(),
                found,
            }));
        }
        let references = match record.validation.clone() {
            None => {
                let detail = Detail {
                    reason: format!("cannot be checked: it or its schema {READ_AGAIN}"),
                    failures: 1,
                    ..Detail::default()
                };
                return Ok(Ok(Some((Code::RepoUnreadable, Some(detail)))));
            }
            Some(ValidationFact::Invalid {
                code,
                pointer,
                reason,
                failures,
            }) => {
                let pointer = Some(pointer);
                let detail = Detail {
                    pointer,
                    reason,
                    failures,
                    ..Detail::default()
                };
                return Ok(Ok(Some((code, Some(detail)))));
            }
            Some(ValidationFact::Valid(references)) => references,
        };
        // Every reference is followed, not just those before the first
        // failure, so `refs` can report each one.
        let mut tally = Tally::default();
        for reference in references {
            let (location, failure) = follow(
                &reference.target,
                (reference.accepts.as_deref(), reference.local),
                self.resolve(&reference.target),
                |location| self.record_type(location),
            )?;
            tally.add(&reference.pointer, failure.as_ref());
            reached.push(Reached {
                pointer: reference.pointer,
                link: false,
                target: reference.target,
                location,
                code: failure.map(|failed| failed.code),
            });
        }
        Ok(Ok(tally.first().map(|(code, detail)| (code, Some(detail)))))
    }

    /// The schema blob for `record_type` at `entry_path`: from this source,
    /// falling back to the root board's schema when a mounted source lacks it
    /// and the root board's `under` overlay gave the entry that type.
    fn schema_for(
        &self,
        entry_path: &str,
        record_type: &RecordType,
    ) -> Result<ObjectId, SchemaFound> {
        let path = record_type.schema_path();
        match self.found(&path) {
            Err(SchemaFound::Missing) => {
                let Some(mounted) = self.mounted else {
                    return Err(SchemaFound::Missing);
                };
                let overlay = self
                    .board
                    .config()
                    .types
                    .overlay_for_mount(mounted.route.as_str());
                if overlay.of(entry_path) != Some(record_type) {
                    return Err(SchemaFound::Missing);
                }
                let Ok(blob) = self.board.repository().working_blob(&path) else {
                    return Err(SchemaFound::Missing);
                };
                let reading = board_model::Reading::untyped(Role::Schema);
                match self.writer.blob(blob, &reading) {
                    Ok(Some(fact)) if fact.code.is_none() => Ok(blob),
                    Ok(Some(_)) => Err(SchemaFound::Unusable),
                    _ => Err(SchemaFound::Unreadable),
                }
            }
            other => other,
        }
    }

    /// The blob of the usable schema at `path`, or what is there instead:
    /// a file the walk listed with no fact, or a degraded directory above
    /// it, could not be read.
    fn found(&self, path: &str) -> Result<ObjectId, SchemaFound> {
        schema_of(self.facts, path).ok_or_else(|| {
            let above = path.rmatch_indices('/').map(|(at, _)| &path[..at]);
            let link = self.listed(path).and_then(|entry| match entry.status {
                Status::Degraded(
                    code @ (Code::SymlinkOutside | Code::SymlinkLoop | Code::SymlinkDangling),
                ) => Some((code, entry.link.as_ref()?)),
                _ => None,
            });
            if self.facts.contains_key(path) {
                SchemaFound::Unusable
            } else if let Some((code, link)) = link {
                SchemaFound::Symlink(Refused {
                    code,
                    target: link.target.clone(),
                })
            } else if self.listed(path).is_some()
                || above
                    .filter_map(|directory| self.listed(directory))
                    .any(|entry| entry.status != Status::Ok)
            {
                SchemaFound::Unreadable
            } else {
                SchemaFound::Missing
            }
        })
    }

    /// Whether the source is a mounted repository that holds nothing under
    /// `.board/`: it is no board, so its files are judged as no records.
    fn plain(&self) -> bool {
        let board = || {
            let after = (self.listed).partition_point(|entry| entry.path.as_str() < ".board/");
            (self.listed.get(after)).is_some_and(|entry| entry.path.starts_with(".board/"))
        };
        self.mounted.is_some() && !board()
    }

    /// The entry the walk listed at `path`.
    fn listed(&self, path: &str) -> Option<&Entry> {
        let at = self
            .listed
            .binary_search_by(|entry| entry.path.as_str().cmp(path));
        at.ok().map(|at| &self.listed[at])
    }

    fn resolve(&self, path: &LogicalPath) -> Result<Location, ResolveError> {
        let resolved = (self.resolve.borrow_mut())(path);
        if let Err(ResolveError::Git(_) | ResolveError::Unreadable { .. }) = resolved {
            self.failed.set(true);
        }
        resolved
    }

    /// The bytes of `blob` at `location`, read in its own board.
    fn read(&self, location: &Location, blob: ObjectId) -> Result<Option<Contents>, GitError> {
        let root = &mut self.reader.borrow_mut();
        let read = latest(self.board.repositories().read(root, location, blob));
        self.failed.set(self.failed.get() || read.is_err());
        read
    }

    /// The mount point of the source, from the root; `None` for the root.
    fn route(&self) -> Option<LogicalPath> {
        Some(self.mounted?.route.clone())
    }

    /// The source being decided.
    fn source(&self) -> Source {
        self.mounted.map_or(Source::WorkingTree, |mounted| {
            Source::Commit(mounted.commit)
        })
    }

    /// `path`, a path in the source, from the root.
    fn display(&self, path: &LogicalPath) -> Option<LogicalPath> {
        match self.mounted {
            Some(mounted) => mounted.display(path),
            None => Some(path.clone()),
        }
    }

    /// The mount point, from the root, of the mounted board that holds
    /// `at`, a path in the source: the board the directory above `at`
    /// resolves into. `None` when that is the root board.
    fn mount(&self, at: &LogicalPath) -> Option<LogicalPath> {
        let location = self.resolve(&at.parent()).ok()?;
        if location.board.source == Source::WorkingTree {
            return None;
        }
        let root = Location {
            path: String::new(),
            ..location
        };
        self.display(&root.display_path()?)
    }

    /// The `$type` of the record at `location`: from the facts the refresh
    /// loaded when the entry at its path holds the same blob read the same
    /// way, else from the index when it holds the blob in that reading, or
    /// read in its own board. A fact is about content and how its board's
    /// `types` read it, so it holds wherever the blob is read that way.
    pub(super) fn record_type(
        &self,
        location: &Location,
    ) -> Result<Option<RecordType>, IndexError> {
        // A mounted board's root is reached through its mount, whose
        // record is what a reference to `/repos/<name>` names.
        if let (true, Some(mount)) = (location.path.is_empty(), location.pointers.last()) {
            return self.record_type(mount);
        }
        let Object::Blob(blob) = location.object else {
            return Ok(None);
        };
        let mount = match (self.mounted, location.mounts().pop()) {
            (Some(mounted), Some(inner)) => mounted.display(&inner),
            (Some(mounted), None) => Some(mounted.route.clone()),
            (None, inner) => inner,
        };
        let types = self
            .board
            .types_at(&location.board, mount.as_ref().map(LogicalPath::as_str));
        let Some(reading) = types.reading(&location.path) else {
            return Ok(None);
        };
        let own = (self.facts.get(&location.path))
            .filter(|indexed| indexed.blob == blob && indexed.reading == reading);
        let fact = match own {
            Some(indexed) => indexed.fact.clone(),
            None => match self.writer.blob(blob, &reading)? {
                Some(fact) => fact,
                None => return Ok(self.read_type(location, blob, &types)),
            },
        };
        Ok(match fact.code {
            Some(_) => None,
            None => fact.record_type,
        })
    }

    fn read_type(&self, location: &Location, blob: ObjectId, types: &Types) -> Option<RecordType> {
        type_of(types, &location.path, &self.read(location, blob).ok()??)
    }
}

/// The board `mounted` is, read from its commit.
pub(super) fn board(mounted: &Mounted<Facts>) -> Board {
    Board {
        repository: mounted.repository.clone(),
        source: Source::Commit(mounted.commit),
    }
}

/// The `$type` of the record at `location`, read in its own board, whose
/// `types` are `types`.
pub(crate) fn read_type(
    repositories: &Repositories,
    root: &mut Reader<'_>,
    (location, blob, types): (&Location, ObjectId, &Types),
) -> Option<RecordType> {
    let contents = latest(repositories.read(root, location, blob)).ok()??;
    type_of(types, &location.path, &contents)
}

/// The `$type` of the record `contents` hold at `path`, in a board whose
/// `types` are `types`.
fn type_of(types: &Types, path: &str, contents: &Contents) -> Option<RecordType> {
    match board_model::classify_in(types, path, Some(&contents.bytes)) {
        Classified {
            content: Content::Record { record_type, .. } | Content::Pointer { record_type, .. },
            code: None,
        } => Some(record_type),
        _ => None,
    }
}
