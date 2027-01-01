//! Refreshing the index from the working tree (docs/architecture/index.md).
//! Only files whose metadata changed are hashed, and every fact is keyed by
//! content, so a blob already indexed is not read again and a record is
//! validated again only against a schema blob it has not met.
//! A refresh that finds nothing changed writes nothing.

use std::collections::HashMap;

use board_index::{BlobFact, IndexError, RefFact, StoredFacts, ValidationFact, Writer};
use board_model::{
    BlobSet, Canonical, Classified, Code, Content, FastMap, FastState, MAX_RECORD_BYTES, ObjectId,
    Reading, RecordType, Role, Source, Text, Types, canonical_json,
};
use board_tree::{Entry, GitError, Listings, Reader, Repository, latest};
use board_validate::Schema;
use serde_json::Value;

use crate::board::Board;
use crate::verdict::{Fault, against, judge};

/// The work a refresh did: files hashed, blobs parsed, schemas compiled and
/// records validated. Work-count tests assert these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refreshed {
    /// Trees of `HEAD` listed.
    pub trees: usize,
    /// Working-tree files hashed. A file the last refresh could not open is
    /// opened again but not counted, even when it can now be read.
    pub hashed: usize,
    /// Blobs parsed. Each JSON or Markdown file hashed within the size limit is parsed
    /// on the thread that hashed it, so two files with the same bytes count
    /// twice though the blob is stored once; a blob read later counts once.
    pub parsed: usize,
    /// Schemas compiled, whether or not they compiled.
    pub compiled: usize,
    pub validated: usize,
    /// Whether it took the index's write lock.
    pub wrote: bool,
    /// Rows a prune deleted.
    pub pruned: usize,
    /// Files a snapshot's resolvers read to learn what they hold as a
    /// pointer. Pointers read while walking mounts are not counted.
    pub pointers_read: usize,
    /// Repositories a snapshot opened from disk, not counting the board's own.
    pub repositories: usize,
    /// Mounted sources whose rows a snapshot read from the index's kept
    /// decisions, without walking or deciding them.
    pub kept: usize,
    /// Mounted sources a snapshot walked from the index, to find their
    /// mounts or to decide them.
    pub walked: usize,
    /// Entries a snapshot decided, not counting those whose decision it
    /// read from the index's kept decisions.
    pub decided: usize,
}

impl Refreshed {
    /// Adds the work done in an earlier phase of the same run into `self`.
    pub(crate) fn add(&mut self, other: Self) {
        self.trees += other.trees;
        self.hashed += other.hashed;
        self.parsed += other.parsed;
        self.compiled += other.compiled;
        self.validated += other.validated;
        self.wrote |= other.wrote;
        self.pruned += other.pruned;
        self.pointers_read += other.pointers_read;
        self.repositories += other.repositories;
        self.kept += other.kept;
        self.walked += other.walked;
        self.decided += other.decided;
    }
}

/// What this refresh learnt from the blobs it read in full, so it need not
/// read or compile them again.
#[derive(Default)]
pub(crate) struct Kept {
    facts: HashMap<(ObjectId, Reading), BlobFact>,
    /// The facts the index held for the working tree's stored rows, loaded
    /// before the walk, so a blob among them is not looked up again.
    stored: StoredFacts,
    /// Each record's parsed value, by blob and reading.
    values: HashMap<(ObjectId, Reading), Value>,
    /// Each schema compiled, or `None` when validation could not read it.
    /// Only a schema with no code is asked for, so it always compiles.
    schemas: HashMap<ObjectId, Option<Schema>>,
    compiled: usize,
    /// The names of the plugins built into the Board refreshing, whose
    /// manifests may leave `run` out, which [`facts`] admits.
    built_in: Vec<String>,
    /// Relative directory prefixes (empty or ending with `/`) configured via
    /// `plugin_paths` in this source, whose `<prefix><name>/plugin.json`
    /// manifests [`facts`] admits.
    pack_prefixes: Vec<String>,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Kept")
            .field("facts", &self.facts.len())
            .field("compiled", &self.compiled)
            .finish_non_exhaustive()
    }
}

