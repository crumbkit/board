//! Facts a run puts before it holds the write lock (docs/architecture/index.md,
//! Facts in batches). A fact is keyed by its content, or is what a file on
//! disk held at a stat, so it is true wherever its key appears, and no
//! reader's answer changes when it is committed early: readers reach facts
//! only through the rows a committed run decided. A run keeps the facts it
//! puts in memory, where its own reads find them. Past [`Batching::rows`]
//! of them, a second connection commits them in transactions of at most
//! [`Batching::limit`] by the run's clock. Once the run holds the write
//! lock, its facts go into its own transaction.
//!
//! A batch moves the file past the snapshot the run reads, so the run's
//! first write of a row that changes in place fails busy, and the run goes
//! again holding the lock, finding every fact present.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use board_model::{Code, Digest, ObjectId, Reading, Stat};
use board_tree::{DirectoryListing, Held, Probed, TreeRow, TreeRows};
use rusqlite::{Connection, TransactionState, params};

use crate::open::{BUSY_WAIT, Index, IndexError, Storage};
use crate::store::{BlobFact, RefFact, ValidationFact, Writer, name};

/// When a run's facts are committed in batches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batching {
    /// The most rows a run keeps uncommitted before a batch commits them.
    /// A refresh after a put writes a few rows, so it stays under this and
    /// commits once.
    pub rows: usize,
    /// The longest a batch holds the write lock, by the run's clock. A
    /// batch closes after the row that reaches it.
    pub limit: Duration,
}

impl Batching {
    /// A full-text row cost about 0.45 ms in a cold build of the owner's
    /// board, so a batch of 100 ms holds about 200 of them.
    pub const DEFAULT: Self = Self {
        rows: 2_000,
        limit: Duration::from_millis(100),
    };
}

impl Index {
    /// This index, its writers batching their facts as `batching` says.
    #[must_use]
    pub fn batching(mut self, batching: Batching) -> Self {
        self.batching = batching;
        self
    }
}

/// One fact a run put, as its rows are written.
#[derive(Debug)]
pub(crate) enum Put {
    Blob {
        blob: ObjectId,
        reading: Reading,
        fact: BlobFact,
    },
    Body {
        blob: ObjectId,
        body: String,
    },
    Text {
        blob: ObjectId,
        heading: Option<String>,
        body: String,
    },
    Validation {
        record: ObjectId,
        schema: ObjectId,
        fact: ValidationFact,
    },
    Tree(TreeRows),
    Pointers {
        scan: Digest,
        held: Vec<Held>,
    },
    Probe {
        stamp: Digest,
        path: String,
        root: ObjectId,
        common: Option<String>,
        origin: Option<String>,
        probed: Probed,
    },
    /// A working-tree path's row, or `None` to delete it.
    Worktree {
        path: String,
        row: Option<StoredEntry>,
    },
    /// A directory's listing, or `None` to delete it.
    Directory {
        path: String,
        listing: Option<DirectoryListing>,
    },
}

/// A working-tree row as a walk found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredEntry {
    pub(crate) logical: Option<String>,
    pub(crate) code: Option<Code>,
    pub(crate) blob: Option<ObjectId>,
    pub(crate) stat: Option<Stat>,
}

impl Put {
    /// How many rows it writes.
    fn rows(&self) -> usize {
        match self {
            Self::Blob { fact, .. } => 1 + fact.links.len(),
            Self::Validation {
                fact: ValidationFact::Valid(references),
                ..
            } => 1 + references.len(),
            Self::Tree(tree) => tree.rows.len(),
            Self::Pointers { held, .. } => 1 + held.len(),
            _ => 1,
        }
    }

