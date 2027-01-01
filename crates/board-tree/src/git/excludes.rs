//! Cached working-tree ignore rules shared across handles to one repository.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// The ignore rules of a working tree as gix built them for the index
/// whose checksum is kept beside them, and how often they were built.
/// Building them walks every entry of the index to find its `.gitignore`
/// files, so a run builds them once for each state of the index. A stack
/// that was used is never kept, because it caches the `.gitignore` files it
/// read; each use takes a clone of the kept one.
#[derive(Default)]
pub(crate) struct Excludes {
    kept: Mutex<Option<(gix::ObjectId, gix::worktree::Stack)>>,
    pub(super) built: AtomicUsize,
}

impl std::fmt::Debug for Excludes {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Excludes")
            .field("built", &self.built)
            .finish_non_exhaustive()
    }
}

impl Excludes {
    /// A fresh copy of the stack built for the index whose checksum is
    /// `index`, or `None` when none is kept for it. An index with no
    /// checksum matches nothing.
    pub(crate) fn kept(&self, index: Option<gix::ObjectId>) -> Option<gix::worktree::Stack> {
        let index = index?;
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref()
            .filter(|(checksum, _)| *checksum == index)
            .map(|(_, stack)| stack.clone())
    }

    /// A fresh copy of whichever stack is kept, for a check that only needs
    /// worktree ignore rules without loading the index.
    pub(crate) fn any_kept(&self) -> Option<gix::worktree::Stack> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref().map(|(_, stack)| stack.clone())
    }

    /// Counts one build, and keeps a copy of `stack`, which is unused, for
    /// the index whose checksum is `index`, when it has one.
    pub(crate) fn built(&self, index: Option<gix::ObjectId>, stack: &gix::worktree::Stack) {
        self.built.fetch_add(1, Ordering::Relaxed);
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        *kept = index.map(|index| (index, stack.clone()));
    }
}