/// One entry's blob, how its path and its board's `types` say to read it,
/// and what the index holds about it.
#[derive(Clone, Debug)]
pub(crate) struct Indexed {
    pub(crate) blob: ObjectId,
    pub(crate) reading: Reading,
    pub(crate) fact: BlobFact,
    /// What checking a record against its schema found, when the index
    /// holds it.
    pub(crate) validation: Option<ValidationFact>,
}

/// What the index holds about each entry of one source, by physical path.
pub(crate) type Facts = FastMap<String, Indexed>;

/// The blobs whose facts in `sources` say they hold no pointer
/// ([`board_model::holds_no_pointer`]), so resolution need not read them.
pub(crate) fn plain<'f>(sources: impl IntoIterator<Item = &'f Facts>) -> BlobSet {
    let facts = sources.into_iter().flat_map(Facts::values);
    facts
        .filter(|indexed| {
            let BlobFact { kind, code, .. } = &indexed.fact;
            board_model::holds_no_pointer(indexed.reading.role, *kind, *code)
        })
        .map(|indexed| indexed.blob)
        .collect()
}

/// What a refresh found, for a snapshot to decide each entry's status.
#[derive(Debug)]
pub(crate) struct Refresh {
    pub(crate) entries: Vec<Entry>,
    /// What the walk listed, so resolution in this run lists nothing again.
    pub(crate) listings: Listings,
    /// The fact for each entry that has one, by physical path, without
    /// its validation, which [`validated`] adds. An entry that changed
    /// after the walk or could not be read has none. When `facts_loaded` is
    /// false, this holds only the working tree's valid pointer entries.
    pub(crate) facts: Facts,
    /// Whether `facts` holds every entry's fact rather than pointers alone.
    pub(crate) facts_loaded: bool,
    /// What the refresh learnt from the blobs it read in full, for
    /// [`validated`].
    pub(crate) kept: Kept,
    /// The tree `HEAD` names; `None` before the first commit.
    pub(crate) head: Option<ObjectId>,
    pub(crate) work: Refreshed,
}

impl Board {
    /// Brings the index up to date with the working tree, adding every
    /// blob fact it does not yet hold. Validations wait for [`validated`],
    /// which a run that reads a kept decision never needs.
    pub(crate) fn refresh(&self, writer: &Writer) -> Result<Refresh, RefreshError> {
        let mut refresh = self.refresh_lazy(writer)?;
        self.ensure_facts(writer, &mut refresh)?;
        Ok(refresh)
    }

    /// Adds the trees beneath `root`, the tree `HEAD` names, that the index
    /// does not hold, and returns its files.
    pub(crate) fn head(
        &self,
        writer: &Writer,
        root: Option<ObjectId>,
        listed: &mut usize,
    ) -> Result<HashMap<String, Option<ObjectId>>, RefreshError> {
        let Some(root) = root else {
            return Ok(HashMap::new());
        };
        self.store_head(writer, root, listed)?;
        Ok(writer.files(root)?)
    }

    /// Stores each tree beneath `root`, the tree `HEAD` names, that the
    /// index does not hold, counting each in `listed`.
    pub(crate) fn store_head(
        &self,
        writer: &Writer,
        root: ObjectId,
        listed: &mut usize,
    ) -> Result<(), RefreshError> {
        let mut known = |tree| writer.has_tree(tree).unwrap_or(false);
        for tree in self.repository().trees(root, &mut known)? {
            writer.put_tree(&tree)?;
            *listed += 1;
        }
        Ok(())
    }