    /// Writes its rows through `connection`.
    pub(crate) fn write(&self, connection: &Connection) -> Result<(), IndexError> {
        match self {
            Self::Blob {
                blob,
                reading,
                fact,
            } => write_blob(connection, *blob, reading, fact),
            Self::Body { blob, body } => {
                connection
                    .prepare_cached(
                        "INSERT OR IGNORE INTO main.bodies (blob, body) VALUES (?1, ?2)",
                    )?
                    .execute(params![blob.to_string(), body])?;
                Ok(())
            }
            Self::Text {
                blob,
                heading,
                body,
            } => {
                connection
                    .prepare_cached(
                        "INSERT OR IGNORE INTO main.texts (blob, heading, body)
                         VALUES (?1, ?2, ?3)",
                    )?
                    .execute(params![blob.to_string(), heading, body])?;
                Ok(())
            }
            Self::Validation {
                record,
                schema,
                fact,
            } => write_validation(connection, *record, *schema, fact),
            Self::Tree(tree) => write_tree(connection, tree),
            Self::Pointers { scan, held } => write_pointers(connection, scan, held),
            Self::Probe {
                stamp,
                path,
                root,
                common,
                origin,
                ..
            } => {
                connection
                    .prepare_cached(
                        "INSERT OR REPLACE INTO main.probes (stamp, path, root, common, origin)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                    )?
                    .execute(params![stamp.hex(), path, root.to_string(), common, origin])?;
                Ok(())
            }
            Self::Worktree { path, row } => write_worktree(connection, path, row.as_ref()),
            Self::Directory { path, listing } => {
                write_directory(connection, path, listing.as_ref())
            }
        }
    }
}

fn write_blob(
    connection: &Connection,
    blob: ObjectId,
    reading: &Reading,
    fact: &BlobFact,
) -> Result<(), IndexError> {
    connection
        .prepare_cached(
            "INSERT OR REPLACE INTO main.blobs (blob, role, typed, kind, type, code, reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            blob.to_string(),
            reading.role.as_str(),
            reading.typed_str(),
            fact.kind.as_str(),
            fact.record_type
                .as_ref()
                .map(board_model::RecordType::as_str),
            fact.code.map(Code::as_str),
            fact.reason,
        ])?;
    for (ordinal, link) in (0_i64..).zip(&fact.links) {
        connection
            .prepare_cached(
                "INSERT OR REPLACE INTO main.links (blob, ordinal, destination)
                 VALUES (?1, ?2, ?3)",
            )?
            .execute(params![blob.to_string(), ordinal, link])?;
    }
    Ok(())
}

fn write_validation(
    connection: &Connection,
    record: ObjectId,
    schema: ObjectId,
    fact: &ValidationFact,
) -> Result<(), IndexError> {
    let (record, schema) = (record.to_string(), schema.to_string());
    let (code, pointer, reason, failures) = match fact {
        ValidationFact::Valid(_) => (None, None, None, None),
        ValidationFact::Invalid {
            code,
            pointer,
            reason,
            failures,
        } => (
            Some(code.as_str()),
            Some(pointer),
            Some(reason),
            Some(failures.cast_signed()),
        ),
    };
    connection
        .prepare_cached(
            "INSERT OR REPLACE INTO main.validations
             (record, schema, code, pointer, reason, failures)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![record, schema, code, pointer, reason, failures])?;
    let ValidationFact::Valid(references) = fact else {
        return Ok(());
    };
    for (ordinal, reference) in (0_i64..).zip(references) {
        let RefFact {
            pointer,
            target,
            accepts,
            local,
        } = reference;
        let accepts = accepts.as_ref().map(|types| {
            let types: Vec<&str> = types.iter().map(board_model::RecordType::as_str).collect();
            serde_json::Value::from(types).to_string()
        });
        connection
            .prepare_cached(
                "INSERT OR REPLACE INTO main.refs
                 (record, schema, ordinal, pointer, target, accepts, local)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                record,
                schema,
                ordinal,
                pointer,
                target.to_string(),
                accepts,
                local
            ])?;
    }
    Ok(())
}

fn write_tree(connection: &Connection, tree: &TreeRows) -> Result<(), IndexError> {
    let id = tree.id.to_string();
    for row in &tree.rows {
        connection
            .prepare_cached(
                "INSERT OR REPLACE INTO main.trees (tree, name, mode, object, size, segment, code)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                id,
                name(&row.name),
                row.mode,
                row.object.to_string(),
                row.size.map(u64::cast_signed),
                row.segment,
                row.code.map(Code::as_str),
            ])?;
    }
    Ok(())
}

