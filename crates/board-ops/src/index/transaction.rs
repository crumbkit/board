//! Running a refresh in a transaction on the index, and waiting for the
//! write lock when another process holds it (docs/architecture/index.md,
//! A busy index).

use std::time::Duration;

use board_index::{Decided, Fallback, Index, IndexError, Resolved, Writer};

use crate::Board;
use crate::index::RefreshError;

/// How long a run waits for the index's write lock once its first attempt
/// found another process holding it (docs/architecture/index.md, A busy
/// index). Indexing the whole board again in memory costs about 0.7 to
/// 1.1 ms for each file git tracks, so a board of at least `gate` tracked
/// files waits `long`, and a smaller one `short`, as opening does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LockWait {
    pub(crate) short: Duration,
    pub(crate) long: Duration,
    pub(crate) gate: u32,
}

impl LockWait {
    /// 90 s covers the longest measured hold, a cold build of a board of
    /// 55,130 tracked files (61.5 s), one and a half times. At 48,000 files
    /// a fallback takes over 30 s, longer than any hook's stop, so a hook
    /// that a longer wait stops would have stopped anyway.
    pub(crate) const DEFAULT: Self = Self {
        short: Duration::from_secs(5),
        long: Duration::from_secs(90),
        gate: 48_000,
    };

    /// The wait for a board whose git index tracks `tracked` files.
    pub(crate) fn limit(self, tracked: u32) -> Duration {
        if tracked >= self.gate {
            self.long
        } else {
            self.short
        }
    }
}

/// The short wait, for a test that runs a transaction with no board.
#[cfg(test)]
pub(crate) fn short_wait() -> Duration {
    LockWait::DEFAULT.short
}

impl Board {
    /// How long a run of this board waits for a busy index's write lock.
    /// It reads git's index header, so only the busy path asks.
    pub(crate) fn lock_limit(&self) -> Duration {
        self.lock_wait.limit(self.repository().tracked_files())
    }

    /// [`transact`], waiting for a busy lock as long as this board's
    /// [`Board::lock_limit`] says.
    pub(crate) fn transact<T>(
        &self,
        index: Index,
        run: impl FnMut(&Writer) -> Run<T>,
    ) -> Result<(T, bool, Decided), RefreshError> {
        transact(index, || self.lock_limit(), run)
    }

    /// [`attempt`], waiting for a busy lock as long as this board's
    /// [`Board::lock_limit`] says.
    pub(crate) fn attempt<T>(
        &self,
        index: Index,
        run: impl FnMut(&Writer) -> Run<T>,
    ) -> Result<(T, bool, Writer, Vec<Resolved>), RefreshError> {
        attempt(index, || self.lock_limit(), run)
    }
}

/// What a run in a transaction returns: its value, and the entries to decide.
pub(crate) type Run<T> = Result<(T, Vec<Resolved>), RefreshError>;

/// Runs `run` in a transaction that takes the write lock only when it
/// writes a row that changes in place, or at its end when it put facts, so
/// that runs finding nothing changed do not wait on each other, then
/// commits. A run that committed facts in batches (board-index's
/// `Batching`) is busy at its first such write and runs again holding the
/// lock, finding every fact present. Returns what it returned, whether it wrote, and the index
/// decided, holding the entries it decided. If another process holds the lock or
/// wrote first, it runs again in a transaction that waits up to `limit()`
/// for the lock, or in an index in memory if the wait runs out. The wait
/// goes to the usage line's `lock_ms`, and a fallback to its facts. The
/// second run cannot be busy: it holds the write lock from its start, and
/// in WAL mode, which opening requires of a file, nothing else blocks it.
pub(crate) fn transact<T>(
    index: Index,
    limit: impl FnOnce() -> Duration,
    run: impl FnMut(&Writer) -> Run<T>,
) -> Result<(T, bool, Decided), RefreshError> {
    let (value, wrote, writer, entries) = attempt(index, limit, run)?;
    Ok((value, wrote, writer.decide(entries)?))
}

/// [`transact`] up to its commit: what `run` returned, whether it wrote, and
/// the writer and entries to commit.
pub(crate) fn attempt<T>(
    index: Index,
    limit: impl FnOnce() -> Duration,
    mut run: impl FnMut(&Writer) -> Run<T>,
) -> Result<(T, bool, Writer, Vec<Resolved>), RefreshError> {
    let writer = index.deferred()?;
    // The facts the run put and has not committed are written before it
    // can be busy no more, so a busy write here runs it again too.
    let first = run(&writer).and_then(|found| {
        writer.settle()?;
        Ok(found)
    });
    let (writer, result) = if busy(&first) {
        let (writer, waited) = writer.rollback()?.write_waiting(limit());
        crate::usage::lock_waited(waited);
        let writer = match writer {
            Err(IndexError::Busy { .. }) => {
                crate::usage::fell_back(Fallback::Busy);
                Index::fall_back()?.write()?
            }
            writer => writer?,
        };
        let second = run(&writer);
        (writer, second)
    } else {
        (writer, first)
    };
    let (value, entries) = result?;
    let wrote = writer.wrote()?;
    Ok((value, wrote, writer, entries))
}

/// Whether `result` failed because another process held the index.
fn busy<T>(result: &Result<T, RefreshError>) -> bool {
    matches!(
        result,
        Err(RefreshError::Index {
            source: IndexError::Busy { .. }
        })
    )
}
