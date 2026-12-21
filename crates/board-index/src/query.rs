//! Reading the index with SQL (docs/architecture/index.md).

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode};
use serde_json::Value;

use crate::findings::FINDINGS_TABLE;
use crate::open::{IndexError, hex};
use crate::schema::PRUNES;
use crate::store::View;

/// How many virtual machine steps run between checks of the clock.
const STEPS_PER_CHECK: i32 = 1000;

/// How long one statement may run: `cpu`, the processor time the thread
/// running it spends, and `wall`, the wall-clock time from its start. A
/// statement waiting for a core or for the disk spends wall-clock time but
/// no processor time, so `cpu` bounds the statement's own work and `wall`
/// bounds how long a caller waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub cpu: Duration,
    pub wall: Duration,
}

impl Time {
    /// A limit of `wall` wall-clock time alone: the thread cannot spend more
    /// processor time than wall-clock time, so `wall` is always passed first.
    pub const fn wall(wall: Duration) -> Self {
        Self { cpu: wall, wall }
    }
}

/// Which of a [`Time`]'s two limits stopped a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    Cpu,
    Wall,
}

/// When the statements of one answer started, by both clocks, so they
/// share one [`Time`]: a statement gets what the earlier ones left. Read it
/// only on the thread that started it, because the processor time it reads
/// is that thread's.
#[derive(Clone, Copy, Debug)]
pub struct Deadline {
    time: Time,
    started: Instant,
    cpu: Option<Duration>,
}

impl Deadline {
    /// A deadline of `time` that starts now.
    pub fn start(time: Time) -> Self {
        Self {
            time,
            started: Instant::now(),
            cpu: thread_cpu(),
        }
    }

    /// The limits the statements share.
    pub fn time(&self) -> Time {
        self.time
    }

    /// Which limit has passed, if one has: wall-clock time first, so the
    /// backstop holds whatever the processor clock says.
    fn passed(&self) -> Option<Clock> {
        let wall = self.started.elapsed();
        if wall > self.time.wall {
            Some(Clock::Wall)
        } else if spent(self.cpu, thread_cpu(), wall) > self.time.cpu {
            Some(Clock::Cpu)
        } else {
            None
        }
    }
}

/// The processor time spent between the readings `start` and `now`, or
/// `wall`, the wall-clock time between them, when either reading failed.
pub(crate) fn spent(start: Option<Duration>, now: Option<Duration>, wall: Duration) -> Duration {
    match (start, now) {
        (Some(start), Some(now)) => now.saturating_sub(start),
        _ => wall,
    }
}

/// The value the progress handler stores when it stops a statement past
/// its processor time, and when past its wall-clock time.
const STOPPED_BY_CPU: u8 = 1;
const STOPPED_BY_WALL: u8 = 2;

/// What one statement returned: at most the rows asked for, and whether
/// any were left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub truncated: bool,
    /// Whether the rows left out start with one that would have taken the
    /// rows past their [`Budget`].
    pub over_budget: bool,
}

/// The bytes a query's rows may take as they are printed: `row` for each
/// row, and `value` for each value in it.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub bytes: usize,
    pub row: usize,
    pub value: fn(&Value) -> usize,
}

impl View {
    /// Runs one statement that cannot write, returning at most `limit` rows,
    /// within `budget` when there is one. It stops the statement and refuses
    /// with [`IndexError::Timeout`], naming the limit of `time` it passed,
    /// once its thread has spent more processor time than `time.cpu` or it
    /// has run longer than `time.wall`. It refuses with
    /// [`IndexError::TooBig`] when the first row alone, or any one value, is
    /// past the budget, and with [`IndexError::Pruned`] when another process
    /// has pruned since the views were built.
    pub fn query(
        &self,
        sql: &str,
        limit: usize,
        budget: Option<Budget>,
        time: Time,
    ) -> Result<Rows, IndexError> {
        self.query_within(sql, limit, budget, &Deadline::start(time))
    }

