//! Points in a put where a test runs code of its own. One comes after the
//! put has written every record and before it reads a task it files
//! again, the last read before that task's rename. A test saves the task
//! there as a person would, at a moment no timing has to hit. The other
//! checks each credential scan against the reference scan the tests keep.
//! A release build has no such point.

#[cfg(test)]
use std::cell::RefCell;
use std::path::Path;

use super::PutError;
use super::credential::{Found, Scanning};
use crate::gitleaks::Gitleaks;

#[cfg(test)]
type Run = Box<dyn FnMut(&Path)>;

#[cfg(test)]
thread_local! {
    static BEFORE_TASK: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// Runs what [`before_task_runs`] set on this thread, given the absolute
/// path of the task's file.
#[cfg(test)]
pub(crate) fn before_task(file: &Path) {
    BEFORE_TASK.with_borrow_mut(|run| {
        if let Some(run) = run {
            run(file);
        }
    });
}

/// A release build runs nothing here.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn before_task(_: &Path) {}

/// Sets `run` to run at [`before_task`] on this thread until the returned
/// guard is dropped.
#[cfg(test)]
pub(crate) fn before_task_runs(run: impl FnMut(&Path) + 'static) -> Unset {
    BEFORE_TASK.with_borrow_mut(|held| *held = Some(Box::new(run)));
    Unset
}

/// Takes what [`before_task_runs`] set off this thread when dropped.
#[cfg(test)]
pub(crate) struct Unset;

#[cfg(test)]
impl Drop for Unset {
    fn drop(&mut self) {
        BEFORE_TASK.with_borrow_mut(|held| *held = None);
    }
}

/// Checks `found`, what a credential scan made of `files`, `names` and
/// `tasks`, against the reference scan the tests keep.
#[cfg(test)]
pub(super) fn scanned(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
    tasks: &[String],
    found: &Result<Found, PutError>,
) {
    super::tests::credential::layered::reference::agrees(gitleaks, files, names, tasks, found);
}

/// A release build checks nothing here.
#[cfg(not(test))]
#[inline(always)]
pub(super) fn scanned(
    _: &Gitleaks,
    _: &[Scanning<'_>],
    _: &str,
    _: &[String],
    _: &Result<Found, PutError>,
) {
}
