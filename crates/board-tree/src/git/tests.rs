//! What the work-count tests read of a repository.

use std::sync::atomic::Ordering;

use super::Repository;

impl Repository {
    /// How many times this repository built the ignore rules of its working
    /// tree from git's index, through this `Repository` or any other lent
    /// for it. Work-count tests assert it.
    pub(crate) fn excludes_built(&self) -> usize {
        self.excludes.built.load(Ordering::Relaxed)
    }
}