    /// Runs one statement as [`View::query`] does, but within what is left
    /// of `deadline`, which other statements may share: it is stopped once
    /// the statements since `deadline` started have passed either of its
    /// limits, and the refusal names that whole limit.
    pub fn query_within(
        &self,
        sql: &str,
        limit: usize,
        budget: Option<Budget>,
        deadline: &Deadline,
    ) -> Result<Rows, IndexError> {
        // Setting a hook needs the connection alone, so hooks are set here,
        // while no statement or transaction borrows it.
        let mut index = self.index.borrow_mut();
        let connection = &mut index.connection;
        connection.pragma_update(None, "query_only", true)?;
        let timed = Timed::new(deadline.time());
        let watch = Watch {
            deadline: *deadline,
            stopped: Arc::clone(&timed.stopped),
        };
        connection.progress_handler(STEPS_PER_CHECK, Some(move || watch.passed()))?;
        let before = connection.limit(Limit::SQLITE_LIMIT_LENGTH)?;
        let result = match compile(connection, sql, &timed) {
            Ok(()) => self.snapshot(connection, sql, limit, budget, &timed),
            Err(error) => Err(self.pruned_or(connection, error)),
        };
        connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, before)?;
        connection.progress_handler(STEPS_PER_CHECK, None::<fn() -> bool>)?;
        connection.pragma_update(None, "query_only", false)?;
        result
    }

    /// [`IndexError::Pruned`] when another process has pruned since the views
    /// were built, so the run builds them again before a statement that did
    /// not compile against them is refused. The failure to read the count
    /// when the index is broken, and `error` when the count still matches.
    fn pruned_or(&self, connection: &Connection, error: IndexError) -> IndexError {
        match connection.query_row(PRUNES, [], |row| row.get::<_, i64>(0)) {
            Ok(prunes) if prunes == self.prunes => error,
            Ok(_) => IndexError::Pruned,
            Err(read) => IndexError::from(read),
        }
    }

    /// Reads the prune count and runs `sql` in one transaction, so no prune
    /// can come between them.
    fn snapshot(
        &self,
        connection: &Connection,
        sql: &str,
        limit: usize,
        budget: Option<Budget>,
        timed: &Timed,
    ) -> Result<Rows, IndexError> {
        let _snapshot = connection.unchecked_transaction()?;
        let prunes: i64 = connection.query_row(PRUNES, [], |row| row.get(0))?;
        if prunes != self.prunes {
            return Err(IndexError::Pruned);
        }
        Self::read(connection, sql, limit, budget).map_err(|source| blame(source, timed))
    }

    fn read(
        connection: &Connection,
        sql: &str,
        limit: usize,
        budget: Option<Budget>,
    ) -> Result<Rows, rusqlite::Error> {
        let mut statement = connection.prepare(sql)?;
        // Each check covers a gap in the other: `readonly` passes ATTACH, and
        // the authorizer cannot see the file VACUUM INTO attaches as it runs.
        if !statement.readonly() {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_READONLY),
                Some("the statement would write".to_owned()),
            ));
        }
        let columns: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let width = columns.len();
        let mut rows = Vec::new();
        // SQLite raises a length limit under 30 bytes to 30.
        if let Some(Budget { bytes, .. }) = budget {
            let length = i32::try_from(bytes).unwrap_or(i32::MAX);
            connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, length)?;
        }
        let mut cursor = statement.query([])?;
        let mut truncated = false;
        let mut over_budget = false;
        let mut spent = 0;
        while let Some(row) = cursor.next()? {
            if rows.len() == limit {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(width);
            let mut fits = true;
            if let Some(Budget { row, .. }) = budget {
                spent += row;
            }
            for at in 0..width {
                let value = value(row.get_ref(at)?);
                if let Some(budget) = budget {
                    spent += (budget.value)(&value);
                    if spent > budget.bytes {
                        fits = false;
                        break;
                    }
                }
                values.push(value);
            }
            if !fits {
                if rows.is_empty() {
                    return Err(too_big());
                }
                (truncated, over_budget) = (true, true);
                break;
            }
            rows.push(values);
        }
        Ok(Rows {
            columns,
            rows,
            truncated,
            over_budget,
        })
    }
}

/// A statement's deadline, read by its progress handler on the thread that
/// runs it, and where the handler says which limit stopped it.
struct Watch {
    deadline: Deadline,
    stopped: Arc<AtomicU8>,
}

