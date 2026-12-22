//! Where the index lives and how it opens (docs/architecture/index.md).
//! Every way of opening ends in the same preparation, on a file or in memory.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use board_model::{Code, LogicalPath};
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::query::{Clock, Time};
use crate::schema::{INDEX_VERSION, TABLES};

/// The most bytes of the index file a connection maps into memory: 8 GiB,
/// three times the largest index seen. `SQLite` maps only what the file
/// holds, and lowers this to its compiled limit, which .cargo/config.toml
/// raises to the same 8 GiB.
const MMAP_BYTES: i64 = 1 << 33;

/// The page cache of a connection, in KiB: 64 MiB. Pages read through the
/// map skip it, so it fills only when the map falls short or a process
/// writes.
const CACHE_KIB: i64 = 65_536;

/// How long to wait for another process's write before working in memory.
pub(crate) const BUSY_WAIT: Duration = Duration::from_secs(5);

/// How long the files of an older format go unwritten before tidying deletes
/// them. A build of that format writes its file whenever its board changes.
const IDLE: Duration = Duration::from_hours(7 * 24);

/// How old a board's `root` file is before reusing its index tidies again.
const TIDY_EVERY: Duration = Duration::from_hours(24);

/// The index file for the board at the canonical path `root`, under the
/// cache directory `cache`. Its name carries the format, so builds of
/// different formats keep separate files. Tidying deletes the files of an
/// older format once none of them was written for 7 days.
pub fn location(cache: &Path, root: &Path) -> PathBuf {
    board(cache, root).join(format!("index-{INDEX_VERSION}.sqlite"))
}

/// The directory under `cache` that holds the cache of the board at `root`.
pub(crate) fn board(cache: &Path, root: &Path) -> PathBuf {
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    cache.join("board").join(hex(&digest))
}

/// `bytes` in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        // Writing to a String cannot fail.
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// An open index.
#[derive(Debug)]
pub struct Index {
    pub(crate) connection: Connection,
    storage: Storage,
}

/// Where an index is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Storage {
    File(PathBuf),
    /// In memory for this run only, and why.
    Memory(Fallback),
}

/// Why an index is in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// There is no cache directory.
    NoCache,
    /// Another process held the file past the wait.
    Busy,
    /// The file could not be used even after it was deleted and rebuilt.
    Unusable,
}

/// Why a file could not be prepared.
enum Failure {
    Busy,
    /// Corrupt, of another format, or unreadable: deleted and rebuilt.
    Unusable,
}

impl Index {
    /// Opens the index for the board at the canonical path `root`. A file
    /// that is corrupt or of another format is deleted and rebuilt; one held
    /// past the wait, or one that cannot be used, gives an index in memory.
    pub fn open(cache: Option<&Path>, root: &Path) -> Result<Self, IndexError> {
        Self::open_waiting(cache, root, BUSY_WAIT)
    }

    /// [`Index::open`], waiting up to `wait` for another process's write.
    pub(crate) fn open_waiting(
        cache: Option<&Path>,
        root: &Path,
        wait: Duration,
    ) -> Result<Self, IndexError> {
        let Some(cache) = cache else {
            return Self::memory(Fallback::NoCache);
        };
        match Self::file(cache, root, false, wait) {
            Ok(index) => Ok(index),
            Err(Failure::Busy) => Self::memory(Fallback::Busy),
            Err(Failure::Unusable) => match Self::file(cache, root, true, wait) {
                Ok(index) => Ok(index),
                Err(Failure::Busy) => Self::memory(Fallback::Busy),
                Err(Failure::Unusable) => Self::memory(Fallback::Unusable),
            },
        }
    }

    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// An empty index in memory, as opening gives when another process
    /// holds the file past the wait.
    pub fn fall_back() -> Result<Self, IndexError> {
        Self::memory(Fallback::Busy)
    }

    fn file(cache: &Path, root: &Path, reset: bool, wait: Duration) -> Result<Self, Failure> {
        let file = location(cache, root);
        directory(&file, reset).map_err(|_| Failure::Unusable)?;
        crate::mark::mark(&cache.join("board"));
        let mut connection = Connection::open(&file).map_err(|error| failure(&error))?;
        let created = prepare(&mut connection, wait).map_err(|error| match error {
            Prepared::Sql(error) => failure(&error),
            Prepared::Foreign => Failure::Unusable,
        })?;
        // `transact` in board-ops relies on WAL: a run that holds the write
        // lock can then commit without being busy.
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .map_err(|error| failure(&error))?;
        if mode != "wal" {
            return Err(Failure::Unusable);
        }
        if created || due(&board(cache, root).join("root")) {
            // The cache is disposable, so tidying it may fail.
            let _ = tidy(cache, root, created);
        }
        Ok(Self {
            connection,
            storage: Storage::File(file),
        })
    }

