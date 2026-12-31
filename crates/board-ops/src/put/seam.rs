//! Point in a put where a test checks each credential scan against the
//! reference scan the tests keep. A release build has no such point.

use super::PutError;
use super::credential::{Found, Scanning};
use crate::gitleaks::Gitleaks;

/// Checks `found`, what a credential scan made of `files` and `names`,
/// against the reference scan the tests keep.
#[cfg(test)]
pub(super) fn scanned(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
    found: &Result<Found, PutError>,
) {
    super::tests::credential::layered::reference::agrees(gitleaks, files, names, found);
}

/// A release build checks nothing here.
#[cfg(not(test))]
#[inline(always)]
pub(super) fn scanned(_: &Gitleaks, _: &[Scanning<'_>], _: &str, _: &Result<Found, PutError>) {}