impl Watch {
    /// Whether the statement has passed a limit, noting which.
    fn passed(&self) -> bool {
        let stopped = match self.deadline.passed() {
            Some(Clock::Wall) => STOPPED_BY_WALL,
            Some(Clock::Cpu) => STOPPED_BY_CPU,
            None => return false,
        };
        self.stopped.store(stopped, Ordering::Relaxed);
        true
    }
}

/// The processor time the calling thread has spent, or `None` when it
/// cannot be read. `SQLite` calls the progress handler on the thread that
/// runs the statement, so the difference between two readings there is
/// what the statement spent.
#[cfg(unix)]
fn thread_cpu() -> Option<Duration> {
    use rustix::time::{ClockId, DynamicClockId, clock_gettime_dynamic};
    let spent = clock_gettime_dynamic(DynamicClockId::Known(ClockId::ThreadCPUTime)).ok()?;
    Some(Duration::new(
        u64::try_from(spent.tv_sec).ok()?,
        u32::try_from(spent.tv_nsec).ok()?,
    ))
}

/// Where there is no clock of a thread's processor time, none is read, and
/// wall-clock time stands in for it.
#[cfg(not(unix))]
fn thread_cpu() -> Option<Duration> {
    None
}

/// A statement's limits, and which of them stopped it.
#[derive(Debug)]
pub(crate) struct Timed {
    time: Time,
    stopped: Arc<AtomicU8>,
}

impl Timed {
    pub(crate) fn new(time: Time) -> Self {
        Self {
            time,
            stopped: Arc::new(AtomicU8::new(0)),
        }
    }

    fn clock(&self) -> Clock {
        if self.stopped.load(Ordering::Relaxed) == STOPPED_BY_CPU {
            Clock::Cpu
        } else {
            Clock::Wall
        }
    }
}

/// The error `SQLite` gives a value past its length limit.
fn too_big() -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_TOOBIG),
        None,
    )
}

/// Compiles `sql` under the authorizer and discards the result, so a refused
/// statement never reaches the transaction. `query_only` does not stop ATTACH,
/// DETACH or a PRAGMA that writes. The authorizer is gone before the statement
/// that runs is compiled: a pragma function such as `pragma_table_info`
/// prepares its own PRAGMA as it runs, and rusqlite's authorizer panics on an
/// argument that is not UTF-8, which that PRAGMA can hold.
fn compile(connection: &mut Connection, sql: &str, timed: &Timed) -> Result<(), IndexError> {
    connection.authorizer(Some(authorize))?;
    // rusqlite refuses a string holding more than one statement.
    let compiled = (connection.prepare(sql).map(drop)).map_err(|source| blame(source, timed));
    connection.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    compiled
}

/// Refuses ATTACH, DETACH, the PRAGMA statement, and any read of the
/// findings plugins' checks returned, which only `board check` shows. When the file or name in
/// an ATTACH or DETACH is an expression, `SQLite` passes no argument and
/// rusqlite reports an action it cannot name, so that is refused too.
fn authorize(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        | AuthAction::Unknown { .. } => Authorization::Deny,
        AuthAction::Read { table_name, .. } if table_name == FINDINGS_TABLE => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

/// Whose fault a failed statement is: the index's when `SQLite` could not
/// use its file or memory, the query's otherwise. A statement stopped by the
/// progress handler passed the limit of `timed` that stopped it.
pub(crate) fn blame(source: rusqlite::Error, timed: &Timed) -> IndexError {
    match source.sqlite_error_code() {
        Some(
            ErrorCode::DatabaseBusy
            | ErrorCode::DatabaseLocked
            | ErrorCode::SystemIoFailure
            | ErrorCode::DatabaseCorrupt
            | ErrorCode::NotADatabase
            | ErrorCode::OutOfMemory
            | ErrorCode::CannotOpen,
        ) => IndexError::Sql { source },
        Some(ErrorCode::OperationInterrupted) => IndexError::Timeout {
            time: timed.time,
            clock: timed.clock(),
        },
        Some(ErrorCode::TooBig) => IndexError::TooBig,
        _ => IndexError::Query { source },
    }
}

/// A `SQLite` value as JSON. A blob, which no table holds, is shown as hex.
fn value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(integer) => Value::from(integer),
        ValueRef::Real(real) => Value::from(real),
        ValueRef::Text(text) => Value::from(String::from_utf8_lossy(text)),
        ValueRef::Blob(bytes) => Value::from(hex(bytes)),
    }
}