    fn memory(fallback: Fallback) -> Result<Self, IndexError> {
        let mut connection = Connection::open_in_memory().map_err(IndexError::from)?;
        prepare(&mut connection, BUSY_WAIT).map_err(|error| match error {
            Prepared::Sql(error) => IndexError::from(error),
            Prepared::Foreign => IndexError::Foreign,
        })?;
        Ok(Self {
            connection,
            storage: Storage::Memory(fallback),
        })
    }
}

/// Creates the index file's directory and, when `reset`, deletes the file
/// and `SQLite`'s journals beside it. The index keeps the board's prose, so
/// the directory is created readable only by its owner, or made so when it
/// is there already, and the file is created readable only by its owner.
/// `SQLite` gives each journal the mode of its database file.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the cache's files"
)]
fn directory(file: &Path, reset: bool) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        if let Some(cache) = parent.parent() {
            std::fs::create_dir_all(cache)?;
        }
        match DirBuilder::new().mode(0o700).create(parent) {
            // A directory an older build made may be readable by others,
            // so it is made private too.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if std::fs::metadata(parent)?.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(parent, Permissions::from_mode(0o700))?;
                }
            }
            Err(error) => return Err(error),
            Ok(()) => {}
        }
    }
    if reset {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = file.as_os_str().to_owned();
            path.push(suffix);
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(file)?;
    Ok(())
}

/// Whether the `root` file at `path` is missing or older than
/// [`TIDY_EVERY`], so reusing the index tidies the cache.
fn due(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(metadata) => metadata
            .modified()
            .is_ok_and(|time| older(time, TIDY_EVERY)),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// Whether `time` is more than `age` ago. A time in the future is not.
fn older(time: SystemTime, age: Duration) -> bool {
    time.elapsed().is_ok_and(|elapsed| elapsed > age)
}

/// Records `root` in the cache of the board at `root`, under `cache`, and
/// deletes the files of each older index format when none of them was
/// written for [`IDLE`], in every board's cache directory. When the index
/// was `created`, it also deletes the files of the board at `root` more than
/// one format older, and the cache of each other board whose recorded root
/// is known to be gone. A root that cannot be looked at may still exist, so
/// its cache is kept.
#[expect(
    clippy::disallowed_methods,
    reason = "board-index owns the cache's files"
)]
fn tidy(cache: &Path, root: &Path, created: bool) -> io::Result<()> {
    let directory = board(cache, root);
    // Written atomically, so another build never reads it half written.
    crate::state::write_durably(
        &directory.join("root"),
        root.as_os_str().as_bytes(),
        crumbkit_durable::Mode::Private,
    )?;
    // Deletes the paths, databases first. A file another run deleted first
    // is gone already.
    let remove = |paths| {
        for path in databases_first(paths) {
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    };
    remove(older_files(&directory, created)?)?;
    for board in std::fs::read_dir(cache.join("board"))? {
        let board = board?;
        // A link is not followed, so tidying stays inside the cache.
        let is_directory = board.file_type()?.is_dir();
        let board = board.path();
        if board == directory || !is_directory {
            continue;
        }
        let gone = created
            && std::fs::read(board.join("root")).is_ok_and(|recorded| {
                matches!(
                    Path::new(OsStr::from_bytes(&recorded)).try_exists(),
                    Ok(false)
                )
            });
        if gone {
            std::fs::remove_dir_all(&board)?;
        } else {
            remove(older_files(&board, false)?)?;
        }
    }
    Ok(())
}

/// The index files in `directory` of each older format when none of them
/// was written for [`IDLE`], and, when `created`, those more than one
/// format older. A file that cannot be looked at counts as written.
fn older_files(directory: &Path, created: bool) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut written = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let Some(format) = path.file_name().and_then(OsStr::to_str).and_then(format) else {
            continue;
        };
        if format >= INDEX_VERSION {
            continue;
        }
        let idle = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|time| older(time, IDLE));
        if !idle {
            written.push(format);
        }
        files.push((format, path));
    }
    Ok(files
        .into_iter()
        .filter(|(format, _)| (created && format + 1 < INDEX_VERSION) || !written.contains(format))
        .map(|(_, path)| path)
        .collect())
}

/// The format of the index file or journal named `name`.
fn format(name: &str) -> Option<u32> {
    stem(name)?.strip_prefix("index-")?.parse().ok()
}