    /// Walks the working tree, hashing only files whose metadata the index
    /// does not hold and listing only directories that changed since the
    /// index recorded their items, and records what it saw. What it listed
    /// is recorded only when it records something else. Each JSON file the walk reads
    /// in full is parsed on the thread that read it, and what the index does
    /// not hold yet is judged and stored into `kept` on this thread while
    /// the walk goes on, in the order the threads finish reading them; the
    /// index keys each fact by blob, so that order does not show.
    fn walk(
        &self,
        writer: &Writer,
        work: &mut Refreshed,
        kept: &mut Kept,
    ) -> Result<(Vec<Entry>, Listings), RefreshError> {
        let timed = self.timed("index.refresh.load");
        let mut worktree = writer.worktree_rows()?;
        self.notice_building(worktree.is_empty() || !writer.has_blobs()?);
        let directories = writer.directories()?;
        let plain = lazy::plain_beside_dirs(writer, &worktree, &directories)?;
        drop(timed);
        let timed = self.timed("index.refresh.walk");
        let types = &self.config().types;
        let (entries, listings) = self.repository().walk_working_tree(
            (
                &mut |path, stat| worktree.known(path, stat),
                &directories,
                &plain,
            ),
            &|path, contents| {
                let reading = types.reading(path)?;
                Some(parse(contents.blob, reading, Some(&contents.bytes)))
            },
            &mut |parsed| {
                if let Some(parsed) = parsed {
                    work.parsed += 1;
                    kept.keep(writer, parsed)?;
                }
                Ok::<(), RefreshError>(())
            },
        )?;
        drop(timed);
        let _timed = self.timed("index.refresh.sync");
        work.hashed += writer.sync_worktree(worktree, &entries)?;
        // Only a run that writes anyway stores what it listed, so a run
        // that finds nothing changed takes no write lock.
        if writer.wrote()? {
            writer.sync_directories(&directories, listings.directories())?;
        }
        Ok((entries, listings))
    }
}

/// What a blob's bytes say about it before it is judged, parsed on any
/// thread: its classification, why it did not parse, and a record's
/// canonical body.
struct Parsed {
    blob: ObjectId,
    reading: Reading,
    classified: Classified,
    /// Why the bytes did not parse, which only the bytes can say.
    reason: Option<String>,
    body: Option<Canonical>,
    /// A Markdown file's links that name board paths, as written, outside
    /// its frontmatter.
    links: Vec<String>,
    /// What search reads in a Markdown file or a JSON file with no `$type`.
    text: Option<Text>,
}

/// Classifies the `bytes` of `blob` in `reading`, or a blob too large to
/// read. This reads nothing but `bytes`, so it runs on the thread that read
/// them; judging, which may compile a schema, waits until the index is
/// known not to hold the blob.
fn parse(blob: ObjectId, reading: Reading, bytes: Option<&[u8]>) -> Parsed {
    let classified = reading.classify(bytes);
    let reason = classified
        .code
        .and_then(|code| Fault::Code(code).reason(&reading, bytes));
    let body = match &classified.content {
        Content::Record { value, .. } => Some(kept_body(value, &reading)),
        _ => None,
    };
    let role = reading.role;
    let links = match (role, bytes) {
        (Role::Markdown, Some(bytes)) => board_model::links(bytes),
        _ => Vec::new(),
    };
    let text = match (role, &classified.content, bytes) {
        (Role::Markdown, _, Some(bytes)) | (Role::Json, Content::Json { .. }, Some(bytes)) => {
            board_model::text(bytes)
        }
        _ => None,
    };
    Parsed {
        blob,
        reading,
        classified,
        reason,
        body,
        links,
        text,
    }
}

/// Judges `classified` by its bytes alone, as a Board with no plugin built
/// in does, so the index holds the same fact for every Board, and says
/// whether that compiled a schema, whether or not it compiled.
fn judged(classified: &Classified) -> (Result<Option<Schema>, Fault>, bool) {
    let judged = judge(classified, &[]);
    let compiled = matches!(judged, Ok(Some(_)) | Err(Fault::Schema(_)));
    (judged, compiled)
}

impl Kept {
    /// Nothing learnt yet, by a Board with the plugins named `built_in`.
    pub(crate) fn new(built_in: Vec<String>) -> Self {
        Self {
            built_in,
            ..Self::default()
        }
    }

