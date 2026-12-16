//! Writing a put's files and finishing its commit (docs/architecture.md,
//! Writes).

use board_model::ObjectId;
use board_tree::{Lock, Staged, WriteError};

use super::{Failure, Prepared, PutError, Removal, Written, seam};
use crate::board::Board;

/// What a put writes, `/`-separated path by path, with `None` for a file
/// it removes.
type Files<'p> = Vec<(&'p str, Option<&'p [u8]>)>;

impl Board {
    /// Stages the commit of `prepared` and `removed` when the board commits
    /// its puts, writes and removes their files, and moves HEAD to the
    /// commit. A task the put files whose file moved before its rename is
    /// left as the person left it and taken out of `prepared` and `writes`
    /// ([`Board::write_files`]), and the commit is staged again without it.
    pub(super) fn commit_put(
        &self,
        lock: &Lock,
        seen: Option<ObjectId>,
        message: &str,
        (prepared, removed): (&mut Vec<Prepared>, &[Removal]),
        writes: &mut Vec<Written>,
    ) -> Result<Option<ObjectId>, Failure> {
        // The commit is made ready before anything is renamed, so a put
        // with no identity to commit as writes nothing.
        let mut staged = self.stage_put(lock, &files(prepared, removed), message)?;
        let moved = (self.write_files(lock, prepared, removed))
            .map_err(|error| Failure::Error(error.into()))?;
        if !moved.is_empty() {
            for at in moved.into_iter().rev() {
                writes.remove(at);
                let reported = writes.iter_mut().flat_map(|written| &mut written.warnings);
                Self::leave_task(prepared, at, reported);
            }
            // Released before the commit is staged again, as git's
            // `index.lock` cannot be taken twice.
            drop(staged);
            staged = self.stage_put(lock, &files(prepared, removed), message)?;
        }
        let files = files(prepared, removed);
        self.finish_put(lock, staged, seen, &files, message, writes.clone())
    }

    /// The commit of `files` made ready, when the board commits its puts.
    fn stage_put(
        &self,
        lock: &Lock,
        files: &Files<'_>,
        message: &str,
    ) -> Result<Option<Staged>, Failure> {
        if !self.config().commit_on_put {
            return Ok(None);
        }
        (self.repository().stage_commit(lock, files, message))
            .map_err(|error| Failure::Error(error.into()))
    }

    /// Writes each prepared file, then removes each of `removed`. A task
    /// the put files is read again directly before its rename, and one
    /// whose file no longer holds what the put read from it, or now holds
    /// edits no commit holds, such as a note a person saved while the
    /// records were written, is not written. Returns where each such task
    /// sits in `prepared`, in order.
    fn write_files(
        &self,
        lock: &Lock,
        prepared: &[Prepared],
        removed: &[Removal],
    ) -> Result<Vec<usize>, WriteError> {
        let repository = self.repository();
        let mut head = repository.head_executables()?;
        let mut moved = Vec::new();
        for (at, item) in prepared.iter().enumerate() {
            if item.filed.is_some() {
                seam::before_task(&repository.path().join(&item.target.path));
                if !self.task_unmoved(item) {
                    moved.push(at);
                    continue;
                }
            }
            repository.write_file(lock, &item.target.path, &item.canonical, &mut head)?;
        }
        for removal in removed {
            repository.store_working(lock, &removal.file)?;
            repository.remove_file(lock, &removal.file)?;
        }
        Ok(moved)
    }

    /// Moves HEAD to `staged`, which is staged on a HEAD the put compared
    /// its `--expect` against as `seen`, as
    /// [`board_tree::Repository::finish_commit_retrying`] does. A HEAD that
    /// moved for good leaves `writes` written and uncommitted.
    fn finish_put(
        &self,
        lock: &Lock,
        staged: Option<Staged>,
        seen: Option<ObjectId>,
        files: &[(&str, Option<&[u8]>)],
        message: &str,
        writes: Vec<Written>,
    ) -> Result<Option<ObjectId>, Failure> {
        let Some(staged) = staged else {
            return Ok(None);
        };
        let between = self.between.run();
        match (self.repository())
            .finish_commit_retrying(lock, staged, seen, files, message, between)
        {
            Err(WriteError::HeadMoved) => Err(Failure::Error(PutError::HeadMoved { writes })),
            done => done.map_err(|error| Failure::Error(error.into())),
        }
    }
}

/// The files `prepared` writes and `removed` removes.
fn files<'p>(prepared: &'p [Prepared], removed: &'p [Removal]) -> Files<'p> {
    (prepared.iter())
        .map(|item| (item.target.path.as_str(), Some(item.canonical.as_slice())))
        .chain(removed.iter().map(|removal| (removal.file.as_str(), None)))
        .collect()
}