/// The name of an `SQLite` database or journal file without its suffix.
pub(crate) fn stem(name: &str) -> Option<&str> {
    [".sqlite", ".sqlite-wal", ".sqlite-shm"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
}

/// `paths` with each `SQLite` database before every journal, so deleting
/// them in order never leaves a database without its journal.
pub(crate) fn databases_first(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort_by_key(|path| path.extension() != Some(OsStr::new("sqlite")));
    paths
}

enum Prepared {
    Sql(rusqlite::Error),
    Foreign,
}

impl From<rusqlite::Error> for Prepared {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

/// Confirms the format of a filled database, or takes the write lock and
/// creates the tables in an empty one, and says whether it created them.
/// Confirming only reads, so it does not wait for another process's write.
fn prepare(connection: &mut Connection, wait: Duration) -> Result<bool, Prepared> {
    connection.busy_timeout(wait)?;
    // Room for every statement the writer runs, so each is compiled once.
    connection.set_prepared_statement_cache_capacity(32);
    // So a prune can give pages back to the file, and a body of a few KiB
    // fits a page. Both take effect only before the file has pages, and
    // setting them on a filled one waits to write.
    let pages: i64 = connection.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    if pages == 0 {
        connection.pragma_update(None, "page_size", 16_384)?;
        connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    }
    connection.pragma_update(None, "journal_mode", "WAL")?;
    // A query's views fill temporary tables, about 3 ms faster in memory
    // than in a file on a board of 13,000 entries.
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    // A query reads pages through a memory map, so a warm read of the
    // index costs no system call per page. On a board of 91,000 entries
    // this took about 0.15 s off a three-word `board search`.
    connection.pragma_update(None, "mmap_size", MMAP_BYTES)?;
    // A negative size counts KiB rather than pages.
    connection.pragma_update(None, "cache_size", -CACHE_KIB)?;
    if confirm(&connection.transaction()?)? {
        return Ok(false);
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let created = !confirm(&transaction)?;
    if created {
        transaction.execute_batch(TABLES)?;
        transaction.execute(
            "INSERT INTO state (key, value) VALUES ('index_version', ?1)",
            [INDEX_VERSION],
        )?;
    }
    transaction.commit()?;
    Ok(created)
}

/// Whether the database holds tables, which must be of this format.
fn confirm(transaction: &Transaction<'_>) -> Result<bool, Prepared> {
    let tables: i64 =
        transaction.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if tables == 0 {
        return Ok(false);
    }
    let version: Option<String> = transaction
        .query_row(
            "SELECT value FROM state WHERE key = 'index_version'",
            [],
            |row| row.get(0),
        )
        .ok();
    if version != Some(INDEX_VERSION.to_string()) {
        return Err(Prepared::Foreign);
    }
    Ok(true)
}

fn failure(error: &rusqlite::Error) -> Failure {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Failure::Busy,
        _ => Failure::Unusable,
    }
}

/// An index that cannot be used even in memory, or a statement that failed.
/// Since the index is disposable, a failure here is never the tree's fault.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("the index failed: {source}")]
    Sql { source: rusqlite::Error },
    /// Another process held the write lock, or wrote first.
    #[error("the index is busy: {source}")]
    Busy { source: rusqlite::Error },
    #[error("a new index in memory reports another format")]
    Foreign,
    #[error("the query cannot run: {source}")]
    Query {
        #[source]
        source: rusqlite::Error,
    },
    /// The statement passed one of its limits, `time`, by `clock`, and was
    /// stopped. The message names the limit it passed.
    #[error("{}", timed_out(*time, *clock))]
    Timeout { time: Time, clock: Clock },
    /// The first row, or one value, was longer than the query's whole budget.
    #[error("the query made a row longer than one run prints")]
    TooBig,
    /// Another process pruned facts this run's views show, so the run must
    /// build them again.
    #[error("another process pruned the index after this run built its views")]
    Pruned,
    /// A kept row holds a value this build cannot read.
    #[error(
        "the index keeps {column} {value:?} for {}, which cannot be read",
        named(path, logical.as_ref())
    )]
    Unreadable {
        /// The row's path in its source.
        path: String,
        /// The row's logical path, when the index keeps one that reads.
        logical: Option<LogicalPath>,
        column: &'static str,
        value: String,
    },
}

/// `path` in its source, under its `logical` path when there is one.
fn named(path: &str, logical: Option<&LogicalPath>) -> String {
    match logical {
        Some(logical) => format!("{logical} ({path} in its source)"),
        None => path.to_owned(),
    }
}

/// What a statement stopped past `clock`'s limit of `time` reports.
fn timed_out(time: Time, clock: Clock) -> String {
    match clock {
        Clock::Cpu => format!(
            "the query used more than {:?} of CPU time, its CPU limit",
            time.cpu
        ),
        Clock::Wall => format!(
            "the query ran longer than {:?} of wall-clock time, its wall-clock limit",
            time.wall
        ),
    }
}

impl IndexError {
    pub fn code(&self) -> Code {
        match self {
            Self::Sql { .. }
            | Self::Busy { .. }
            | Self::Foreign
            | Self::Pruned
            | Self::Unreadable { .. } => Code::IndexFailed,
            Self::Query { .. } => Code::QueryInvalid,
            Self::Timeout { .. } => Code::QueryTimeout,
            Self::TooBig => Code::OutputOverBudget,
        }
    }
}

impl From<rusqlite::Error> for IndexError {
    fn from(source: rusqlite::Error) -> Self {
        match failure(&source) {
            Failure::Busy => Self::Busy { source },
            Failure::Unusable => Self::Sql { source },
        }
    }
}