    /// Adds configured `plugin_paths` prefixes within this source.
    pub(crate) fn with_pack_prefixes(mut self, pack_prefixes: Vec<String>) -> Self {
        self.pack_prefixes = pack_prefixes;
        self
    }

    /// Keeps what `parsed` says: its fact from the index when that holds
    /// the blob in its role, else judged and stored now. A record's value is
    /// kept either way, so validating it does not read the file again.
    fn keep(&mut self, writer: &Writer, parsed: Parsed) -> Result<(), IndexError> {
        let key = (parsed.blob, parsed.reading);
        if self.facts.contains_key(&key) {
            return Ok(());
        }
        let Some(fact) = self.indexed(writer, key.0, &key.1)? else {
            let (blob, reading) = key;
            self.store(
                writer,
                Parsed {
                    blob,
                    reading,
                    ..parsed
                },
            )?;
            return Ok(());
        };
        if let Content::Record { value, .. } = parsed.classified.content {
            self.values.insert(key.clone(), value);
        }
        self.facts.insert(key, fact);
        Ok(())
    }

    /// The index's fact for `blob` in `reading`: from the facts loaded with
    /// the working tree, else looked up.
    fn indexed(
        &self,
        writer: &Writer,
        blob: ObjectId,
        reading: &Reading,
    ) -> Result<Option<BlobFact>, IndexError> {
        match self.stored.get(blob, reading) {
            Some(fact) => Ok(Some(fact.clone())),
            None => writer.blob(blob, reading),
        }
    }

    /// Classifies and judges the `bytes` of `blob` in `reading`, or a blob
    /// too large to read, stores what the index keeps of it and keeps the
    /// rest.
    fn index(
        &mut self,
        writer: &Writer,
        blob: ObjectId,
        reading: Reading,
        bytes: Option<&[u8]>,
    ) -> Result<BlobFact, IndexError> {
        self.store(writer, parse(blob, reading, bytes))
    }

    /// Judges `parsed`, stores what the index keeps of it and keeps the
    /// rest: a record's value, and a schema compiled.
    fn store(&mut self, writer: &Writer, parsed: Parsed) -> Result<BlobFact, IndexError> {
        let Parsed {
            blob,
            reading,
            classified,
            reason,
            body,
            links,
            text,
        } = parsed;
        let (judged, compiled) = judged(&classified);
        self.compiled += usize::from(compiled);
        let fact = BlobFact {
            kind: classified.kind(),
            record_type: match &classified.content {
                Content::Record { record_type, .. } | Content::Pointer { record_type, .. } => {
                    Some(record_type.clone())
                }
                _ => None,
            },
            code: judged.as_ref().err().map(Fault::code),
            reason: match &judged {
                Ok(_) => None,
                Err(fault) => reason.or_else(|| fault.reason(&reading, None)),
            },
            links,
        };
        writer.put_blob(blob, &reading, &fact)?;
        if let Some(body) = &body {
            writer.put_body(blob, body)?;
        }
        if let Some(text) = &text {
            writer.put_text(blob, text)?;
        }
        if let Content::Record { value, .. } = classified.content {
            self.values.insert((blob, reading.clone()), value);
        }
        // The same bytes in the reserved namespace are refused, and must not
        // hide the schema they compile to elsewhere.
        if let Ok(Some(schema)) = judged {
            self.schemas.insert(blob, Some(schema));
        }
        self.facts.insert((blob, reading), fact.clone());
        Ok(fact)
    }
}