fn write_pointers(connection: &Connection, scan: &Digest, held: &[Held]) -> Result<(), IndexError> {
    let scan = scan.hex();
    let mut statement = connection.prepare_cached(
        "INSERT OR REPLACE INTO main.pointers
         (scan, path, logical, blob, repo, follow, commit_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    let none = None::<String>;
    statement.execute(params![scan, "", none, none, none, none, none])?;
    for held in held {
        let (logical, blob) = (held.logical.to_string(), held.blob.to_string());
        let mount = held.mount.as_ref();
        statement.execute(params![
            scan,
            held.path,
            logical,
            blob,
            mount.map(|mount| &mount.repo),
            mount.map(|mount| &mount.follow),
            mount.map(|mount| mount.commit.to_string()),
        ])?;
    }
    Ok(())
}

fn write_worktree(
    connection: &Connection,
    path: &str,
    row: Option<&StoredEntry>,
) -> Result<(), IndexError> {
    let Some(row) = row else {
        connection
            .prepare_cached("DELETE FROM main.worktree WHERE path = ?1")?
            .execute([path])?;
        return Ok(());
    };
    let stat = row.stat.as_ref();
    connection
        .prepare_cached(
            "INSERT OR REPLACE INTO main.worktree
             (path, logical, code, blob, size, modified_ns, changed_ns, inode, mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?
        .execute(params![
            path,
            row.logical,
            row.code.map(Code::as_str),
            row.blob.map(|blob| blob.to_string()),
            stat.map(|stat| stat.size.cast_signed()),
            stat.map(|stat| stat.modified_ns),
            stat.map(|stat| stat.changed_ns),
            stat.map(|stat| stat.inode.cast_signed()),
            stat.map(|stat| stat.mode),
        ])?;
    Ok(())
}

fn write_directory(
    connection: &Connection,
    path: &str,
    listing: Option<&DirectoryListing>,
) -> Result<(), IndexError> {
    let Some(listed) = listing else {
        connection
            .prepare_cached("DELETE FROM main.directories WHERE path = ?1")?
            .execute([path])?;
        return Ok(());
    };
    let stat = &listed.stat;
    connection
        .prepare_cached(
            "INSERT OR REPLACE INTO main.directories
             (path, size, modified_ns, changed_ns, inode, mode, listed_ns, items)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            path,
            stat.size.cast_signed(),
            stat.modified_ns,
            stat.changed_ns,
            stat.inode.cast_signed(),
            stat.mode,
            listed.listed_ns,
            crate::directories::encode_items(&listed.items),
        ])?;
    Ok(())
}

/// The facts a run put that its snapshot may not show, which its reads
/// look in first. Bodies and texts are not here: no run reads them back.
#[derive(Debug, Default)]
pub(crate) struct Overlay {
    pub(crate) blobs: HashMap<(ObjectId, Reading), BlobFact>,
    pub(crate) validations: HashMap<(ObjectId, ObjectId), ValidationFact>,
    pub(crate) trees: HashMap<ObjectId, Vec<TreeRow>>,
    pub(crate) pointers: HashMap<Digest, Vec<Held>>,
    pub(crate) probes: HashMap<Digest, Probed>,
    pub(crate) worktree: BTreeMap<String, Option<StoredEntry>>,
    pub(crate) directories: HashMap<String, Option<DirectoryListing>>,
}

impl Overlay {
    fn add(&mut self, put: &Put) {
        match put {
            Put::Blob {
                blob,
                reading,
                fact,
            } => {
                self.blobs.insert((*blob, reading.clone()), fact.clone());
            }
            Put::Body { .. } | Put::Text { .. } => {}
            Put::Validation {
                record,
                schema,
                fact,
            } => {
                self.validations.insert((*record, *schema), fact.clone());
            }
            Put::Tree(tree) => {
                self.trees.insert(tree.id, tree.rows.clone());
            }
            Put::Pointers { scan, held } => {
                let mut held = held.clone();
                held.sort_by(|one, other| one.path.cmp(&other.path));
                self.pointers.insert(*scan, held);
            }
            Put::Probe { stamp, probed, .. } => {
                self.probes.insert(*stamp, probed.clone());
            }
            Put::Worktree { path, row } => {
                self.worktree.insert(path.clone(), row.clone());
            }
            Put::Directory { path, listing } => {
                self.directories.insert(path.clone(), listing.clone());
            }
        }
    }
}

/// What a run put and has not committed in its own transaction.
pub(crate) struct Batch {
    batching: Batching,
    /// What batches are timed by; a test sets its own.
    pub(crate) clock: fn() -> Duration,
    /// The facts put and not yet written anywhere, in order.
    pending: Vec<Put>,
    /// The rows they write.
    rows: usize,
    pub(crate) overlay: Overlay,
    /// When the refresh that put the working tree's rows began, which only
    /// the run's own transaction writes: a batch from a run that did not
    /// finish must not make another run trust a row it did not see.
    pub(crate) refreshed: Option<i64>,
    /// The second connection, opened at the first batch.
    connection: Option<Connection>,
    /// How long each committed batch held the write lock, by the clock.
    batches: Vec<Duration>,
}

impl std::fmt::Debug for Batch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Batch")
            .field("batching", &self.batching)
            .field("pending", &self.pending.len())
            .field("rows", &self.rows)
            .field("refreshed", &self.refreshed)
            .field("batches", &self.batches.len())
            .finish_non_exhaustive()
    }
}

/// The time since the process first asked.
fn now() -> Duration {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed()
}

impl Batch {
    pub(crate) fn new(batching: Batching) -> RefCell<Self> {
        RefCell::new(Self {
            batching,
            clock: now,
            pending: Vec::new(),
            rows: 0,
            overlay: Overlay::default(),
            refreshed: None,
            connection: None,
            batches: Vec::new(),
        })
    }

    /// Whether a batch has committed.
    fn batched(&self) -> bool {
        !self.batches.is_empty()
    }

    /// Whether the run has put anything its own transaction has not written.
    pub(crate) fn holds(&self) -> bool {
        !self.pending.is_empty() || self.batched() || self.refreshed.is_some()
    }

    /// Commits every pending fact through the second connection to `file`,
    /// in transactions that each close at the first row that brings it to
    /// the limit.
    fn commit(&mut self, file: &PathBuf) -> Result<(), IndexError> {
        let connection = match &mut self.connection {
            Some(connection) => connection,
            empty => {
                let connection = Connection::open(file)?;
                connection.busy_timeout(BUSY_WAIT)?;
                connection.set_prepared_statement_cache_capacity(32);
                empty.insert(connection)
            }
        };
        let pending = std::mem::take(&mut self.pending);
        self.rows = 0;
        let mut puts = pending.iter().peekable();
        while puts.peek().is_some() {
            connection.execute_batch("BEGIN IMMEDIATE")?;
            let started = (self.clock)();
            let mut took = Duration::ZERO;
            let mut written = Ok(());
            for put in puts.by_ref() {
                written = put.write(connection);
                took = (self.clock)().saturating_sub(started);
                if written.is_err() || took >= self.batching.limit {
                    break;
                }
            }
            if let Err(error) = written {
                if !connection.is_autocommit() {
                    connection.execute_batch("ROLLBACK")?;
                }
                return Err(error);
            }
            connection.execute_batch("COMMIT")?;
            self.batches.push(took);
        }
        Ok(())
    }
}

impl Writer {
    /// Whether this run's facts go straight into its own transaction: it
    /// holds the write lock, or its index is in memory, which has no lock
    /// to share.
    fn direct(&self) -> Result<bool, IndexError> {
        Ok(matches!(self.storage(), Storage::Memory(_))
            || self.connection().transaction_state(Some("main"))? == TransactionState::Write)
    }

    /// Puts `put`: into this run's own transaction when it is
    /// [direct](Writer::direct), otherwise into memory, committing a batch
    /// once more than the threshold of rows wait there.
    pub(crate) fn put(&self, put: Put) -> Result<(), IndexError> {
        if self.direct()? {
            self.drain()?;
            return put.write(self.connection());
        }
        let mut batch = self.batch.borrow_mut();
        batch.overlay.add(&put);
        batch.rows += put.rows();
        batch.pending.push(put);
        if batch.rows > batch.batching.rows
            && let Storage::File(file) = self.storage()
        {
            batch.commit(file)?;
        }
        Ok(())
    }

    /// Writes what this run put and has not committed into its own
    /// transaction, which takes the write lock, before a write of a row
    /// that changes in place, and before it decides. After a batch, the
    /// pending facts go in one more batch instead, and the run's own first
    /// write fails busy, as its snapshot is stale.
    pub(crate) fn drain(&self) -> Result<(), IndexError> {
        self.settle()
    }

    /// [`Writer::drain`], for a run to call at its end, inside its retry:
    /// fails busy when another process wrote first, or when this run
    /// committed batches and has more to write in its own transaction.
    pub fn settle(&self) -> Result<(), IndexError> {
        let mut batch = self.batch.borrow_mut();
        if batch.batched() {
            if let Storage::File(file) = self.storage()
                && !batch.pending.is_empty()
            {
                batch.commit(file)?;
            }
        } else {
            for put in std::mem::take(&mut batch.pending) {
                put.write(self.connection())?;
            }
            batch.rows = 0;
            batch.overlay = Overlay::default();
        }
        if let Some(refreshed) = batch.refreshed.take() {
            self.write_refreshed(refreshed)?;
        }
        Ok(())
    }

    /// Records `refreshed`, when the refresh that stored the working tree
    /// began: now when this run's facts are direct, else when it drains.
    pub(crate) fn refreshed(&self, refreshed: i64) -> Result<(), IndexError> {
        if self.direct()? {
            return self.write_refreshed(refreshed);
        }
        self.batch.borrow_mut().refreshed = Some(refreshed);
        Ok(())
    }

    fn write_refreshed(&self, refreshed: i64) -> Result<(), IndexError> {
        self.connection()
            .prepare_cached(
                "INSERT OR REPLACE INTO main.state (key, value) VALUES ('refreshed_ns', ?1)",
            )?
            .execute([refreshed.to_string()])?;
        Ok(())
    }

    /// Commits the facts still pending in one more batch when this run has
    /// batched, so a run that goes again finds them; it ignores a failure,
    /// as a run that goes again puts them again.
    pub(crate) fn keep_batches(&self) {
        let mut batch = self.batch.borrow_mut();
        if batch.batched()
            && let Storage::File(file) = self.storage()
        {
            let _ = batch.commit(file);
        }
    }

    /// How long each batch this run committed held the write lock, by its
    /// clock.
    pub fn batches(&self) -> Vec<Duration> {
        self.batch.borrow().batches.clone()
    }
}