/// What the index holds about each entry of `source` in `repository`,
/// read as its board's `types` say, parsing each blob it does not hold
/// yet. An entry that changed after the walk is left out. What the walk
/// `kept`, and the facts it loaded with the working tree, are not read
/// again.
pub(crate) fn facts(
    writer: &Writer,
    (repository, source, types): (&Repository, &Source, &Types),
    entries: &[Entry],
    work: &mut Refreshed,
    kept: &mut Kept,
) -> Result<Facts, RefreshError> {
    let mut facts = Facts::with_capacity_and_hasher(entries.len(), FastState::default());
    let indexed = |blob, reading, fact| Indexed {
        blob,
        reading,
        fact,
        validation: None,
    };
    // A fact the walk kept or the load found is taken as it is. Only the
    // rest are looked up or read, in blob order, which visits the index's
    // keys in order.
    let mut missed: Vec<(&Entry, ObjectId, Reading)> = Vec::new();
    for entry in entries {
        let (Some(blob), Some(reading)) = (entry.blob, types.reading(&entry.path)) else {
            continue;
        };
        let key = (blob, reading);
        let known = (kept.facts.get(&key)).or_else(|| kept.stored.get(blob, &key.1));
        match known {
            Some(fact) => {
                let fact = fact.clone();
                facts.insert(entry.path.clone(), indexed(blob, key.1, fact));
            }
            None => missed.push((entry, blob, key.1)),
        }
    }
    missed.sort_unstable_by_key(|(_, blob, _)| *blob);
    let reader = &mut repository.reader();
    for (entry, blob, reading) in missed {
        let key = (blob, reading);
        let fact = if let Some(fact) = kept.facts.get(&key) {
            fact.clone()
        } else if let Some(fact) = kept.indexed(writer, blob, &key.1)? {
            fact
        } else {
            // A blob that cannot be read has no content fact to store. Only a
            // blob the walk saw over the limit reads as too large.
            let (read, bytes) = match latest(reader.read(source, &entry.path, blob)) {
                Ok(Some(contents)) => (contents.blob, Some(contents.bytes)),
                Ok(None) if entry.size > Some(MAX_RECORD_BYTES as u64) => (blob, None),
                Ok(None) | Err(_) => continue,
            };
            let fact = kept.index(writer, read, key.1.clone(), bytes.as_deref())?;
            work.parsed += 1;
            // A file that changed since the walk is left out of this run,
            // which reports it unreadable.
            if read != blob {
                continue;
            }
            fact
        };
        facts.insert(entry.path.clone(), indexed(blob, key.1, fact));
    }
    built_in::admit(&mut facts, entries, kept, reader, source);
    Ok(facts)
}

/// Adds to `facts` what checking each record of `source` in `repository`
/// against its schema found, validating each pair the index does not hold
/// yet, and counts the schemas `kept` compiled. When `fallback` names the
/// root repository and its matching `under` overlay, records typed by that
/// overlay fall back to the root board's schema when the mounted source has
/// none.
pub(crate) fn validated(
    writer: &Writer,
    repository: &Repository,
    source: &Source,
    facts: &mut Facts,
    mut kept: Kept,
    fallback: Option<(&Repository, &Types)>,
    work: &mut Refreshed,
) -> Result<(), RefreshError> {
    let reader = &mut repository.reader();
    validate_all(
        writer,
        reader,
        source,
        facts,
        (&mut kept, &|_| true),
        fallback,
        &mut work.validated,
    )?;
    work.compiled += kept.compiled;
    Ok(())
}

/// The working tree's records, checked against their schemas only at the
/// paths a run decides.
pub(crate) struct Validating<'r> {
    repository: &'r Repository,
    kept: Kept,
}

impl<'r> Validating<'r> {
    pub(crate) fn new(repository: &'r Repository, kept: Kept) -> Self {
        Self { repository, kept }
    }

    /// Adds to `facts` what checking each record at a path `which` admits
    /// against its schema found, as [`validated`] does, counting each pair
    /// validated now in `validated`.
    pub(crate) fn validate(
        &mut self,
        writer: &Writer,
        facts: &mut Facts,
        which: &dyn Fn(&str) -> bool,
        validated: &mut usize,
    ) -> Result<(), RefreshError> {
        let reader = &mut self.repository.reader();
        let source = &Source::WorkingTree;
        validate_all(
            writer,
            reader,
            source,
            facts,
            (&mut self.kept, which),
            None,
            validated,
        )
    }

    /// Counts the schemas it compiled.
    pub(crate) fn finish(self, work: &mut Refreshed) {
        work.compiled += self.kept.compiled;
    }
}

/// Counts the schemas `kept` compiled, for a run that validates nothing.
pub(crate) fn unvalidated(kept: &Kept, work: &mut Refreshed) {
    work.compiled += kept.compiled;
}

/// Sets what checking each record at a path `which` admits against its
/// schema found: from the index when it holds that pair, or validated now
/// and stored, counted in `validated`. A schema this refresh did not
/// compile is read and compiled once.
fn validate_all(
    writer: &Writer,
    reader: &mut Reader<'_>,
    source: &Source,
    facts: &mut Facts,
    (kept, which): (&mut Kept, &dyn Fn(&str) -> bool),
    fallback: Option<(&Repository, &Types)>,
    validated: &mut usize,
) -> Result<(), RefreshError> {
    let mut schemas: HashMap<RecordType, Option<(String, ObjectId, bool)>> = HashMap::new();
    for record_type in facts.values().filter_map(schema_type) {
        if !schemas.contains_key(record_type) {
            let path = record_type.schema_path();
            let schema = match schema_of(facts, &path) {
                Some(blob) => Some((path, blob, false)),
                None if !facts.contains_key(&path) => match fallback {
                    Some((root, overlay)) if overlay.has_type(record_type) => {
                        root_schema(writer, root, kept, &path)?.map(|blob| (path, blob, true))
                    }
                    _ => None,
                },
                None => None,
            };
            schemas.insert(record_type.clone(), schema);
        }
    }
    let mut records: Vec<(&String, &mut Indexed, &(String, ObjectId, bool))> = (facts.iter_mut())
        .filter(|(path, _)| which(path))
        .filter_map(|(path, record)| {
            let schema = schema_type(record)
                .and_then(|record_type| schemas.get(record_type))
                .and_then(Option::as_ref)?;
            Some((path, record, schema))
        })
        .collect();
    records.sort_unstable_by_key(|(_, record, _)| record.blob);
    let pairs: Vec<(ObjectId, ObjectId)> = (records.iter())
        .map(|(_, record, (_, schema, _))| (record.blob, *schema))
        .collect();
    let mut held = writer.validations(&pairs)?;
    for (path, record, (schema_path, schema, from_root)) in records {
        let schema = *schema;
        // Two paths may hold one blob, so a pair read or validated once
        // serves each.
        if let Some(validation) = held.get(&(record.blob, schema)) {
            record.validation = Some(validation.clone());
            continue;
        }
        if !kept.schemas.contains_key(&schema) {
            let read = match (from_root, fallback) {
                (true, Some((root, _))) => {
                    root.reader()
                        .read(&Source::WorkingTree, schema_path, schema)
                }
                _ => reader.read(source, schema_path, schema),
            };
            let compiled = match read {
                Ok(Some(contents)) => {
                    let classified = Role::Schema.classify(Some(&contents.bytes));
                    let (judged, compiled) = judged(&classified);
                    kept.compiled += usize::from(compiled);
                    judged.ok().flatten()
                }
                _ => None,
            };
            kept.schemas.insert(schema, compiled);
        }
        let Some(Some(compiled)) = kept.schemas.get(&schema) else {
            continue;
        };
        let read = (path.as_str(), record.blob, &record.reading);
        let Some(value) = known(&kept.values, reader, source, read) else {
            continue;
        };
        let validation = validate(compiled, &value);
        writer.put_validation(record.blob, schema, &validation)?;
        *validated += 1;
        held.insert((record.blob, schema), validation.clone());
        record.validation = Some(validation);
    }
    Ok(())
}

/// The blob of a usable schema at `path` in `root`'s working tree, indexing
/// it when the index does not hold it yet.
fn root_schema(
    writer: &Writer,
    root: &Repository,
    kept: &mut Kept,
    path: &str,
) -> Result<Option<ObjectId>, RefreshError> {
    let Ok(blob) = root.working_blob(path) else {
        return Ok(None);
    };
    let reading = Reading::untyped(Role::Schema);
    let fact = if let Some(fact) = kept.facts.get(&(blob, reading.clone())) {
        fact.clone()
    } else if let Some(fact) = kept.indexed(writer, blob, &reading)? {
        fact
    } else {
        let Ok(Some(contents)) = latest(root.reader().read(&Source::WorkingTree, path, blob))
        else {
            return Ok(None);
        };
        if contents.blob != blob {
            return Ok(None);
        }
        kept.index(writer, blob, reading, Some(&contents.bytes))?
    };
    Ok(fact.code.is_none().then_some(blob))
}

/// The type of a record that is checked against its schema: one that
/// parsed, with a type outside the `board` namespace.
pub(crate) fn schema_type(record: &Indexed) -> Option<&RecordType> {
    let record_type = record.fact.record_type.as_ref()?;
    (record.fact.code.is_none() && !record_type.is_reserved()).then_some(record_type)
}

/// The blob of the usable schema at `path`.
pub(crate) fn schema_of(facts: &Facts, path: &str) -> Option<ObjectId> {
    facts
        .get(path)
        .filter(|schema| schema.reading.role == Role::Schema && schema.fact.code.is_none())
        .map(|schema| schema.blob)
}

/// The parsed value of the record `blob` holds at `path`, read in
/// `reading`, from this refresh or read again.
fn known(
    values: &HashMap<(ObjectId, Reading), Value>,
    reader: &mut Reader<'_>,
    source: &Source,
    (path, blob, reading): (&str, ObjectId, &Reading),
) -> Option<Value> {
    if let Some(value) = values.get(&(blob, reading.clone())) {
        return Some(value.clone());
    }
    let contents = reader.read(source, path, blob).ok()??;
    match reading.classify(Some(&contents.bytes)).content {
        Content::Record { value, .. } => Some(value),
        _ => None,
    }
}

/// The body the index keeps of a record whose value is `value`, read in
/// `reading`: without the `$type` its board's `types` gave it, which the
/// `records` view puts back, so the same bytes typed two ways keep one body.
fn kept_body(value: &Value, reading: &Reading) -> Canonical {
    let typed = reading.typed.as_ref().map(RecordType::as_str);
    match value.get("$type").and_then(Value::as_str) {
        Some(tag) if Some(tag) == typed => {
            let mut bare = value.clone();
            if let Some(object) = bare.as_object_mut() {
                object.remove("$type");
            }
            canonical_json(&bare)
        }
        _ => canonical_json(value),
    }
}

fn validate(schema: &Schema, record: &Value) -> ValidationFact {
    match against(schema, record) {
        Ok(references) => ValidationFact::Valid(
            references
                .into_iter()
                .map(|reference| RefFact {
                    pointer: reference.pointer,
                    target: reference.path,
                    accepts: reference.accepts,
                    local: reference.local,
                })
                .collect(),
        ),
        Err(error) => ValidationFact::Invalid {
            code: error.code(),
            reason: error.reason(),
            failures: schema.failures(record) as u64,
            pointer: match error {
                board_validate::RecordError::Invalid { pointer, .. }
                | board_validate::RecordError::MalformedReference { pointer, .. } => pointer,
            },
        },
    }
}

/// A refresh that could not finish.
#[derive(Debug, thiserror::Error)]
pub enum RefreshError {
    #[error(transparent)]
    Git {
        #[from]
        source: GitError,
    },
    #[error(transparent)]
    Index {
        #[from]
        source: IndexError,
    },
}

impl RefreshError {
    pub fn code(&self) -> Code {
        match self {
            Self::Git { source } => source.code(),
            Self::Index { source } => source.code(),
        }
    }
}

mod built_in;
mod lazy;
#[cfg(test)]
mod tests;
mod transaction;

pub(crate) use transaction::{LockWait, Run, busy};
#[cfg(test)]
pub(crate) use transaction::{short_wait, transact};
